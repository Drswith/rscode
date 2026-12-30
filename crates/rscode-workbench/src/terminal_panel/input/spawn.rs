//! Keep a stable session ID while an editor PTY starts. A move changes only the
//! destination of the result, and closing the tab drops the receiver off-thread.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use crate::WorkbenchApp;
use crate::terminal_panel::profiles::Shell;
use rscode_terminal::{TerminalPalette, TerminalSession, TerminalSpawnOptions};

type SpawnResult = Result<TerminalSession, String>;

#[derive(Clone, Debug)]
pub(in crate::terminal_panel) struct PendingSpawn {
    id: u64,
    ready: Arc<Mutex<mpsc::Receiver<SpawnResult>>>,
    input: Vec<u8>,
}

impl PendingSpawn {
    fn take_ready(&self) -> Option<SpawnResult> {
        match self.ready.try_lock().ok()?.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("terminal worker exited".into())),
        }
    }
}

impl WorkbenchApp {
    pub(super) fn create_terminal_session(
        &mut self,
        profile: Option<Shell>,
        cwd: Option<PathBuf>,
        background: bool,
    ) -> u64 {
        let id = self.next_terminal_id;
        self.next_terminal_id += 1;
        let palette = TerminalPalette::from_workbench_colors(&self.colors);
        let cols = self.terminal_size.cols;
        let rows = self.terminal_size.rows;
        if !self.live_pty_enabled {
            let idx = self.terminals.len();
            self.terminals
                .push(TerminalSession::headless(id, "shell", cols, rows, palette));
            self.write_shell_prompt(idx, cwd.as_deref());
            if let Some(profile) = profile {
                self.terminals[idx].set_process_title(profile.name);
            }
            return id;
        }
        let cwd = cwd.or_else(|| {
            self.workspace_index
                .as_ref()
                .map(|index| index.root().to_owned())
        });
        let paths = if cwd.is_none() {
            self.workspace_paths.clone()
        } else {
            Vec::new()
        };
        let shell = profile
            .as_ref()
            .map(|p| p.path.clone())
            .or_else(|| self.terminal_settings.shell_override.clone());
        let title = shell
            .clone()
            .or_else(|| std::env::var(if cfg!(windows) { "COMSPEC" } else { "SHELL" }).ok());
        let title = title
            .as_deref()
            .and_then(|s| Path::new(s).file_name()?.to_str())
            .unwrap_or("shell");
        let options = TerminalSpawnOptions {
            id,
            title: None,
            shell,
            args: profile.map(|p| p.args).unwrap_or_default(),
            cols,
            rows,
            palette,
            scrollback_limit: self.terminal_settings.scrollback,
            wake: self.make_wake_cb(),
        };
        let start = move || {
            let cwd = cwd
                .or_else(|| paths.into_iter().find(|p| p.is_dir()))
                .or_else(|| std::env::current_dir().ok())
                .unwrap_or_else(|| PathBuf::from("."));
            TerminalSession::spawn_with_options(&cwd, options).map_err(|e| e.to_string())
        };
        // App::update installs a waker and drains completions for every desktop frame.
        if background || (self.in_ui_frame && self.waker_installed) {
            self.terminals
                .push(TerminalSession::headless(id, title, cols, rows, palette));
            self.queue_terminal_start(id, start);
        } else {
            // Standalone callers without an update loop need a usable PID on return.
            match start() {
                Ok(session) => self.terminals.push(session),
                Err(error) => {
                    self.last_settings_error = Some(format!("failed to spawn PTY: {error}"));
                    let mut shell = TerminalSession::headless(id, "shell", cols, rows, palette);
                    shell.feed_output(b"$ ");
                    self.terminals.push(shell);
                }
            }
        }
        id
    }

    fn queue_terminal_start(
        &mut self,
        id: u64,
        job: impl FnOnce() -> SpawnResult + Send + 'static,
    ) {
        let (tx, rx) = mpsc::sync_channel(1);
        let wake = self.make_wake_cb();
        match thread::Builder::new()
            .name("terminal-start".into())
            .spawn(move || {
                if tx.send(job()).is_ok() {
                    wake();
                }
            }) {
            Ok(_) => self.terminal_split.pending_spawns.push(PendingSpawn {
                id,
                ready: Arc::new(Mutex::new(rx)),
                input: Vec::new(),
            }),
            Err(err) => {
                self.last_settings_error = Some(format!("failed to start PTY worker: {err}"))
            }
        }
    }

    pub(crate) fn write_terminal_input(&mut self, index: usize, bytes: &[u8]) {
        let Some(session) = self.terminals.get(index) else {
            return;
        };
        if let Some(waiting) = self
            .terminal_split
            .pending_spawns
            .iter_mut()
            .find(|p| p.id == session.id)
        {
            waiting.input.extend_from_slice(bytes);
        } else {
            let _ = session.write_input(bytes);
        }
    }

    pub(crate) fn poll_terminal_spawns(&mut self) {
        for i in (0..self.terminal_split.pending_spawns.len()).rev() {
            let Some(result) = self.terminal_split.pending_spawns[i].take_ready() else {
                continue;
            };
            let PendingSpawn { id, input, .. } = self.terminal_split.pending_spawns.swap_remove(i);
            let Some(slot) = self.terminals.iter_mut().find(|s| s.id == id) else {
                if let Ok(session) = result {
                    self.retire_terminal(session);
                }
                continue;
            };
            match result {
                Ok(session) if !input.is_empty() => {
                    // A paste during startup can exceed the PTY buffer. Flush it on
                    // a worker before subsequent input is allowed to overtake it.
                    self.queue_terminal_start(id, move || {
                        session.write_input(&input).map_err(|e| e.to_string())?;
                        Ok(session)
                    });
                }
                Ok(mut session) => {
                    if (slot.cols, slot.rows) != (session.cols, session.rows) {
                        let _ = session.resize(slot.cols, slot.rows);
                    }
                    session.set_process_title(std::mem::take(&mut slot.title));
                    *slot = session;
                }
                Err(error) => {
                    self.last_settings_error = Some(format!("failed to start PTY: {error}"));
                    slot.feed_output(b"Failed to start terminal.\r\n");
                }
            }
        }
    }

    pub(super) fn retire_terminal(&mut self, session: TerminalSession) {
        let pending = &mut self.terminal_split.pending_spawns;
        let waiting = pending
            .iter()
            .position(|p| p.id == session.id)
            .map(|i| pending.swap_remove(i));
        if waiting.is_some() || session.child_pid().is_some() {
            // Both TerminalSession and a completed, unclaimed reply own PTY
            // handles whose Drop joins the reader and reaps the shell.
            if let Err(err) = thread::Builder::new()
                .name("terminal-close".into())
                .spawn(move || drop((waiting, session)))
            {
                self.last_settings_error =
                    Some(format!("failed to start PTY cleanup worker: {err}"));
            }
        }
    }
}

#[cfg(all(test, unix))]
#[test]
fn closing_before_a_live_pty_is_published_never_waits_for_the_worker_or_leaks_the_child() {
    use std::time::{Duration, Instant};

    let mut app = WorkbenchApp::new(Vec::new());
    let id = app.spawn_editor_session();
    let (started, pid) = mpsc::sync_channel(1);
    let (release, barrier) = mpsc::sync_channel(1);
    let timeout = Duration::from_secs(5);
    app.queue_terminal_start(id, move || {
        let mut session =
            TerminalSession::spawn(Path::new("/"), Some("/bin/cat"), 80, 24, Box::new(|| {}))
                .unwrap();
        session.id = id;
        started.send(session.child_pid().unwrap()).unwrap();
        // Hold the result until after close. Waiting for the worker on the UI
        // thread would time out and disconnect this barrier before release.
        barrier.recv_timeout(timeout).unwrap();
        Ok(session)
    });
    let pid = pid.recv_timeout(timeout).unwrap();
    app.kill_active_terminal();
    assert!(app.terminal_split.pending_spawns.is_empty());
    release.send(()).unwrap();
    let start = Instant::now();
    while std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .output()
        .unwrap()
        .status
        .success()
    {
        assert!(start.elapsed() < timeout, "orphaned PTY {pid}");
        thread::sleep(Duration::from_millis(10));
    }
    app.poll_terminal_spawns();
    assert!(app.terminals.iter().all(|s| s.id != id));
}
