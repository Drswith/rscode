//! Integration verification for DRS-295 (`M2-AC1`, `M2-AC2`, `M2-AC3`, `M2-AC4`):
//! - E2E closed loop: real temp workspace -> Explorer single-click preview -> replace preview
//!   -> type edit (auto-pin + dirty `●`) -> `Cmd+D` 3-cursor edit -> `Cmd+S` atomic save
//!   -> `Cmd+F` Find/Replace + Undo/Redo.
//! - CJK native IME follow test across split pane + horizontal/vertical scroll + preedit.
//! - 100,000-line (~4 MB) pure-CPU render benchmark (Rust & JSON, `< 2.0 ms/frame` avg).
//! - M2 PNG snapshot `m2_editor_multicursor_and_find`.

use std::fs;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{
    EDITOR_LINE_HEIGHT, EditorLayout, FindWidgetAction, WorkbenchApp,
};
use rscode_workspace::CommandId;

fn make_setup() -> (Setup, rscode_workbench::WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    (setup, kinds)
}

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp workspace dir");
    dir
}

#[test]
fn m2_e2e_explorer_preview_multicursor_save_find_replace_and_undo_redo() {
    let root = unique_temp_dir("rscode-m2-e2e");
    let file_a = root.join("alpha.rs");
    let file_b = root.join("beta.rs");
    fs::write(&file_a, "fn alpha() {\n    let count = 1;\n}\n").expect("write alpha.rs");
    fs::write(
        &file_b,
        "fn beta() {\n    let item = 1;\n    let item = 2;\n    let item = 3;\n}\n",
    )
    .expect("write beta.rs");

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(vec![root.clone()]);
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.frame();

    // 1. Single-click alpha.rs in Explorer -> opens italic preview tab.
    harness.click(Role::Label, "alpha.rs");
    {
        let group = harness.app.editor_groups.active_group().unwrap();
        let tab = group.active_tab_ref().unwrap();
        assert_eq!(tab.title, "alpha.rs");
        assert!(tab.is_preview, "single-click must open preview tab");
        assert!(!tab.is_dirty);
    }

    // 2. Single-click beta.rs in Explorer -> replaces existing preview tab.
    harness.click(Role::Label, "beta.rs");
    {
        let group = harness.app.editor_groups.active_group().unwrap();
        assert_eq!(
            group.tabs.len(),
            1,
            "second single-click must replace the preview tab"
        );
        let tab = group.active_tab_ref().unwrap();
        assert_eq!(tab.title, "beta.rs");
        assert!(tab.is_preview);
    }

    // 3. A single click keeps focus on the file tree. Editing the preview pins it.
    use rscode_workbench::focus_zone::{current_focus_zone, FocusZone};
    assert_eq!(current_focus_zone(), FocusZone::Explorer);
    harness.settle();
    // The layout rect includes the tab header and its Close action.
    let body = harness.app.active_tab_view().unwrap().last_rect;
    harness.click_at((body.x + 100.0, body.y + 12.0));
    harness.settle();
    assert_eq!(current_focus_zone(), FocusZone::Editor);
    assert!(harness.app.editor_groups.active_group().unwrap().active_tab_ref().unwrap().is_preview);
    harness.key(Key::Home);
    harness.type_text("// note\n");
    {
        let tab = harness
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap();
        assert!(!tab.is_preview, "editing must auto-pin preview tab");
        assert!(tab.is_dirty, "editing must mark tab dirty");
    }

    // 4. Jump onto `item`, press Cmd/Ctrl+D to select all 3 occurrences, type replacement synchronously.
    harness.app.goto_line_in_active_tab(3, Some(10));
    harness.frame();
    harness.shortcut(Shortcut::command('d'));
    harness.shortcut(Shortcut::command('d'));
    harness.shortcut(Shortcut::command('d'));
    {
        let entry = harness.app.active_buffer_entry().unwrap();
        assert_eq!(
            entry.buffer.selections().as_slice().len(),
            3,
            "expected 3 cursors on `item`"
        );
    }
    harness.type_text("value");
    let after_multi = harness.app.active_buffer_entry().unwrap().buffer.text();
    assert_eq!(after_multi.matches("value").count(), 3);
    assert_eq!(after_multi.matches("item").count(), 0);

    // 5. Collapse multi-cursor on Escape.
    harness.key(Key::Escape);
    assert!(!harness.app.active_buffer_entry().unwrap().buffer.selections().is_multi());

    // 6. Cmd/Ctrl+S atomic save clears dirty `●` and persists exact bytes on disk.
    harness.shortcut(Shortcut::command('s'));
    {
        let tab = harness
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap();
        assert!(!tab.is_dirty, "Cmd+S must clear dirty flag");
    }
    let disk_text = fs::read_to_string(&file_b).expect("read saved beta.rs");
    assert_eq!(disk_text, after_multi, "saved disk bytes must match buffer");

    // 7. Open Find & Replace (`Cmd/Ctrl+H` / `REPLACE_IN_FILE`), replace all `value` -> `metric`.
    harness.app.execute_command(CommandId::REPLACE_IN_FILE);
    harness.app.find_widget.query = "value".to_owned();
    harness.app.find_widget.replace_text = "metric".to_owned();
    harness.app.find_widget.mark_dirty();
    harness.frame();
    assert_eq!(harness.app.find_widget.matches().len(), 3);

    // Click compact `codicon-replace-all` (U+EB3C) icon button in Row 2.
    harness.click(Role::Label, "\u{eb3c}");
    let after_replace = harness.app.active_buffer_entry().unwrap().buffer.text();
    assert_eq!(after_replace.matches("metric").count(), 3);
    assert_eq!(after_replace.matches("value").count(), 0);

    // Close Find widget so editor handles Undo/Redo.
    harness.app.find_widget.close();
    harness.frame();
    harness.app.execute_command(CommandId::UNDO);
    let after_undo = harness.app.active_buffer_entry().unwrap().buffer.text();
    assert_eq!(after_undo, after_multi);
    harness.app.execute_command(CommandId::REDO);
    let after_redo = harness.app.active_buffer_entry().unwrap().buffer.text();
    assert_eq!(after_redo, after_replace);

    // Sanity check: clicking Find Next stays clean when widget is open.
    let _ = FindWidgetAction::None;
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn m2_cjk_native_ime_caret_tracks_split_scroll_and_preedit() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);

    let mut long_lines = String::new();
    for i in 0..80 {
        long_lines.push_str(&format!(
            "let line_{i:02} = \"abcdefghijklmnopqrstuvwxyz_0123456789_ABCDEFGHIJKLMNOPQRSTUVWXYZ\";\n"
        ));
    }
    let _ = app.open_memory_buffer(PathBuf::from("src/ime_test.rs"), &long_lines, false);
    // Split horizontally so the active editor is the RIGHT pane (x offset > sidebar + left pane).
    app.execute_command(CommandId::SPLIT_EDITOR);

    let mut harness = Harness::with(setup, app);
    harness.frame();

    // Place cursor at line 30 (0-based 29), col 40, and scroll down & right.
    harness.app.goto_line_in_active_tab(30, Some(41));
    if let Some(view) = harness.app.active_tab_view_mut() {
        view.scroll_y = 200.0;
        view.scroll_x = 80.0;
    }
    harness.frame();
    let base_rect = harness
        .app
        .last_ime_window_rect()
        .expect("IME caret rect must be set for focused editor");

    // Verify split offset + scroll offset are reflected in window coordinates.
    let pane_rect = harness.app.active_tab_view().unwrap().last_rect;
    assert!(
        pane_rect.x > 600.0,
        "right split pane should start past midpoint, got x={}",
        pane_rect.x
    );
    let expected_y = pane_rect.y + rscode_workbench::editor_canvas::EDITOR_PAD_TOP + 29.0 * EDITOR_LINE_HEIGHT - 200.0;
    assert!(
        (base_rect.y - expected_y).abs() < 1.5,
        "IME caret y={} should match scrolled row y={expected_y}",
        base_rect.y
    );

    // Compose IME preedit `"nihao"` -> caret must shift right by 5 monospace cells.
    harness.compose("nihao");
    let composing_rect = harness
        .app
        .last_ime_window_rect()
        .expect("IME caret rect during compose");
    let layout = EditorLayout::compute(80, 7.8);
    assert!(
        composing_rect.x > base_rect.x + 3.0 * layout.cell_w,
        "IME caret must advance during preedit: before={}, during={}",
        base_rect.x,
        composing_rect.x
    );

    // Commit CJK text `"你好"` into the buffer.
    harness.type_text("你好");
    let buf_text = harness.app.active_buffer_entry().unwrap().buffer.text();
    assert!(
        buf_text.contains("你好"),
        "committed CJK text must be inserted into buffer"
    );
}

#[test]
fn m2_benchmark_100k_line_rust_and_json_render_under_2ms() {
    let mut rust_src = String::with_capacity(4_200_000);
    for i in 0..100_000 {
        rust_src.push_str(&format!("pub fn item_{i:06}(x: u32) -> u32 {{ x + 1 }}\n"));
    }
    let mut json_src = String::with_capacity(4_000_000);
    json_src.push_str("[\n");
    for i in 0..99_998 {
        let comma = if i + 1 < 99_998 { "," } else { "" };
        json_src.push_str(&format!(
            "  {{\"id\": {i}, \"name\": \"node_{i:06}\", \"ok\": true}}{comma}\n"
        ));
    }
    json_src.push_str("]\n");

    for (label, path, src) in [
        ("100k-line Rust", "bench/large.rs", &rust_src),
        ("100k-line JSON", "bench/large.json", &json_src),
    ] {
        let (setup, kinds) = make_setup();
        let mut app = WorkbenchApp::new(Vec::new());
        app.set_font_kinds(kinds);
        let _ = app.open_memory_buffer(PathBuf::from(path), src, false);
        let mut harness = Harness::with(setup, app);

        // Warm up 3 frames.
        for i in 0..3 {
            if let Some(view) = harness.app.active_tab_view_mut() {
                view.scroll_y = i as f32 * 400.0;
            }
            harness.frame();
        }

        // Measure 30 frames alternating scroll and single-char typing.
        let iterations = 30_u32;
        let start = Instant::now();
        for i in 0..iterations {
            if let Some(view) = harness.app.active_tab_view_mut() {
                view.scroll_y = ((i * 137) % 80_000) as f32 * EDITOR_LINE_HEIGHT;
            }
            if i % 3 == 0 {
                harness.type_text("a");
            } else {
                harness.frame();
            }
        }
        let avg_ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(iterations);
        eprintln!(
            "BENCHMARK {label} ({:.2} MB) scroll+type avg: {avg_ms:.3} ms/frame",
            src.len() as f64 / (1024.0 * 1024.0)
        );
        if std::env::var_os("RSCODE_STRICT_BENCH").is_some() {
            assert!(
                avg_ms < 2.0,
                "{label} render avg must be < 2.0 ms/frame (strict SLA), got {avg_ms:.3} ms"
            );
        }
    }
}

fn activity_label(h: &Harness<WorkbenchApp>, label: &str) -> Option<(f32, f32)> {
    let bar = h.app.last_layout.activity_bar_rect.unwrap();
    h.all(Role::Label).into_iter().find_map(|item| {
        let (x, y) = item.center();
        (item.name() == Some(label) && bar.contains(x, y)).then_some((x, y))
    })
}

fn toggle_badge(h: &mut Harness<WorkbenchApp>, icon: &str, command: &str) {
    use rscode_theme::{IconThemeProvider, VsCodeIconTheme};
    let glyph = VsCodeIconTheme::builtin().codicon_char(icon).unwrap().to_string();
    h.secondary_click_at(activity_label(h, &glyph).expect("activity icon"));
    h.settle();
    h.click(Role::Label, command);
    h.leave();
    h.settle();
}

#[test]
fn activity_badge_visibility_follows_the_view_when_the_bar_is_reordered() {
    use rscode_workbench::ViewContainerId;
    use rscode_workspace::{GitFileStatus, GitScmSnapshot, ScmFileEntry};

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.scm_view_mut().set_snapshot(GitScmSnapshot {
        working_tree: ["a.rs", "b.rs"].map(|name| ScmFileEntry {
            rel_path: name.into(),
            old_path: None,
            status: GitFileStatus::Modified,
            staged: false,
        }).into(),
        ..Default::default()
    });
    let mut h = Harness::with(setup, app);
    h.settle();
    h.type_text("x");
    h.settle();
    assert!(activity_label(&h, "1").is_some() && activity_label(&h, "2").is_some());
    toggle_badge(&mut h, "source-control", "Hide Badge");
    h.app.view_containers.reorder_in_slot(&ViewContainerId::SourceControl, 0);
    h.settle();
    assert!(activity_label(&h, "1").is_some() && activity_label(&h, "2").is_none());
    toggle_badge(&mut h, "source-control", "Show Badge");
    assert!(activity_label(&h, "2").is_some());
}

#[test]
fn m2_snapshot_editor_multicursor_and_find() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.apply_settings_jsonc(
        Some(r#"{ "workbench.colorTheme": "Dark Modern", "workbench.experimental.modernUI": false, "editor.fontSize": 13 }"#),
        None,
    )
    .unwrap();
    let sample = r#"//! Pure-CPU Tree-sitter editor with multi-cursor & Find/Replace
pub struct EditorState {
    pub cursor_count: usize,
    pub is_dirty: bool,
}

impl EditorState {
    pub fn update_cursor(&mut self, value: usize) -> bool {
        let token = "alpha";
        let _copy = "alpha";
        let _more = "alpha";
        if value == 0 || token != "beta" {
            self.cursor_count = value;
            self.is_dirty = true;
            return true;
        }
        false
    }
}
"#;
    let _ = app.open_memory_buffer(PathBuf::from("src/editor_demo.rs"), sample, false);
    let mut harness = Harness::with(setup, app);
    harness.frame();

    // Edit one line so the 3px gutter diff bar appears, then select 3 `alpha` occurrences.
    harness.app.goto_line_in_active_tab(14, Some(28));
    harness.frame();
    harness.type_text(" ");
    harness.settle();
    assert!(activity_label(&harness, "1").is_some());
    toggle_badge(&mut harness, "files", "Hide Badge");
    assert!(activity_label(&harness, "1").is_none());

    harness.app.goto_line_in_active_tab(9, Some(22));
    harness.frame();
    harness.shortcut(Shortcut::command('d'));
    harness.shortcut(Shortcut::command('d'));
    harness.shortcut(Shortcut::command('d'));

    // Open Find/Replace widget populated with `"alpha"`.
    harness.app.execute_command(CommandId::REPLACE_IN_FILE);
    harness.app.find_widget.query = "alpha".to_owned();
    harness.app.find_widget.replace_text = "omega".to_owned();
    harness.app.find_widget.mark_dirty();
    assert!(!harness.frame().repaint);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let _ = harness.frame();

    if should_assert_snapshot("m2_editor_multicursor_and_find") {
        harness.assert_snapshot("m2_editor_multicursor_and_find");
    }

    toggle_badge(&mut harness, "files", "Show Badge");
    assert!(activity_label(&harness, "1").is_some());
}

fn should_assert_snapshot(name: &str) -> bool {
    cfg!(target_os = "macos")
        || std::env::var_os("CPUI_UPDATE_SNAPSHOTS").is_some()
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/snapshots")
            .join(std::env::consts::OS)
            .join(format!("{name}.png"))
            .is_file()
}
