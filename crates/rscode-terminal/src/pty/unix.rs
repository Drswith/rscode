//! Unix PTY backend built directly on POSIX `libc::openpty`, `fork`, `execve`, and `ioctl`.
//!
//! Every `unsafe` block carries an explicit `// SAFETY:` justification. Between `fork()` and
//! `execve()`/`_exit(127)`, the child executes **only** async-signal-safe syscalls with zero heap
//! allocations and zero `environ` mutation so spawning is safe inside multi-threaded processes.

use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use super::PtyEvent;

const READ_CHUNK_SIZE: usize = 16_384;
const MAX_COALESCE_BYTES: usize = 64 * 1024;
const SHUTDOWN_GRACE: Duration = Duration::from_millis(150);
const REAP_POLL_INTERVAL: Duration = Duration::from_millis(10);
const EXIT_SENTINEL: u32 = u32::MAX;

/// Resolves a bare executable name against `PATH` in the parent process before `fork()`,
/// so the child can invoke strictly async-signal-safe `libc::execve`.
fn resolve_program_for_execve(program: &str) -> Result<CString> {
    if program.contains('/') {
        return CString::new(program).context("shell program contains interior NUL byte");
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(program);
            if let Ok(meta) = std::fs::metadata(&candidate)
                && meta.is_file()
                && (meta.permissions().mode() & 0o111) != 0
            {
                return cstring_from_os_str(candidate.as_os_str());
            }
        }
    }
    CString::new(program).context("shell program contains interior NUL byte")
}

pub(crate) struct PtyHandle {
    /// Master PTY file descriptor (`-1` after close), guarded to prevent write/close races.
    master_fd: Mutex<i32>,
    /// Child process ID (also its process group ID via `setsid()`).
    child_pid: libc::pid_t,
    /// Reaped exit status (`EXIT_SENTINEL` while still running; raw `i32 as u32` once exited).
    exit_code: Arc<AtomicU32>,
    /// Whether `waitpid` has already reaped `child_pid`.
    reaped: Arc<AtomicBool>,
    /// Self-pipe write end used to wake the reader thread promptly on shutdown (`-1` if closed).
    shutdown_write_fd: Mutex<i32>,
    /// Output/exit channel from the reader thread.
    rx: Receiver<PtyEvent>,
    /// Background reader/reaper thread handle.
    reader_thread: Option<JoinHandle<()>>,
}

fn cstring_from_os_str(s: &OsStr) -> Result<CString> {
    CString::new(s.as_bytes()).context("PTY string argument contains interior NUL byte")
}

fn decode_wait_status(status: libc::c_int) -> i32 {
    if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else if libc::WIFSIGNALED(status) {
        128 + libc::WTERMSIG(status)
    } else {
        -1
    }
}

fn create_wakeup_pipe() -> Result<(i32, i32)> {
    let mut fds = [-1i32; 2];
    // SAFETY: `fds` is a valid 2-element array for `pipe(2)`.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        bail!("pipe failed: {}", std::io::Error::last_os_error());
    }
    // SAFETY: Both pipe fds were just returned by `pipe(2)` and are valid open fds.
    unsafe {
        for fd in fds {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
            }
            let status_flags = libc::fcntl(fd, libc::F_GETFL);
            if status_flags >= 0 {
                libc::fcntl(fd, libc::F_SETFL, status_flags | libc::O_NONBLOCK);
            }
        }
    }
    Ok((fds[0], fds[1]))
}

fn last_errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

fn reader_loop(
    master_fd: i32,
    shutdown_read_fd: i32,
    child_pid: libc::pid_t,
    tx: Sender<PtyEvent>,
    exit_code: Arc<AtomicU32>,
    reaped: Arc<AtomicBool>,
    wake: Arc<Box<dyn Fn() + Send + Sync>>,
) {
    let mut buf = [0u8; READ_CHUNK_SIZE];
    let mut batch: Vec<u8> = Vec::new();
    let mut eof = false;

    while !eof {
        let mut pfds = [
            libc::pollfd {
                fd: master_fd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: shutdown_read_fd,
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let nfds = if shutdown_read_fd >= 0 { 2 } else { 1 };

        // SAFETY: `pfds` is a valid initialized slice of length `nfds`.
        let ready = unsafe { libc::poll(pfds.as_mut_ptr(), nfds, -1) };
        if ready < 0 {
            if last_errno() == libc::EINTR {
                continue;
            }
            break;
        }

        if nfds == 2 && (pfds[1].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR)) != 0 {
            break;
        }

        if (pfds[0].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR)) != 0 {
            loop {
                // SAFETY: `master_fd` stays open until after `reader_thread` is joined in
                // `shutdown()`; `buf` is a valid writable byte buffer.
                let n = unsafe {
                    libc::read(master_fd, buf.as_mut_ptr().cast::<libc::c_void>(), buf.len())
                };
                if n > 0 {
                    batch.extend_from_slice(&buf[..n as usize]);
                    if batch.len() >= MAX_COALESCE_BYTES {
                        let out = std::mem::take(&mut batch);
                        let _ = tx.send(PtyEvent::Output(out));
                        wake();
                    }
                    // Check without blocking whether more bytes are immediately queued.
                    let mut p = libc::pollfd {
                        fd: master_fd,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    // SAFETY: `p` is a valid stack `pollfd`.
                    let more = unsafe { libc::poll(&mut p, 1, 0) };
                    if more > 0 && (p.revents & libc::POLLIN) != 0 {
                        continue;
                    }
                    break;
                } else if n == 0 {
                    eof = true;
                    break;
                } else {
                    let err = last_errno();
                    if err == libc::EINTR {
                        continue;
                    }
                    if err == libc::EAGAIN || err == libc::EWOULDBLOCK {
                        break;
                    }
                    // On Linux, reading from PTY master after slave closes returns EIO.
                    eof = true;
                    break;
                }
            }

            if !batch.is_empty() {
                let out = std::mem::take(&mut batch);
                let _ = tx.send(PtyEvent::Output(out));
                wake();
            }

            if (pfds[0].revents & libc::POLLHUP) != 0 && !eof {
                // Wait briefly only if there are no readable bytes left; loop once to drain.
                let mut p = libc::pollfd {
                    fd: master_fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: `p` is a valid stack `pollfd`.
                let more = unsafe { libc::poll(&mut p, 1, 0) };
                if more <= 0 || (p.revents & libc::POLLIN) == 0 {
                    eof = true;
                }
            }
        }
    }

    // Reap naturally exited child if we hit EOF without explicit shutdown.
    if eof && !reaped.load(Ordering::Acquire) {
        let mut status: libc::c_int = 0;
        // SAFETY: `child_pid` is our live direct child; `status` is a valid stack out-pointer.
        let waited = unsafe { libc::waitpid(child_pid, &mut status, libc::WNOHANG) };
        if waited == child_pid {
            reaped.store(true, Ordering::Release);
            let code = decode_wait_status(status);
            exit_code.store(code as u32, Ordering::Release);
            let _ = tx.send(PtyEvent::Exited(code));
            wake();
        }
    }
}

impl PtyHandle {
    pub(crate) fn spawn(
        cwd: &Path,
        program: &str,
        args: &[String],
        cols: u16,
        rows: u16,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Result<Self> {
        let mut master: libc::c_int = -1;
        let mut slave: libc::c_int = -1;
        let mut ws = libc::winsize {
            ws_row: rows.max(1),
            ws_col: cols.max(2),
            ws_xpixel: 0,
            ws_ypixel: 0,
        };

        // SAFETY: `master` and `slave` are valid stack out-pointers; `ws` is initialized; name
        // and termios pointers may be null per POSIX/BSD `openpty`.
        // macOS/BSD declare `winp` as `*mut winsize` while Linux glibc declares `*const winsize`.
        #[allow(clippy::unnecessary_mut_passed)]
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut ws,
            )
        };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            bail!("openpty failed: {err}");
        }

        // Prevent master and slave fds from leaking into concurrent fork()/execve() children.
        // (`dup2` to 0/1/2 in our forked child clears FD_CLOEXEC on those standard descriptors.)
        // SAFETY: `master` and `slave` are valid open file descriptors returned by `openpty`.
        unsafe {
            for fd in [master, slave] {
                let flags = libc::fcntl(fd, libc::F_GETFD);
                if flags >= 0 {
                    libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
                }
            }
        }

        // Pre-allocate ALL CStrings, resolved executable path, and argv/envp pointer arrays
        // BEFORE `fork()` so the child performs zero heap allocations between `fork()` and
        // `execve()`/`_exit(127)`.
        let resolved_prog_c = match resolve_program_for_execve(program) {
            Ok(c) => c,
            Err(e) => {
                // SAFETY: `master` and `slave` are valid open fds owned exclusively by this fn.
                unsafe {
                    libc::close(master);
                    libc::close(slave);
                }
                return Err(e);
            }
        };

        let prog_c = match CString::new(program) {
            Ok(c) => c,
            Err(e) => {
                // SAFETY: `master` and `slave` are valid open fds owned exclusively by this fn.
                unsafe {
                    libc::close(master);
                    libc::close(slave);
                }
                return Err(e).context("shell program contains interior NUL byte");
            }
        };

        let cwd_c = match cstring_from_os_str(cwd.as_os_str()) {
            Ok(c) => c,
            Err(e) => {
                // SAFETY: `master` and `slave` are valid open fds owned exclusively by this fn.
                unsafe {
                    libc::close(master);
                    libc::close(slave);
                }
                return Err(e);
            }
        };

        let mut arg_cstrings: Vec<CString> = Vec::with_capacity(1 + args.len());
        arg_cstrings.push(prog_c.clone());
        for arg in args {
            match CString::new(arg.as_str()) {
                Ok(c) => arg_cstrings.push(c),
                Err(e) => {
                    // SAFETY: `master` and `slave` are valid open fds owned exclusively by this fn.
                    unsafe {
                        libc::close(master);
                        libc::close(slave);
                    }
                    return Err(e).context("shell argument contains interior NUL byte");
                }
            }
        }

        let mut argv_ptrs: Vec<*const libc::c_char> = Vec::with_capacity(arg_cstrings.len() + 1);
        for c in &arg_cstrings {
            argv_ptrs.push(c.as_ptr());
        }
        argv_ptrs.push(ptr::null());

        let term_env = CString::new("TERM=xterm-256color").expect("static string has no NUL");
        let colorterm_env = CString::new("COLORTERM=truecolor").expect("static string has no NUL");

        let mut env_cstrings: Vec<CString> = Vec::new();
        for (k, v) in std::env::vars_os() {
            if k == "TERM" || k == "COLORTERM" {
                continue;
            }
            let mut bytes = Vec::with_capacity(k.as_bytes().len() + 1 + v.as_bytes().len());
            bytes.extend_from_slice(k.as_bytes());
            bytes.push(b'=');
            bytes.extend_from_slice(v.as_bytes());
            if let Ok(c) = CString::new(bytes) {
                env_cstrings.push(c);
            }
        }
        env_cstrings.push(term_env);
        env_cstrings.push(colorterm_env);

        let mut envp_ptrs: Vec<*const libc::c_char> = Vec::with_capacity(env_cstrings.len() + 1);
        for c in &env_cstrings {
            envp_ptrs.push(c.as_ptr());
        }
        envp_ptrs.push(ptr::null());

        // Create wakeup self-pipe before `fork()` so pipe failure never leaves an orphan child.
        let (shutdown_read_fd, shutdown_write_fd) = match create_wakeup_pipe() {
            Ok(pair) => pair,
            Err(err) => {
                // SAFETY: `master` and `slave` are valid open fds owned exclusively by this fn.
                unsafe {
                    libc::close(master);
                    libc::close(slave);
                }
                return Err(err);
            }
        };

        // SAFETY: All CStrings and pointer arrays are initialized above. The child branch calls
        // only async-signal-safe POSIX functions and never allocates or touches Rust locks.
        let pid = unsafe { libc::fork() };
        if pid < 0 {
            let err = std::io::Error::last_os_error();
            // SAFETY: All four fds are valid open fds owned exclusively by this fn.
            unsafe {
                libc::close(master);
                libc::close(slave);
                libc::close(shutdown_read_fd);
                libc::close(shutdown_write_fd);
            }
            bail!("fork failed: {err}");
        }

        if pid == 0 {
            // Child process — async-signal-safe syscalls ONLY.
            // SAFETY: Freshly forked child; pre-allocated buffers remain valid until `execve`
            // replaces the address space or `_exit(127)` terminates the process.
            unsafe {
                for sig in [
                    libc::SIGINT,
                    libc::SIGQUIT,
                    libc::SIGTERM,
                    libc::SIGHUP,
                    libc::SIGPIPE,
                ] {
                    libc::signal(sig, libc::SIG_DFL);
                }

                libc::close(master);
                libc::close(shutdown_read_fd);
                libc::close(shutdown_write_fd);

                if libc::setsid() < 0 {
                    libc::_exit(127);
                }

                #[allow(clippy::unnecessary_cast)]
                if libc::ioctl(slave, libc::TIOCSCTTY as _, 0) < 0 {
                    libc::_exit(127);
                }

                if libc::dup2(slave, libc::STDIN_FILENO) < 0
                    || libc::dup2(slave, libc::STDOUT_FILENO) < 0
                    || libc::dup2(slave, libc::STDERR_FILENO) < 0
                {
                    libc::_exit(127);
                }

                if slave > libc::STDERR_FILENO {
                    libc::close(slave);
                }

                if libc::chdir(cwd_c.as_ptr()) != 0 {
                    libc::_exit(127);
                }

                libc::execve(
                    resolved_prog_c.as_ptr(),
                    argv_ptrs.as_ptr(),
                    envp_ptrs.as_ptr(),
                );
                libc::_exit(127);
            }
        }

        // Parent process: close slave immediately so EOF is delivered when child exits.
        // SAFETY: `slave` is a valid open fd no longer needed by the parent.
        unsafe {
            libc::close(slave);
        }

        drop(envp_ptrs);
        drop(env_cstrings);
        drop(argv_ptrs);
        drop(arg_cstrings);
        drop(cwd_c);
        drop(prog_c);
        drop(resolved_prog_c);

        // Set master non-blocking for coalesced reads in the reader thread while writes loop on
        // EAGAIN/EINTR as needed.
        // SAFETY: `master` is a valid open fd owned exclusively by this `PtyHandle`.
        unsafe {
            let status_flags = libc::fcntl(master, libc::F_GETFL);
            if status_flags >= 0 {
                libc::fcntl(master, libc::F_SETFL, status_flags | libc::O_NONBLOCK);
            }
        }

        let (tx, rx) = mpsc::channel();
        let exit_code = Arc::new(AtomicU32::new(EXIT_SENTINEL));
        let reaped = Arc::new(AtomicBool::new(false));
        let exit_code_reader = Arc::clone(&exit_code);
        let reaped_reader = Arc::clone(&reaped);
        let wake = Arc::new(wake);

        let reader_thread = match thread::Builder::new()
            .name(format!("rscode-pty-{pid}"))
            .spawn(move || {
                reader_loop(
                    master,
                    shutdown_read_fd,
                    pid,
                    tx,
                    exit_code_reader,
                    reaped_reader,
                    wake,
                );
                // SAFETY: `shutdown_read_fd` is owned exclusively by this reader thread.
                unsafe {
                    libc::close(shutdown_read_fd);
                }
            }) {
            Ok(handle) => Some(handle),
            Err(err) => {
                // SAFETY: Thread spawn failed; close all owned fds and terminate/reap the child.
                unsafe {
                    libc::close(master);
                    libc::close(shutdown_read_fd);
                    libc::close(shutdown_write_fd);
                    libc::kill(-pid, libc::SIGHUP);
                    libc::kill(-pid, libc::SIGKILL);
                    let mut status: libc::c_int = 0;
                    libc::waitpid(pid, &mut status, 0);
                }
                return Err(err).context("failed to spawn PTY reader thread");
            }
        };

        Ok(Self {
            master_fd: Mutex::new(master),
            child_pid: pid,
            exit_code,
            reaped,
            shutdown_write_fd: Mutex::new(shutdown_write_fd),
            rx,
            reader_thread,
        })
    }

    pub(crate) fn write_input(&self, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let guard = self
            .master_fd
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let fd = *guard;
        if fd < 0 {
            bail!("PTY master is already closed");
        }

        let mut offset = 0usize;
        while offset < bytes.len() {
            let chunk = &bytes[offset..];
            // SAFETY: `fd` is valid and held under `master_fd` mutex; `chunk` is a valid readable slice.
            let written = unsafe {
                libc::write(fd, chunk.as_ptr().cast::<libc::c_void>(), chunk.len())
            };
            if written > 0 {
                offset += written as usize;
            } else if written < 0 {
                let err = last_errno();
                if err == libc::EINTR {
                    continue;
                }
                if err == libc::EAGAIN || err == libc::EWOULDBLOCK {
                    let mut p = libc::pollfd {
                        fd,
                        events: libc::POLLOUT,
                        revents: 0,
                    };
                    // SAFETY: `p` is a valid stack `pollfd`.
                    let _ = unsafe { libc::poll(&mut p, 1, 50) };
                    continue;
                }
                return Err(std::io::Error::from_raw_os_error(err))
                    .context("failed writing to PTY master");
            } else {
                bail!("PTY master write returned 0 bytes");
            }
        }
        Ok(())
    }

    pub(crate) fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        let guard = self
            .master_fd
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let fd = *guard;
        if fd < 0 {
            return Ok(());
        }
        let ws = libc::winsize {
            ws_row: rows.max(1),
            ws_col: cols.max(2),
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY: `fd` is a valid PTY master fd locked by `master_fd`, and `ws` is a valid
        // initialized `winsize` struct passed to `TIOCSWINSZ`.
        #[allow(clippy::unnecessary_cast)]
        let rc = unsafe { libc::ioctl(fd, libc::TIOCSWINSZ as _, &ws) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            bail!("TIOCSWINSZ failed: {err}");
        }
        Ok(())
    }

    pub(crate) fn try_recv(&self) -> Option<PtyEvent> {
        self.rx.try_recv().ok()
    }

    pub(crate) fn exit_code(&self) -> Option<i32> {
        let raw = self.exit_code.load(Ordering::Acquire);
        if raw == EXIT_SENTINEL {
            None
        } else {
            Some(raw as i32)
        }
    }

    pub(crate) fn child_pid(&self) -> u32 {
        self.child_pid as u32
    }

    pub(crate) fn shutdown(&mut self) {
        // 1. Signal reader thread to exit its `poll()` loop before we close `master_fd`.
        if let Ok(mut wfd_guard) = self.shutdown_write_fd.lock() {
            let wfd = *wfd_guard;
            if wfd >= 0 {
                let byte = [1u8];
                // SAFETY: `wfd` is a valid pipe write end owned exclusively by this struct.
                unsafe {
                    let _ = libc::write(wfd, byte.as_ptr().cast::<libc::c_void>(), 1);
                    libc::close(wfd);
                }
                *wfd_guard = -1;
            }
        }

        // 2. Join reader thread so no thread touches `master_fd` when we close it below.
        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }

        // 3. Capture the foreground process group before closing master fd (delivers HUP to slave).
        let mut fg_pgid: libc::pid_t = -1;
        // SAFETY: `getpgrp` has no preconditions and never fails.
        let own_pgid = unsafe { libc::getpgrp() };
        if let Ok(mut fd_guard) = self.master_fd.lock() {
            let fd = *fd_guard;
            if fd >= 0 {
                // SAFETY: `fd` is a valid PTY master fd and no reader/writer thread can access it
                // after step 2.
                unsafe {
                    fg_pgid = libc::tcgetpgrp(fd);
                    libc::close(fd);
                }
                *fd_guard = -1;
            }
        }

        let pid = self.child_pid;
        if pid <= 0 {
            return;
        }
        let distinct_fg = (fg_pgid > 1 && fg_pgid != pid && fg_pgid != own_pgid).then_some(fg_pgid);

        // 4. Signal the child process group (and foreground job pgid if distinct) with SIGHUP + SIGTERM.
        // SAFETY: `pid` is the session/process group ID created by `setsid()` in the child, and
        // `distinct_fg` was returned by `tcgetpgrp(master_fd)` and excluded `own_pgid`.
        unsafe {
            libc::kill(-pid, libc::SIGHUP);
            libc::kill(-pid, libc::SIGTERM);
            if let Some(fg) = distinct_fg {
                libc::kill(-fg, libc::SIGHUP);
                libc::kill(-fg, libc::SIGTERM);
            }
        }

        // 5. Poll `waitpid(..., WNOHANG)` up to SHUTDOWN_GRACE (~150 ms).
        let deadline = Instant::now() + SHUTDOWN_GRACE;
        while Instant::now() < deadline {
            if !self.reaped.load(Ordering::Acquire) {
                let mut status: libc::c_int = 0;
                // SAFETY: `pid` is our direct child and `status` is a valid stack out-pointer.
                let res = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
                if res == pid {
                    self.reaped.store(true, Ordering::Release);
                    let code = decode_wait_status(status);
                    self.exit_code.store(code as u32, Ordering::Release);
                } else if res < 0 {
                    self.reaped.store(true, Ordering::Release);
                }
            }

            // Check whether any process remains in either group (e.g. background grandchildren).
            // SAFETY: signal 0 only probes existence of the target process group.
            let group_alive = unsafe { libc::kill(-pid, 0) } == 0
                || distinct_fg.is_some_and(|fg| unsafe { libc::kill(-fg, 0) } == 0);
            if self.reaped.load(Ordering::Acquire) && !group_alive {
                return;
            }
            thread::sleep(REAP_POLL_INTERVAL);
        }

        // 6. Escalate to SIGKILL on the process group(s) and perform final blocking waitpid.
        // SAFETY: `pid` is our child's process group ID; `distinct_fg` is its PTY foreground pgid.
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
            if let Some(fg) = distinct_fg {
                libc::kill(-fg, libc::SIGKILL);
            }
        }

        if !self.reaped.load(Ordering::Acquire) {
            let mut status: libc::c_int = 0;
            // SAFETY: `pid` is our un-reaped direct child; `status` is a valid out-pointer.
            let res = unsafe { libc::waitpid(pid, &mut status, 0) };
            if res == pid {
                self.reaped.store(true, Ordering::Release);
                let code = decode_wait_status(status);
                self.exit_code.store(code as u32, Ordering::Release);
            } else {
                self.reaped.store(true, Ordering::Release);
            }
        }
    }
}

impl Drop for PtyHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use rscode_theme::Rgba8;

    use crate::{TerminalPalette, TerminalSession};

    fn wait_for<F>(session: &mut TerminalSession, timeout: Duration, mut pred: F) -> String
    where
        F: FnMut(&TerminalSession, &str) -> bool,
    {
        let deadline = Instant::now() + timeout;
        loop {
            session.drain_pty_output();
            let mut snapshot = String::new();
            for r in 0..session.rows {
                for cell in session.visible_row(r) {
                    snapshot.push(cell.ch);
                }
                snapshot.push('\n');
            }
            if pred(session, &snapshot) {
                return snapshot;
            }
            if Instant::now() >= deadline {
                panic!("timed out waiting for PTY condition:\n{snapshot}");
            }
            thread::sleep(Duration::from_millis(15));
        }
    }

    fn pid_is_esrch(pid: i32) -> bool {
        // SAFETY: Signal 0 only probes process existence without delivering a signal.
        let rc = unsafe { libc::kill(pid, 0) };
        rc == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }

    #[test]
    fn live_pty_ansi_wake_resize_alt_screen_and_process_tree_cleanup() {
        let wake_hits = Arc::new(AtomicUsize::new(0));
        let wake_clone = Arc::clone(&wake_hits);
        let palette = TerminalPalette::dark_modern();

        let mut session = TerminalSession::spawn(
            std::env::temp_dir().as_path(),
            Some("/bin/sh"),
            80,
            24,
            Box::new(move || {
                wake_clone.fetch_add(1, Ordering::Relaxed);
            }),
        )
        .expect("spawn /bin/sh PTY");

        let shell_pid = session.child_pid().expect("child pid present") as i32;

        // 1. ANSI color output + wake callback (split literal so echoed command cannot match)
        session
            .write_input(b"printf '\\033[31m%s%s\\033[0m\\r\\n' RED MARKER\n")
            .expect("write ANSI printf");
        let text = wait_for(&mut session, Duration::from_secs(5), |sess, _| {
            (0..sess.rows).any(|r| {
                sess.visible_row(r).windows(9).any(|w| {
                    w[0].ch == 'R'
                        && w[1].ch == 'E'
                        && w[2].ch == 'D'
                        && w[3].ch == 'M'
                        && w[4].ch == 'A'
                        && w[5].ch == 'R'
                        && w[6].ch == 'K'
                        && w[7].ch == 'E'
                        && w[8].ch == 'R'
                        && w[0].fg == palette.ansi[1]
                        && w[0].fg != Rgba8::rgb(0x123456)
                })
            })
        });
        assert!(
            wake_hits.load(Ordering::Relaxed) > 0,
            "wake callback must fire:\n{text}"
        );

        // 2. Dynamic resize -> `stty size` inside the live shell must report new rows/cols
        session.resize(102, 31).expect("resize PTY");
        session
            .write_input(b"echo STTY=$(stty size)\n")
            .expect("write stty size");
        wait_for(&mut session, Duration::from_secs(5), |_, snap| {
            snap.contains("STTY=31 102")
        });

        // 3. Alternate screen enter/exit via live PTY
        session
            .write_input(b"printf '\\033[?1049h%s%s' ALT _ACTIVE\n")
            .expect("enter alt screen");
        wait_for(&mut session, Duration::from_secs(5), |sess, snap| {
            sess.is_alt_screen() && snap.contains("ALT_ACTIVE")
        });
        session
            .write_input(b"printf '\\033[?1049l%s%s\\r\\n' BACK _PRIMARY\n")
            .expect("exit alt screen");
        wait_for(&mut session, Duration::from_secs(5), |sess, snap| {
            !sess.is_alt_screen() && snap.contains("BACK_PRIMARY")
        });

        // 4. Spawn foreground subshell with a background grandchild `sleep 30`, record its PID,
        //    drop session, and assert BOTH shell PID and grandchild PID return ESRCH.
        //    (Single-quoted for sh -c so interactive bash 3.2 does not expand `!` as history.)
        session
            .write_input(b"sh -c 'sleep 30 & printf \"GC_PID=%s%s\\n\" \"$!\" _DONE; wait'\n")
            .expect("spawn grandchild sleep");
        let gc_screen = wait_for(&mut session, Duration::from_secs(5), |_, snap| {
            snap.lines().any(|line| {
                if let Some(start) = line.find("GC_PID=") {
                    let rest = &line[start + "GC_PID=".len()..];
                    if let Some(end) = rest.find("_DONE") {
                        return rest[..end].trim().parse::<i32>().is_ok();
                    }
                }
                false
            })
        });
        let gc_pid: i32 = gc_screen
            .lines()
            .filter_map(|line| {
                let start = line.find("GC_PID=")? + "GC_PID=".len();
                let rest = &line[start..];
                let end = rest.find("_DONE")?;
                rest[..end].trim().parse::<i32>().ok()
            })
            .next_back()
            .expect("parse grandchild PID");
        assert!(gc_pid > 0);
        assert!(
            !pid_is_esrch(gc_pid),
            "grandchild sleep pid {gc_pid} should be alive before drop"
        );

        drop(session);

        // Wait briefly for OS kernel to finalize killed process table entries.
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if pid_is_esrch(shell_pid) && pid_is_esrch(gc_pid) {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }

        assert!(
            pid_is_esrch(shell_pid),
            "shell pid {shell_pid} must return ESRCH after session drop"
        );
        assert!(
            pid_is_esrch(gc_pid),
            "grandchild pid {gc_pid} must return ESRCH after session drop"
        );
    }
}
