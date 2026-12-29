//! Explorer, Source Control and terminal interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use std::{env, fs, path::Path, process::Command};
use support::{Desktop, center, desktop, fixture, icon, label, shortcut, wait_for};

// WorkspaceIndex also starts a Git reader. Run the whole case under an isolated
// home so even commands launched internally inherit the same Git restrictions.
fn isolated(run: impl FnOnce(&Path)) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if env::var("RSCODE_VIEWS_CHILD").as_deref() == Ok(name) {
        assert!(env::current_dir().unwrap().join("hooks").is_dir());
        let project = fixture();
        run(&project.0);
        return;
    }
    let home = fixture();
    let root = &home.0;
    let user = root.join("a");
    fs::create_dir_all(user.join("src")).unwrap();
    fs::create_dir(root.join("ab")).unwrap();
    let hooks = root.join("hooks");
    fs::create_dir(&hooks).unwrap();
    fs::write(root.join("config"), "").unwrap();
    let mut cmd = Command::new(env::current_exe().unwrap());
    cmd.env_clear();
    for key in [
        "PATH",
        "TMPDIR",
        "TMP",
        "TEMP",
        "SYSTEMROOT",
        "WINDIR",
        "LD_LIBRARY_PATH",
        "DYLD_FALLBACK_LIBRARY_PATH",
        "DYLD_LIBRARY_PATH",
        "PATHEXT",
    ] {
        if let Some(v) = env::var_os(key) {
            cmd.env(key, v);
        }
    }
    let o = cmd
        .current_dir(root)
        .env("RSCODE_VIEWS_CHILD", name)
        .env("HOME", &user)
        .env("USERPROFILE", &user)
        .env("XDG_CONFIG_HOME", root)
        .env("GIT_CONFIG_GLOBAL", root.join("config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_TEMPLATE_DIR", &hooks)
        .env("GIT_CONFIG_COUNT", "3")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", &hooks)
        .env("GIT_CONFIG_KEY_1", "core.fsmonitor")
        .env("GIT_CONFIG_VALUE_1", "false")
        .env("GIT_CONFIG_KEY_2", "commit.gpgSign")
        .env("GIT_CONFIG_VALUE_2", "false")
        .args([
            "--exact",
            name,
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
            "--color",
            "never",
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        out.contains("running 1 test"),
        "missing child {name}: {out} {err}"
    );
    if !o.status.success()
        && err.matches("panicked at").count() == 1
        && out.contains("1 failed")
        && let Some(line) = err
            .lines()
            .skip_while(|s| !s.contains("panicked at"))
            .nth(1)
        && line.starts_with("[RK-")
    {
        panic!("{line}")
    }
    assert!(
        o.status.success() && out.contains("1 passed") && !err.contains("panicked at"),
        "{name}: {out} {err}"
    );
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn repo(dir: &Path, files: &[&str]) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "--template=", "-b", "main"]);
    git(dir, &["config", "user.name", "Fixture"]);
    git(dir, &["config", "user.email", "test@example.invalid"]);
    for name in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "a\n").unwrap();
    }
    git(dir, &["add", "--", "."]);
    git(dir, &["commit", "--allow-empty", "-m", "initial"]);
}

use lsp_types::{Diagnostic, DiagnosticSeverity as Severity, Position, Range};
use rscode_vsix::{HttpTransport, VsixError};
use std::{sync::Arc, time::Duration};
struct Offline;
impl HttpTransport for Offline {
    fn get_bytes(&self, _: &str) -> Result<Vec<u8>, VsixError> {
        Err(VsixError::Transport("offline".to_string()))
    }
}

fn window(root: &Path) -> Desktop {
    let ws = root.join("repo");
    let settings = serde_json::json!({
     "workbench.experimental.modernUI":true,
     "workbench.colorCustomizations":{
       "editor.findMatchHighlightBackground":"#22FF55",
       "editorError.foreground":"#FF0022"
     },
     "explorer.compactFolders":true,
     "git.enabled":true,
     "git.mergeEditor":true,
     "terminal.integrated.shellIntegration.enabled":true,
     "terminal.integrated.shellIntegration.decorationsEnabled":"both",
     "terminal.integrated.suggest.enabled":true,
     "terminal.integrated.suggest.inlineSuggestion":"alwaysOnTop",
    });
    fs::write(root.join("settings.json"), settings.to_string()).unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![ws],
        Platform::MacOs,
        Some(root.join("settings.json")),
        Some(root.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(root.join("History"));
    app.set_extensions_dir(root.join("extensions"));
    app.set_extensions_transport(Arc::new(Offline));
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    h.frame();
    h.settle();
    h
}
fn files(root: &Path, paths: &[&str]) -> Desktop {
    for file in paths {
        let f = root.join("repo").join(file);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, "text\n").unwrap();
    }
    window(root)
}
fn sidebar(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}
fn settle(h: &mut Desktop) {
    h.leave();
    h.frame();
    h.settle();
}
fn click(h: &mut Desktop, r: Rect) {
    h.click_at(center(r));
    settle(h);
}
fn tree(h: &Desktop, n: &str) -> Rect {
    label(h, sidebar(h), n)
}
fn select(h: &mut Desktop, n: &str) {
    let r = tree(h, n);
    h.secondary_click_at(center(r));
    h.settle();
    h.key(Key::Escape);
    settle(h);
}
fn labels(h: &Desktop, area: Rect) -> Vec<(String, Rect)> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| Some((e.name()?.to_owned(), e.rect())))
        .collect()
}
fn band(h: &Desktop, r: Rect) -> Rect {
    let side = sidebar(h);
    Rect::new(side.x, r.y, side.w, r.h)
}
fn pixels(h: &Desktop, r: Rect) -> Vec<u32> {
    let frame = h.snapshot();
    (r.y.ceil() as usize..r.bottom() as usize)
        .flat_map(|y| {
            let j = y * frame.width as usize;
            frame.pixels[j + r.x.ceil() as usize..j + r.right() as usize]
                .iter()
                .map(|p| p & 0xffffff)
        })
        .collect()
}
fn publish(h: &mut Desktop, root: &Path, items: &[Severity]) {
    let dir = root.join("repo");
    let diagnostics = items
        .iter()
        .map(|s| Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 1)),
            message: "m".into(),
            severity: Some(*s),
            ..Default::default()
        })
        .collect();
    h.app
        .diagnostics_mut_for_test()
        .set_diagnostics(dir.join("src/a.ts"), Some(&dir), diagnostics);
    settle(h);
}

fn highlight(h: &Desktop, r: Rect, file: &str) -> Vec<(usize, usize)> {
    let mut parts = labels(h, band(h, r));
    parts.retain(|(_, p)| p.x >= r.x - 1. && p.x < r.right() + 2.);
    parts.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
    let mut joined = String::new();
    let mut offsets = vec![];
    for (s, rect) in parts {
        let start = joined.len();
        joined.push_str(&s);
        if pixels(h, rect).contains(&0x22ff55) {
            offsets.push((start, joined.len()));
        }
    }
    assert_eq!(joined, file);
    offsets
}
fn find(root: &Path) -> Desktop {
    let mut h = files(root, &["a.txt", "main.ts", "notes.txt"]);
    select(&mut h, "a.txt");
    shortcut(&mut h, "cmd-alt-f");
    h
}
fn fuzzy(h: &mut Desktop) {
    let r = tree(h, &icon("search-fuzzy"));
    click(h, r);
}
#[test]
fn explorer_find_paints_substring_and_disjoint_matches() {
    isolated(|root| {
        let mut h = find(root);
        let main = tree(&h, "main.ts");
        let notes = tree(&h, "notes.txt");
        fuzzy(&mut h);
        h.type_text("ts");
        settle(&mut h);
        assert_eq!(highlight(&h, main, "main.ts"), [(5, 7)]);
        assert!(highlight(&h, notes, "notes.txt").is_empty());
        fuzzy(&mut h);
        assert!(!highlight(&h, notes, "notes.txt").is_empty());
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_fuzzy_find_prefers_the_extension_boundary() {
    isolated(|root| {
        let mut h = find(root);
        let notes = tree(&h, "notes.txt");
        h.type_text("t");
        settle(&mut h);
        let spans = highlight(&h, notes, "notes.txt");
        assert!(!spans.is_empty());
        assert!(
            spans == [(6, 7)],
            "[RK-10200] Fuzzy Explorer Find should highlight t after the dot in notes.txt"
        );
    });
}

#[test]
fn explorer_typing_selects_nested_compact_segments() {
    isolated(|root| {
        let mut h = files(root, &["a/b/c/main.ts", "z.txt"]);
        select(&mut h, "z.txt");
        let bg = |h: &Desktop, n: &str| {
            pixels(
                h,
                Rect::new(
                    sidebar(h).right() - 48.,
                    center(tree(h, n)).1.floor(),
                    2.,
                    2.,
                ),
            )[0]
        };
        assert_eq!(tree(&h, "a").y, tree(&h, "b").y);
        assert_eq!(tree(&h, "a").y, tree(&h, "c").y);
        let before = bg(&h, "a");
        let selected = bg(&h, "z.txt");
        assert_ne!(before, selected);
        h.type_text("a/b");
        settle(&mut h);
        assert_eq!(bg(&h, "c"), selected);
        assert_eq!(bg(&h, "z.txt"), before);
    });
}

fn changed(root: &Path) -> Desktop {
    let dir = root.join("repo");
    repo(&dir, &["src/a.ts"]);
    fs::write(dir.join("src/a.ts"), "modified").unwrap();
    let mut h = window(root);
    wait_for(&mut h, |a| {
        a.scm_view()
            .snapshot()
            .is_some_and(|s| !s.working_tree.is_empty())
    });
    settle(&mut h);
    let r = tree(&h, "src");
    click(&mut h, r);
    assert_eq!(badge(&h), "M");
    h
}
fn badge(h: &Desktop) -> String {
    let r = tree(h, "a.ts");
    labels(h, band(h, r))
        .into_iter()
        .filter(|(_, rect)| rect.x > r.right())
        .map(|(s, _)| s)
        .collect()
}
fn red(h: &Desktop, name: &str) -> bool {
    pixels(h, tree(h, name))
        .iter()
        .any(|p| p >> 16 > 170 && (p >> 8) & 255 < 50 && p & 255 < 80)
}
#[test]
fn explorer_errors_override_git_color_and_bubble_to_parent() {
    isolated(|root| {
        let mut h = changed(root);
        assert!(!red(&h, "a.ts") && !red(&h, "src"));
        publish(&mut h, root, &[Severity::WARNING, Severity::ERROR]);
        assert!(red(&h, "a.ts") && red(&h, "src"));
        publish(&mut h, root, &[Severity::HINT]);
        assert!(!red(&h, "a.ts") && !red(&h, "src"));
        assert_eq!(badge(&h), "M");
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_shows_problem_count_before_git_modified_badge() {
    isolated(|root| {
        let mut h = changed(root);
        publish(&mut h, root, &[Severity::WARNING, Severity::ERROR]);
        assert!(red(&h, "a.ts"));
        assert!(
            badge(&h) == "2, M",
            "[RK-10201] Explorer should show 2, M for a modified file with two problems"
        );
    });
}

#[test]
fn open_editors_counts_shared_dirty_file_once_after_split() {
    isolated(|root| {
        let mut h = files(root, &["a.txt"]);
        let s = sidebar(&h);
        h.click_at((s.right() - 22., s.y + 17.));
        h.settle();
        h.click(Role::Label, "Open Editors");
        settle(&mut h);
        assert!(h.app.open_file(Path::new("a.txt"), false));
        settle(&mut h);
        let count = |h: &Desktop| {
            labels(h, h.app.explorer_panes.stack.header_rects[0])
                .into_iter()
                .filter(|(s, _)| s.ends_with(" unsaved"))
                .map(|p| p.0)
                .collect::<Vec<_>>()
        };
        assert!(count(&h).is_empty());
        h.type_text("x");
        settle(&mut h);
        assert!(h.app.active_buffer_entry().unwrap().buffer.is_dirty());
        let edited = count(&h);
        h.app.execute_command(CommandId::SPLIT_EDITOR);
        settle(&mut h);
        assert_eq!(
            labels(&h, h.app.explorer_panes.stack.body_rects[0])
                .iter()
                .filter(|(s, _)| s == "a.txt")
                .count(),
            2
        );
        let split = count(&h);
        assert!(
            edited == ["1 unsaved"] && split == edited,
            "[RK-10202] Open Editors should show 1 unsaved both before and after splitting the same dirty file"
        );
        h.app.execute_command(CommandId::SAVE);
        settle(&mut h);
        assert!(!h.app.active_buffer_entry().unwrap().buffer.is_dirty());
        assert!(count(&h).is_empty());
        h.app.apply_settings_jsonc(
            Some(r#"{"files.autoSave":"afterDelay","files.autoSaveDelay":1000}"#), None,
        ).unwrap();
        h.type_text("y");
        settle(&mut h);
        assert!(h.app.active_buffer_entry().unwrap().buffer.is_dirty());
        assert!(count(&h).is_empty());
    });
}

fn terminal(root: &Path) -> Desktop {
    let mut h = files(root, &["a.txt"]);
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    settle(&mut h);
    assert!(h.app.terminal_focused);
    let s = h.app.active_terminal_mut().unwrap();
    assert!(s.child_pid().is_none());
    s.clear();
    h
}
fn feed(h: &mut Desktop, data: &str) {
    let s = h.app.active_terminal_mut().unwrap();
    assert!(s.child_pid().is_none());
    s.feed_output(data.as_bytes());
    settle(h);
}
fn line(h: &Desktop, row: i32) -> String {
    let t = h.app.active_terminal().unwrap();
    t.selection_text((row, 0), (row, t.cols - 1))
        .trim_end()
        .to_owned()
}
fn palette(h: &mut Desktop, title: &str) -> Vec<(String, Rect)> {
    shortcut(h, "cmd-shift-p");
    assert!(h.app.quick_input_open);
    h.type_text(title);
    h.frame();
    h.settle();
    labels(h, h.app.quick_input_rect().expect("command palette"))
}

// Supply the same bytes a shell sends, with no child process or user history.
// OSC 633 E uses the escaped form for newlines in the exact command.
fn prompt(h: &mut Desktop, cwd: &str, command: &str) {
    let shown = command.replace('\n', "\r\n");
    let escaped = command.replace('\n', "\\x0a");
    feed(
        h,
        &format!(
            "\x1b]633;A\x07$ \x1b]633;P;Cwd={cwd}\x07\x1b]633;B\x07{shown}\r\n\x1b]633;E;{escaped}\x07\x1b]633;C\x07ok\r\n\x1b]633;D;0\x07"
        ),
    );
}
fn recent(h: &mut Desktop) -> Vec<(String, Rect)> {
    feed(h, "\x1b]633;A\x07$ \x1b]633;B\x07");
    let row = palette(h, "Run Recent Command")
        .into_iter()
        .find(|(s, _)| s == "Run Recent Command")
        .expect("Run Recent Command in palette")
        .1;
    click(h, row);
    h.advance(Duration::from_millis(500));
    h.frame();
    h.settle();
    h.app
        .quick_input_rect()
        .map(|r| labels(h, r))
        .unwrap_or_default()
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_history_renders_multiline_command_in_one_row() {
    isolated(|root| {
        let mut h = terminal(root);
        let home = env::var("HOME").unwrap();
        prompt(&mut h, &home, "echo a\nb   c");
        assert_eq!(line(&h, 0), "$ echo a");
        assert_eq!(line(&h, 1), "b   c");
        let rows = recent(&mut h);
        assert!(
            rows.iter().any(|(s, _)| s == "echo a⏎b⋯c"),
            "[RK-10203] Run Recent Command should show echo a⏎b⋯c for the completed multiline command"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_history_abbreviates_only_complete_home_components() {
    isolated(|root| {
        let mut h = terminal(root);
        let home = env::var("HOME").unwrap();
        let sibling = format!("{home}b");
        assert!(Path::new(&home).join("src").is_dir() && Path::new(&sibling).is_dir());
        prompt(&mut h, &format!("{home}/src"), "echo one");
        prompt(&mut h, &sibling, "echo two");
        assert_eq!(line(&h, 0), "$ echo one");
        assert_eq!(line(&h, 2), "$ echo two");
        let rows = recent(&mut h);
        let paired = |command: &str, cwd: &str| {
            rows.iter().any(|(s, r)| {
                s == command
                    && rows
                        .iter()
                        .any(|(label, d)| label == cwd && (center(*r).1 - center(*d).1).abs() < 5.)
            })
        };
        assert!(
            paired("echo one", "~/src") && paired("echo two", &sibling),
            "[RK-10204] Recent command descriptions should abbreviate HOME/src as ~/src and keep a sibling with the same prefix absolute"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_failed_command_hover_shows_action_and_exit_code() {
    isolated(|root| {
        use rscode_workbench::terminal_panel::{TERMINAL_PAD_X, TERMINAL_PAD_Y};
        let mut h = terminal(root);
        feed(&mut h, "\x1b]633;A\x07$ \x1b]633;B\x07exit 2");
        assert_eq!(line(&h, 0), "$ exit 2");
        let snap = h.app.terminal_pane_snapshot(0).unwrap();
        // Locate the rendered pending marker at the first prompt, before the command finishes.
        let marker = Rect::new(
            snap.last_rect.x + TERMINAL_PAD_X - 17.,
            snap.last_rect.y + TERMINAL_PAD_Y,
            16.,
            snap.line_height,
        );
        let before = pixels(&h, marker);
        assert!(before.iter().any(|p| *p != before[0]));
        feed(&mut h, "\r\n\x1b]633;E;exit 2\x07\x1b]633;C\x07");
        h.advance(Duration::from_millis(1234));
        feed(&mut h, "\x1b]633;D;2\x07\x1b]633;A\x07$ \x1b]633;B\x07");
        assert_eq!(line(&h, 1), "$");
        h.move_to(center(marker));
        h.advance(Duration::from_secs(2));
        h.frame();
        h.settle();
        let text = h
            .all(Role::Label)
            .into_iter()
            .filter_map(|e| e.name().map(str::to_owned))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("Show Command Actions") && text.contains("failed (Exit Code 2)"),
            "[RK-10205] Hovering the finished terminal command marker should offer Show Command Actions and report failed (Exit Code 2)"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn terminal_ctrl_space_requests_suggestions_for_a_live_prompt() {
    isolated(|root| {
        let mut h = terminal(root);
        let home = env::var("HOME").unwrap();
        prompt(&mut h, &home, "git checkout");
        feed(
            &mut h,
            "\x1b]633;A\x07$ \x1b]633;B\x07git ch\x1b[2meckout\x1b[0m\x1b[6D",
        );
        assert_eq!(line(&h, 2), "$ git checkout");
        assert_eq!(h.app.active_terminal().unwrap().cursor_state().col, 8);
        assert!(h.app.terminal_focused);
        assert!(h.find(Role::Label, "checkout").is_none());
        shortcut(&mut h, "ctrl-space");
        h.advance(Duration::from_millis(900));
        h.frame();
        h.settle();
        // The grid paints cells directly. A label here must come from the suggestion list.
        let panel = h.app.last_layout.panel_rect.unwrap();
        assert!(
            labels(&h, panel).iter().any(|(s, _)| s == "checkout"),
            "[RK-10206] Ctrl+Space at git ch with shell ghost text should open terminal suggestions containing checkout"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn timeline_first_action_is_pin_current_timeline() {
    isolated(|root| {
        // The first action's identity is an independent assertion in the Tab-order case.
        use rscode_workbench::ExplorerPaneId;
        let dir = root.join("repo");
        repo(&dir, &["a.txt"]);
        git(&dir, &["commit", "--amend", "-m", "alpha"]);
        let mut h = window(root);
        let target = tree(&h, "a.txt");
        click(&mut h, target);
        let i = h
            .app
            .explorer_panes
            .visible_ordinal(ExplorerPaneId::Timeline, true, true)
            .unwrap();
        let title = h.app.explorer_panes.stack.header_rects[i];
        if !h.app.explorer_panes.is_expanded(ExplorerPaneId::Timeline) {
            click(&mut h, title);
        }
        wait_for(&mut h, |a| {
            !a.timeline_state.is_loading() && a.timeline_state.commits().len() == 1
        });
        settle(&mut h);
        let header = h.app.explorer_panes.stack.header_rects[i];
        label(&h, h.app.explorer_panes.stack.body_rects[i], "alpha");
        h.move_to(center(header));
        h.settle();
        let (glyph, item) = labels(&h, header)
            .into_iter()
            .filter(|(s, r)| s.chars().count() == 1 && r.x > center(header).0)
            .min_by(|a, b| a.1.x.total_cmp(&b.1.x))
            .expect("Timeline header action");
        h.move_to(center(item));
        h.advance(Duration::from_secs(2));
        h.frame();
        h.settle();
        let title = h.find(Role::Label, "Pin Current Timeline");
        assert!(
            glyph == icon("pin") && title.is_some(),
            "[RK-10207] The first visible Timeline toolbar action should be Pin Current Timeline"
        );
    });
}

#[test]
fn explorer_hover_combines_git_and_diagnostic_details() {
    isolated(|root| {
        let mut h = changed(root);
        publish(&mut h, root, &[Severity::WARNING, Severity::ERROR]);
        assert!(red(&h, "a.ts"));
        let r = tree(&h, "a.ts");
        h.move_to(center(r));
        h.advance(Duration::from_secs(2));
        h.frame();
        h.settle();
        let text = h
            .all(Role::Label)
            .into_iter()
            .filter_map(|e| e.name().map(str::to_owned))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("2 problems in this file • Modified"),
            "[RK-10208] Explorer file hover should combine 2 problems in this file and Modified in that order"
        );
    });
}
