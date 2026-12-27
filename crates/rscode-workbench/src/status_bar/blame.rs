//! Current-line Git attribution (extensions/git/src/blame.ts, GitBlameStatusBarItem).
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{SystemTime, UNIX_EPOCH};

use cpui::Ui;
use rscode_workspace::strip_windows_verbatim_prefix;

use crate::WorkbenchApp;

#[derive(Default)]
struct Attribution {
    path: PathBuf,
    line: u32,
    version: u64,
    pending: Option<Receiver<Option<String>>>,
    label: Option<Rc<str>>,
}

pub(super) fn current(app: &WorkbenchApp, ui: &mut Ui<'_>, line: u32) -> Option<Rc<str>> {
    let buffer = &app.active_buffer_entry()?.buffer;
    let path = buffer.path()?;
    let root = app.workspace_index.as_ref()?.root();
    let rel = path.strip_prefix(root).ok()?;
    if buffer.is_dirty() || !app.scm_view.has_git_repo() || rel.as_os_str().is_empty() {
        return None;
    }

    // blame.ts:403 hides the untouched initial caret, but not a return to the first byte.
    let selections = buffer.selections().as_slice();
    let at_start = selections.len() == 1 && selections[0].head == 0 && selections[0].anchor == 0;
    let navigated = ui.local_mut(
        ("blame-selection", path),
        || false,
        |moved| {
            *moved |= !at_start;
            *moved
        },
    );
    if !navigated {
        return None;
    }
    let wake = ui.waker();
    let key = (
        "line-attribution",
        app.scm_view
            .status_branch_label()
            .or(app.git_branch.as_deref()),
        app.scm_view.uncommitted_badge_str(),
    );
    ui.local_mut(key, Attribution::default, |state| {
        // Keep at most one lookup in flight while navigating. Discard obsolete results.
        if let Some(rx) = &state.pending {
            state.label = match rx.try_recv() {
                Ok(label) => label.map(Rc::from),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => None,
            };
            state.pending = None;
        }
        if state.line != line || state.path != path || state.version != buffer.version() {
            state.path = path.to_owned();
            state.line = line;
            state.version = buffer.version();
            state.label = None;
            let root = strip_windows_verbatim_prefix(root);
            let rel = rel.to_owned();
            let (tx, rx) = mpsc::sync_channel(1);
            let worker = std::thread::Builder::new()
                .name("rscode-blame".into())
                .spawn(move || {
                    let _ = tx.send(lookup(&root, &rel, line));
                    wake.wake();
                });
            if worker.is_ok() {
                state.pending = Some(rx);
            }
        }
        state.label.clone()
    })
}

fn lookup(root: &Path, rel: &Path, line: u32) -> Option<String> {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "blame",
            "--line-porcelain",
            "-L",
            &format!("{line},+1"),
            "--",
        ])
        .arg(rel)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse(
        &String::from_utf8_lossy(&output.stdout),
        SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs(),
    )
}

fn parse(data: &str, now: u64) -> Option<String> {
    let id = data.split_whitespace().next()?;
    if id.bytes().all(|b| b == b'0') {
        return Some("Not Committed Yet".into());
    }
    let author = data.lines().find_map(|s| s.strip_prefix("author "))?;
    let time = data
        .lines()
        .find_map(|s| s.strip_prefix("author-time "))?
        .parse::<u64>()
        .ok()?;
    // extensions/git/src/util.ts: fromNow(date, true, true).
    let seconds = now.abs_diff(time);
    if seconds < 30 {
        return Some(format!("{author} (now)"));
    }
    let (unit, span) = [
        ("year", 365 * 86400),
        ("month", 30 * 86400),
        ("week", 7 * 86400),
        ("day", 86400),
        ("hour", 3600),
        ("minute", 60),
        ("second", 1),
    ]
    .into_iter()
    .find(|&(_, span)| seconds >= span)?;
    let count = seconds / span;
    let suffix = if count == 1 { "" } else { "s" };
    Some(if time > now {
        format!("{author} (in {count} {unit}{suffix})")
    } else {
        format!("{author} ({count} {unit}{suffix} ago)")
    })
}

#[test]
fn reads_git_porcelain_author_and_time() {
    let record = "ab12 1 1 1\nauthor Jane Doe\nauthor-time 100\n\tbody";
    assert_eq!(parse(record, 129).as_deref(), Some("Jane Doe (now)"));
    assert_eq!(parse(record, 130).as_deref(), Some("Jane Doe (30 seconds ago)"));
    assert_eq!(
        parse(record, 3700).as_deref(),
        Some("Jane Doe (1 hour ago)")
    );
    assert_eq!(parse("0000 1 1 1", 0).as_deref(), Some("Not Committed Yet"));
    assert!(parse("bad data", 100).is_none());
}

#[test]
fn status_tracks_the_author_of_the_active_line() {
    use cpui_test::{Harness, Role, Setup};
    use std::{fs, time::Duration};

    let root = std::env::temp_dir().join(format!("rscode-blame-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "-q"]);
    for (name, body) in [("Ada", "first\n"), ("Bea", "first\nsecond\n")] {
        fs::write(root.join("two lines.txt"), body).unwrap();
        git(&["add", "two lines.txt"]);
        git(&[
            "-c",
            &format!("user.name={name}"),
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--no-gpg-sign",
            "-qm",
            name,
        ]);
    }
    let mut app = WorkbenchApp::new(vec![root.clone()]);
    app.apply_settings_jsonc(Some(r#"{ "editor.accessibilitySupport": "on" }"#), None)
        .unwrap();
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    assert!(app.open_file(Path::new("two lines.txt"), false));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    for (key, name) in [(cpui::Key::Right, "Ada ("), (cpui::Key::Down, "Bea (")] {
        h.key(key);
        let visible = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            h.advance(Duration::from_millis(20));
            h.all(Role::Label)
                .iter()
                .any(|el| el.name().is_some_and(|s| s.starts_with(name)))
        });
        assert!(visible, "{name} missing from status bar");
    }
    assert!(h.find(Role::Label, "Screen Reader Optimized").is_some());
    drop(h);
    fs::remove_dir_all(root).unwrap();
}
