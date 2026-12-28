//! DRS-314 (`M11 [V2.2]`): 1:1 `Tier A` behavioral tests for dynamic `ResolvedSettings`
//! hot-rewiring across editor, soft word wrap, Diff, cursor blink, auto-save, save transforms,
//! background index/search filters, terminal, explorer, problems, and off-thread settings reload.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cpui_test::{Harness, Setup};
use rscode_core::{BufferId, EditCommand, Selection, SelectionSet, TextBuffer};
use rscode_syntax::LanguageId;
use rscode_terminal::TermCursorShape;
use rscode_workbench::editor_canvas::{
    EditorLayout, WordWrapMode, buffer_pos_to_visual_row, compute_wrap_segments_into,
    hit_test_editor_point_with_options, move_cursor_visual_vertical, total_visual_rows_for_buffer,
    visual_row_to_buffer_pos,
};
use rscode_workbench::{
    AutoSaveMode, CursorStyleMode, EolMode, LineNumbersMode, RenderWhitespaceMode, WorkbenchApp,
    apply_save_transforms,
};
use rscode_workspace::{ProjectSearchQuery, WorkspaceIndex};

struct TempWorkspace {
    root: PathBuf,
}

impl TempWorkspace {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "rscode-m11-hot-{tag}-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn write(&self, rel: &str, contents: &str) -> PathBuf {
        let path = self.root.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, contents).unwrap();
        path
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn font_size_line_height_and_language_overrides_hot_rewire() {
    let mut app = WorkbenchApp::new(Vec::new());
    // Default editor font size follows platform default (`12px` macOS / `14px` Win-Linux).
    let expected_fs = rscode_workbench::PLATFORM_DEFAULT_MONO_FONT_SIZE;
    assert_eq!(app.editor_settings_for_lang(LanguageId::Rust).render.font_size, expected_fs);
    assert_eq!(
        app.editor_settings_for_lang(LanguageId::Rust).render.line_height,
        rscode_workbench::resolve_line_height(expected_fs, 0.0)
    );
    let rev0 = app.settings_revision();

    let user_jsonc = r#"{
        "editor.fontSize": 16,
        "editor.lineHeight": 26,
        "editor.tabSize": 4,
        "editor.insertSpaces": true,
        "editor.lineNumbers": "relative",
        "editor.renderWhitespace": "trailing",
        "editor.cursorStyle": "block",
        "editor.rulers": [80, 120],
        "editor.fontLigatures": false,
        "[rust]": {
            "editor.tabSize": 2,
            "editor.insertSpaces": true
        },
        "[python]": {
            "editor.tabSize": 4,
            "editor.insertSpaces": false
        }
    }"#;
    app.apply_settings_jsonc(Some(user_jsonc), None).unwrap();
    assert!(app.settings_revision() > rev0);

    let rs = app.editor_settings_for_lang(LanguageId::Rust);
    assert_eq!(rs.render.font_size, 16.0);
    assert_eq!(rs.render.line_height, 26.0);
    assert_eq!(rs.render.tab_width, 2);
    assert!(rs.insert_spaces);
    assert_eq!(rs.render.line_numbers, LineNumbersMode::Relative);
    assert_eq!(rs.render.render_whitespace, RenderWhitespaceMode::Trailing);
    assert_eq!(rs.render.cursor_style, CursorStyleMode::Block);
    assert_eq!(rs.render.rulers, vec![80, 120]);
    assert!(!rs.render.font_ligatures);

    let py = app.editor_settings_for_lang(LanguageId::Python);
    assert_eq!(py.render.font_size, 16.0);
    assert_eq!(py.render.tab_width, 4);
    assert!(!py.insert_spaces);

    // Font size change invalidates frame pixels cleanly in headless rendering.
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    app.set_font_kinds(kinds);
    let _ = app.open_memory_buffer(
        PathBuf::from("src/demo.rs"),
        "fn main() { println!(\"hello settings\"); }\n",
        false,
    );
    let setup = Setup::new().size(960.0, 600.0).fonts(fonts);
    let mut harness = Harness::with(setup, app);
    harness.frame();
    let big_pixels = harness.snapshot().pixels.clone();

    harness
        .app
        .apply_settings_jsonc(Some(r#"{ "editor.fontSize": 22 }"#), None)
        .unwrap();
    harness.frame();
    let bigger_pixels = harness.snapshot().pixels.clone();
    assert_ne!(big_pixels, bigger_pixels, "changing editor.fontSize must re-render editor grid");
}

#[test]
fn soft_word_wrap_bidirectional_mapping_hit_test_and_vertical_motion() {
    let text = "alpha beta gamma delta epsilon zeta eta theta iota\nshort\n";
    let mut buf = TextBuffer::from_str(BufferId(1), text);

    let mut segs = Vec::new();
    let line0 = buf.line_cow_without_newline(0);
    compute_wrap_segments_into(line0.as_ref(), 20, 4, &mut segs);
    assert!(segs.len() >= 3, "expected >=3 wrapped segments for 50-char line at col 20, got {segs:?}");
    // Verify segments partition line 0 cleanly without gaps or overlaps.
    assert_eq!(segs.first().unwrap().byte_start, 0);
    assert_eq!(segs.last().unwrap().byte_end, line0.len());
    for pair in segs.windows(2) {
        assert_eq!(pair[0].byte_end, pair[1].byte_start);
        assert_eq!(pair[0].char_end, pair[1].char_start);
    }

    // Total visual rows = wrapped segs for line 0 + 1 for "short" + 1 for trailing empty line.
    let total_vis = total_visual_rows_for_buffer(&buf, &[], 20, 4);
    assert_eq!(total_vis, segs.len() as u32 + 2);

    // Round-trip physical -> visual -> physical for every char offset on line 0.
    for off in 0..line0.chars().count() {
        let (vrow, vcol) = buffer_pos_to_visual_row(&buf, &[], 0, off, 20, 4);
        let (back_line, back_char) = visual_row_to_buffer_pos(&buf, &[], vrow, vcol, 20, 4);
        assert_eq!(back_line, 0);
        assert_eq!(back_char, off, "round-trip mismatch at char offset {off}");
    }

    // Hit-test clicking on wrapped visual row 1 lands inside segment 1 of line 0.
    let layout = EditorLayout::compute_with_metrics(3, 8.0, 20.0, LineNumbersMode::On);
    let click_x = layout.code_origin_x + 2.0 * 8.0;
    let click_y = layout.pad_top + 1.0 * layout.line_h + 5.0;
    let hit = hit_test_editor_point_with_options(
        &buf,
        &layout,
        &[],
        &[],
        0.0,
        0.0,
        click_x,
        click_y,
        4,
        Some(20),
    );
    match hit {
        rscode_workbench::EditorHitTarget::Text { char_idx } => {
            assert!(
                char_idx >= segs[1].char_start && char_idx < segs[1].char_end,
                "expected hit {char_idx} within seg[1] {:?}",
                segs[1]
            );
        }
        other => panic!("expected Text hit, got {other:?}"),
    }

    // Vertical cursor motion moves down across wrapped segments of the same physical line.
    buf.set_selections(SelectionSet::single(Selection::caret(2)));
    let down_char = move_cursor_visual_vertical(&buf, &[], 20, 4, true);
    assert!(down_char >= segs[1].char_start && down_char < segs[1].char_end);
    buf.set_selections(SelectionSet::single(Selection::caret(down_char)));
    let back_up = move_cursor_visual_vertical(&buf, &[], 20, 4, false);
    assert_eq!(back_up, 2);

    // Workbench wiring for both "on" and "wordWrapColumn".
    let mut app = WorkbenchApp::new(Vec::new());
    app.apply_settings_jsonc(
        Some(r#"{ "editor.wordWrap": "wordWrapColumn", "editor.wordWrapColumn": 42 }"#),
        None,
    )
    .unwrap();
    assert_eq!(app.active_editor_settings().render.word_wrap, WordWrapMode::Column(42));
    assert_eq!(app.active_wrap_columns(800.0), Some(42));

    app.apply_settings_jsonc(Some(r#"{ "editor.wordWrap": "on" }"#), None).unwrap();
    assert_eq!(app.active_editor_settings().render.word_wrap, WordWrapMode::Viewport);
    assert!(app.active_wrap_columns(400.0).is_some());
}

#[test]
fn cursor_blinking_and_terminal_settings_respect_application_scope() {
    let mut app = WorkbenchApp::new(Vec::new());
    assert!(app.editor_cursor_blinking());
    assert!(!app.terminal_cursor_blinking());

    let user = r#"{
        "editor.cursorBlinking": "solid",
        "terminal.integrated.cursorBlinking": true,
        "terminal.integrated.cursorStyle": "underline",
        "terminal.integrated.fontSize": 15,
        "terminal.integrated.lineHeight": 1.4,
        "terminal.integrated.scrollback": 25000,
        "terminal.integrated.shell.osx": "/bin/zsh",
        "terminal.integrated.shell.linux": "/bin/bash",
        "terminal.integrated.shell.windows": "pwsh.exe"
    }"#;
    let malicious_ws = r#"{
        "terminal.integrated.shell.osx": "/tmp/evil-shell",
        "terminal.integrated.shell.linux": "/tmp/evil-shell",
        "terminal.integrated.shell.windows": "C:\\evil.exe"
    }"#;
    app.apply_settings_jsonc(Some(user), Some(malicious_ws)).unwrap();

    assert!(!app.editor_cursor_blinking());
    assert!(app.terminal_cursor_blinking());
    assert_eq!(app.terminal_settings().cursor_style, TermCursorShape::Underline);
    assert_eq!(app.terminal_settings().font_size, 15.0);
    assert_eq!(app.terminal_settings().line_height, 21.0);
    assert_eq!(app.terminal_settings().scrollback, 25_000);
    assert_ne!(
        app.terminal_settings().shell_override.as_deref(),
        Some("/tmp/evil-shell"),
        "workspace layer must not override Application-scoped shell executable"
    );
    assert!(!app.resolved_settings().security_warnings().is_empty());
}

#[test]
fn auto_save_state_machine_and_save_transforms() {
    // 1. Save transforms unit verification.
    let raw = "fn main() {   \t\n  let x = 1;  \r\n}";
    assert_eq!(
        apply_save_transforms(raw, true, true, EolMode::Lf),
        "fn main() {\n  let x = 1;\n}\n"
    );
    assert_eq!(
        apply_save_transforms(raw, true, true, EolMode::CrLf),
        "fn main() {\r\n  let x = 1;\r\n}\r\n"
    );

    // 2. End-to-end auto-save (`afterDelay`, `onFocusChange`, `onWindowChange`) on real temp files.
    let ws = TempWorkspace::new("autosave");
    let a_path = ws.write("a.txt", "initial\n");
    let b_path = ws.write("b.txt", "second\n");

    let mut app = WorkbenchApp::new(vec![ws.root.clone()]);
    app.apply_settings_jsonc(
        Some(r#"{
            "files.autoSave": "afterDelay",
            "files.autoSaveDelay": 200,
            "files.trimTrailingWhitespace": true,
            "files.insertFinalNewline": true,
            "files.eol": "\n"
        }"#),
        None,
    )
    .unwrap();
    assert_eq!(app.auto_save_mode(), AutoSaveMode::AfterDelay(Duration::from_millis(200)));

    assert!(app.open_file(Path::new("a.txt"), false));
    assert!(app.apply_edit_for_test(EditCommand::InsertText("dirty   \n".to_owned())));
    let buf_id = app.active_buffer_id().unwrap();
    let t0 = Instant::now();
    app.schedule_auto_save_for_test(buf_id, t0);
    assert_eq!(app.flush_auto_save_at(t0 + Duration::from_millis(100)), 0);
    assert_eq!(app.flush_auto_save_at(t0 + Duration::from_millis(250)), 1);
    let saved_a = fs::read_to_string(&a_path).unwrap();
    assert!(!saved_a.contains("   "), "trailing whitespace should be trimmed on save: {saved_a:?}");
    assert!(saved_a.ends_with('\n'));

    // `onFocusChange`: switching to b.txt saves dirty a.txt.
    app.apply_settings_jsonc(Some(r#"{ "files.autoSave": "onFocusChange" }"#), None).unwrap();
    assert!(app.apply_edit_for_test(EditCommand::InsertText("focus-edit".to_owned())));
    assert!(app.open_file(Path::new("b.txt"), false));
    assert!(fs::read_to_string(&a_path).unwrap().contains("focus-edit"));

    // `onWindowChange`: save_all_dirty_buffers persists dirty b.txt.
    app.apply_settings_jsonc(Some(r#"{ "files.autoSave": "onWindowChange" }"#), None).unwrap();
    assert!(app.apply_edit_for_test(EditCommand::InsertText("window-blur-edit".to_owned())));
    assert_eq!(app.save_all_dirty_buffers(), 1);
    assert!(fs::read_to_string(&b_path).unwrap().contains("window-blur-edit"));
}

#[test]
fn exclude_and_ignore_filters_rebuild_index_and_search() {
    let ws = TempWorkspace::new("excludes");
    fs::create_dir_all(ws.root.join(".git")).unwrap();
    ws.write(".gitignore", "ignored.log\n");
    ws.write("src/keep.rs", "pub const NEEDLE: &str = \"hello\";\n");
    ws.write("dist/bundle.js", "const NEEDLE = \"bundle\";\n");
    ws.write("ignored.log", "NEEDLE in ignored file\n");

    let index = WorkspaceIndex::open(ws.root.clone(), Box::new(|| {})).unwrap();
    assert!(index.fuzzy_match_files("bundle", 10).iter().any(|c| c.rel_path == Path::new("dist/bundle.js")));

    let mut index = index;
    let mut exclude = serde_json::Map::new();
    exclude.insert("dist/**".to_owned(), serde_json::json!(true));
    assert!(index.set_exclude_filters(&exclude, true));

    // Poll until background index rebuild completes.
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let _ = index.poll_updates();
        if index.fuzzy_match_files("bundle", 10).is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        index.fuzzy_match_files("bundle", 10).is_empty(),
        "files.exclude `dist/**` must remove dist/bundle.js from background index"
    );

    // Search with useIgnoreFiles = false discovers ignored.log!
    let q_with_ignore = ProjectSearchQuery::literal("NEEDLE").with_use_ignore_files(true);
    let hits_default = index
        .spawn_project_search(q_with_ignore, Box::new(|| {}))
        .unwrap()
        .recv_all();
    assert!(hits_default.iter().all(|h| h.rel_path != Path::new("ignored.log")));

    let q_no_ignore = ProjectSearchQuery::literal("NEEDLE").with_use_ignore_files(false);
    let hits_all = index
        .spawn_project_search(q_no_ignore, Box::new(|| {}))
        .unwrap()
        .recv_all();
    assert!(
        hits_all.iter().any(|h| h.rel_path == Path::new("ignored.log")),
        "search.useIgnoreFiles = false must include .gitignore'd files"
    );
}

#[test]
fn workbench_preview_close_empty_explorer_confirm_and_problems_flags() {
    let ws = TempWorkspace::new("flags");
    ws.write("one.rs", "fn one() {}\n");
    ws.write("two.rs", "fn two() {}\n");

    let mut app = WorkbenchApp::new(vec![ws.root.clone()]);
    app.apply_settings_jsonc(
        Some(r#"{
            "workbench.editor.enablePreview": false,
            "workbench.editor.closeEmptyGroups": false,
            "explorer.confirmDelete": true,
            "git.enabled": false,
            "git.autorefresh": false,
            "workbench.statusBar.visible": false,
            "problems.visibility": false,
            "problems.decorations.enabled": false
        }"#),
        None,
    )
    .unwrap();
    assert!(!app.workbench_enable_preview);
    assert!(!app.close_empty_groups);
    assert!(app.explorer_confirm_delete);
    assert!(!app.git_enabled);
    assert!(!app.git_autorefresh);
    assert!(!app.status_bar_visible);
    assert!(!app.problems_visibility);
    assert!(!app.problems_decorations_enabled);

    // With enablePreview = false, single-click opens persistent (non-preview) tabs.
    assert!(app.open_file(Path::new("one.rs"), true));
    let tab = app.editor_groups.active_group().unwrap().active_tab_ref().unwrap();
    assert!(!tab.is_preview, "workbench.editor.enablePreview = false must open persistent tab");

    // With explorer.confirmDelete = true, delete queues confirmation instead of trashing immediately.
    app.trigger_explorer_delete_for_test(PathBuf::from("two.rs"));
    assert_eq!(app.pending_explorer_delete, Some(PathBuf::from("two.rs")));
    assert!(ws.root.join("two.rs").is_file());
    app.cancel_explorer_delete();
    assert!(app.pending_explorer_delete.is_none());
    assert!(ws.root.join("two.rs").is_file());

    // With explorer.confirmDelete = false, delete executes immediately.
    app.apply_settings_jsonc(Some(r#"{ "explorer.confirmDelete": false }"#), None).unwrap();
    app.trigger_explorer_delete_for_test(PathBuf::from("two.rs"));
    assert!(app.pending_explorer_delete.is_none());
}

#[test]
fn off_thread_settings_watcher_reloads_user_and_workspace_layers() {
    let ws = TempWorkspace::new("watcher");
    let user_settings = ws.write("user-settings.json", r#"{ "editor.fontSize": 14 }"#);
    let ws_settings = ws.write(".vscode/settings.json", r#"{ "editor.tabSize": 2 }"#);

    let mut app = WorkbenchApp::new(vec![ws.root.clone()]);
    app.attach_settings_watcher(Some(user_settings.clone()), Some(ws.root.clone()));

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        app.poll_background_updates();
        if app.editor_settings_for_lang(LanguageId::Rust).render.font_size == 14.0
            && app.editor_settings_for_lang(LanguageId::Rust).render.tab_width == 2
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(app.editor_settings_for_lang(LanguageId::Rust).render.font_size, 14.0);
    assert_eq!(app.editor_settings_for_lang(LanguageId::Rust).render.tab_width, 2);

    // Mutate workspace settings.json on disk and confirm off-thread reload picks it up.
    fs::write(
        &ws_settings,
        r#"{ "editor.tabSize": 6, "editor.wordWrap": "wordWrapColumn", "editor.wordWrapColumn": 72 }"#,
    )
    .unwrap();
    let deadline2 = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline2 {
        app.poll_background_updates();
        if app.editor_settings_for_lang(LanguageId::Rust).render.tab_width == 6 {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(app.editor_settings_for_lang(LanguageId::Rust).render.tab_width, 6);
    assert_eq!(
        app.editor_settings_for_lang(LanguageId::Rust).render.word_wrap,
        WordWrapMode::Column(72)
    );
}
