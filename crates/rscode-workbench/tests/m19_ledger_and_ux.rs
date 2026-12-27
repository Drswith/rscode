//! Integration & headless tests for `DRS-339` (`ADR-0007` Decision D):
//! 1. `explorer.compactFolders` (`a/b/c` collapsing, `Left`/`Right`/`Home`/`End` segment focus,
//!    hover/target segment scoping, and creating a file inside middle segment `b`).
//! 2. Tree `TypeNavigation` (`800ms` buffer reset) in Explorer & `Keyboard Shortcuts`, plus
//!    `Cmd/Ctrl+Alt+F` (`F3`) inline filter overlay (`Highlight`/`Filter` dual mode & `Escape`
//!    expansion/scroll restore).
//! 3. `Local History` snapshot engine driving Explorer `TIMELINE` (save, mergeWindow,
//!    maxFileEntries cap, rename/move follow, dual-pane Diff, restore, delete, and Command
//!    Palette `Local History: Find Entry to Restore`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpui::{Context, Key, Offscreen, Theme};
use rscode_core::EditCommand;
use rscode_workbench::explorer::filter::{
    TYPE_NAV_RESET, TreeFilterMode, TypeNavState, find_type_nav_match, match_highlight_span,
};
use rscode_workbench::quick_input::QuickInputMode;
use rscode_workbench::{DiffSource, TabKind, WorkbenchApp};
use rscode_workspace::{
    CommandId, LocalHistoryConfig, ResolvedSettings, delete_history_entry, list_history_entries,
    record_rename_history, record_snapshot, uri_hash_dir_name,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "rscode_m19_{label}_{}_{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn compact_folders_a_b_c_segment_nav_and_create_in_middle_segment() {
    let ws = TempDir::new("compact");
    fs::create_dir_all(ws.path().join("a/b/c")).expect("mkdir a/b/c");
    fs::write(ws.path().join("a/b/c/main.rs"), "fn main() {}\n").expect("write main.rs");

    let mut app = WorkbenchApp::new(vec![ws.path().to_path_buf()]);
    assert!(app.explorer_panes.ux.compact_folders, "default must be true");

    // Single-child directory chain a -> b -> c collapses into ONE row with 3 segments.
    let compact = app.workspace_index.as_ref().unwrap().compact_tree_rows();
    assert_eq!(compact.len(), 1);
    assert_eq!(compact[0].name, "a/b/c");
    assert_eq!(compact[0].segments.len(), 3);
    assert_eq!(compact[0].segments[0].rel_path, PathBuf::from("a"));
    assert_eq!(compact[0].segments[1].rel_path, PathBuf::from("a/b"));
    assert_eq!(compact[0].segments[2].rel_path, PathBuf::from("a/b/c"));

    // Keyboard Left / Right / Home / End focus navigation across segments.
    app.explorer_panes.ux.focused_row_idx = Some(0);
    app.explorer_panes.ux.focused_node_id = Some(compact[0].node_id);
    app.explorer_panes.ux.focused_segment_idx = 2;
    assert_eq!(app.explorer_panes.ux.step_segment_focus(Key::Left, 3), Some(1));
    assert_eq!(app.explorer_panes.ux.target_segment(&compact[0]).unwrap().rel_path, PathBuf::from("a/b"));
    assert_eq!(app.explorer_panes.ux.step_segment_focus(Key::Home, 3), Some(0));
    assert_eq!(app.explorer_panes.ux.target_segment(&compact[0]).unwrap().rel_path, PathBuf::from("a"));
    assert_eq!(app.explorer_panes.ux.step_segment_focus(Key::End, 3), Some(2));
    assert_eq!(app.explorer_panes.ux.step_segment_focus(Key::Left, 3), Some(1));

    // Hovered middle segment `b` also scopes target_segment to `a/b`.
    app.explorer_panes.ux.hovered_segment = Some((compact[0].node_id, 1));
    assert_eq!(
        app.explorer_panes.ux.target_segment(&compact[0]).unwrap().rel_path,
        PathBuf::from("a/b")
    );

    // Creating a file inside middle segment `b` splits `a/b/c` into `a/b` with children `c` & `middle.rs`.
    let mid_dir = app.explorer_panes.ux.target_segment(&compact[0]).unwrap().rel_path.clone();
    assert_eq!(mid_dir, PathBuf::from("a/b"));
    app.workspace_index
        .as_mut()
        .unwrap()
        .create_file(&mid_dir.join("middle.rs"))
        .expect("create middle.rs");
    app.workspace_index
        .as_mut()
        .unwrap()
        .expand_ancestors(&mid_dir.join("middle.rs"));
    let after = app.workspace_index.as_ref().unwrap().compact_tree_rows();
    assert_eq!(after[0].name, "a/b");
    assert_eq!(after[0].segments.len(), 2);
    assert!(after.iter().any(|r| r.name == "c" && r.depth == 1));
    assert!(after.iter().any(|r| r.name == "middle.rs" && r.depth == 1));

    // Headless render smoke check with compact row visible.
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut renderer = Offscreen::with_fonts(1024.0, 640.0, 1.0, &fonts).unwrap();
    let mut ctx = Context::new(Theme::dark());
    app.set_font_kinds(kinds);
    app.side_bar_visible = true;
    let _ = ctx.frame(&mut renderer, &mut app);

    // Hot-rewiring `explorer.compactFolders = false` disables collapsing.
    let resolved = ResolvedSettings::from_jsonc_layers(
        Some(r#"{ "explorer.compactFolders": false }"#),
        None,
    )
    .expect("parse settings");
    app.apply_resolved_settings(resolved);
    assert!(!app.explorer_panes.ux.compact_folders);
}

#[test]
fn explorer_type_nav_800ms_reset_and_filter_overlay_dual_mode_escape_restore() {
    // 1. TypeNavigation 800ms reset behavior.
    let mut nav = TypeNavState::new();
    let t0 = Instant::now();
    assert_eq!(nav.push_char_at('s', t0), "s");
    assert_eq!(nav.push_char_at('e', t0 + Duration::from_millis(400)), "se");
    assert_eq!(
        nav.push_char_at('f', t0 + Duration::from_millis(400) + TYPE_NAV_RESET + Duration::from_millis(5)),
        "f",
        "buffer must reset after >800ms idle"
    );

    let labels = ["alpha.rs", "beta.rs", "explorer.rs", "finder.rs", "settings.rs"];
    assert_eq!(find_type_nav_match(labels, "fi"), Some(3));
    assert_eq!(find_type_nav_match(labels, "set"), Some(4));
    assert_eq!(match_highlight_span("finder.rs", "ind"), Some((1, 4)));

    // 2. Explorer filter overlay dual mode (`Highlight` / `Filter`) + `Escape` restore.
    let ws = TempDir::new("filter");
    fs::create_dir_all(ws.path().join("src/deep")).unwrap();
    fs::create_dir_all(ws.path().join("docs")).unwrap();
    fs::write(ws.path().join("src/deep/target_widget.rs"), "pub struct W;\n").unwrap();
    fs::write(ws.path().join("src/other.rs"), "pub struct O;\n").unwrap();
    fs::write(ws.path().join("docs/target_guide.md"), "# Guide\n").unwrap();

    let mut app = WorkbenchApp::new(vec![ws.path().to_path_buf()]);
    let idx = app.workspace_index.as_mut().unwrap();
    idx.toggle_dir_path(Path::new("docs"));
    let orig_expanded = idx.expanded_paths();
    assert_eq!(orig_expanded, vec![PathBuf::from("docs")]);

    // Open overlay saving prior expansion and scroll state.
    app.explorer_panes.ux.scroll_y = 42.0;
    app.explorer_panes.ux.filter.open_overlay(orig_expanded.clone(), 42.0);
    app.explorer_panes.ux.filter.query = "target".to_owned();
    app.explorer_panes.ux.sync_filter_cache(app.workspace_index.as_ref().unwrap());

    // Highlight mode exposes collapsed folder match count badge (`src` has 1, `docs` has 1).
    assert_eq!(app.explorer_panes.ux.filter.mode, TreeFilterMode::Highlight);
    assert_eq!(app.explorer_panes.ux.cached_match_badges.get(Path::new("src")).copied(), Some(1));
    assert_eq!(app.explorer_panes.ux.cached_match_badges.get(Path::new("docs")).copied(), Some(1));

    // Filter mode expands matching paths and excludes non-matching `other.rs`.
    app.explorer_panes.ux.filter.mode = TreeFilterMode::Filter;
    let filtered = &app.explorer_panes.ux.cached_filtered_rows;
    assert!(filtered.iter().any(|r| r.name == "target_widget.rs"));
    assert!(filtered.iter().any(|r| r.name == "target_guide.md"));
    assert!(!filtered.iter().any(|r| r.name == "other.rs"));

    // Escape restores prior expansion & scroll state exactly.
    let (saved_exp, saved_scroll) = app.explorer_panes.ux.filter.close_and_restore();
    assert!(!app.explorer_panes.ux.filter.open);
    assert_eq!(saved_exp, Some(orig_expanded.clone()));
    assert_eq!(saved_scroll, Some(42.0));
    if let Some(paths) = saved_exp {
        app.workspace_index.as_mut().unwrap().set_expanded_paths(paths);
    }
    assert_eq!(app.workspace_index.as_ref().unwrap().expanded_paths(), orig_expanded);

    // 3. Keyboard Shortcuts table also owns a TypeNavState and jumps on prefix.
    app.execute_command(CommandId::OPEN_GLOBAL_KEYBINDINGS);
    app.keybindings_editor.ensure_synced(&app.keymap, &app.commands, app.keymap_revision());
    let prefix = app.keybindings_editor.type_nav.push_char_at('s', Instant::now()).to_owned();
    let hit = find_type_nav_match(
        app.keybindings_editor.rows.iter().map(|r| r.title.as_str()),
        &prefix,
    );
    assert!(hit.is_some(), "keybindings TypeNavigation should match a command starting with 's'");
}

#[test]
fn local_history_save_timeline_diff_restore_rename_and_max_entries() {
    let ws = TempDir::new("lh_ws");
    let hist = TempDir::new("lh_store");
    let file_abs = ws.path().join("notes.rs");
    fs::write(&file_abs, "fn v1() {}\n").unwrap();

    // Direct store tests: mergeWindow, maxFileEntries cap, rename follow, delete.
    let cfg_cap = LocalHistoryConfig {
        enabled: true,
        merge_window_secs: 0,
        max_file_entries: 3,
        max_file_size_bytes: 256 * 1024,
        exclude_globs: vec!["**/target/**".to_owned()],
    };
    for i in 1..=5 {
        let body = format!("fn v{i}() {{}}\n");
        record_snapshot(hist.path(), &file_abs, body.as_bytes(), &cfg_cap, 1_000 + i * 5_000, Some("File Saved")).unwrap();
    }
    let list = list_history_entries(hist.path(), &file_abs).unwrap();
    assert_eq!(list.len(), 3, "maxFileEntries=3 must prune oldest snapshots");
    let hist_dir = hist.path().join(uri_hash_dir_name(&file_abs));
    assert!(hist_dir.join("entries.json").is_file());

    // Excluded path is skipped.
    let excluded = ws.path().join("target/debug/out.rs");
    assert!(record_snapshot(hist.path(), &excluded, b"ignored", &cfg_cap, 99_000, None).unwrap().is_none());

    // Merge window coalesces saves within 10s.
    let cfg_merge = LocalHistoryConfig { merge_window_secs: 10, ..cfg_cap.clone() };
    let merge_file = ws.path().join("merge.rs");
    record_snapshot(hist.path(), &merge_file, b"a", &cfg_merge, 10_000, Some("File Saved")).unwrap();
    record_snapshot(hist.path(), &merge_file, b"b", &cfg_merge, 15_000, Some("File Saved")).unwrap();
    assert_eq!(list_history_entries(hist.path(), &merge_file).unwrap().len(), 1);

    // Rename migrates history directory cleanly.
    let renamed_abs = ws.path().join("notes_renamed.rs");
    assert!(record_rename_history(hist.path(), &file_abs, &renamed_abs, 50_000).unwrap());
    assert!(list_history_entries(hist.path(), &file_abs).unwrap().is_empty());
    assert_eq!(list_history_entries(hist.path(), &renamed_abs).unwrap().len(), 3);

    // Delete single entry.
    let first_id = list_history_entries(hist.path(), &renamed_abs).unwrap()[0].id.clone();
    assert!(delete_history_entry(hist.path(), &renamed_abs, &first_id).unwrap());
    assert_eq!(list_history_entries(hist.path(), &renamed_abs).unwrap().len(), 2);

    // Full WorkbenchApp integration: save -> background snapshot -> TIMELINE -> Diff -> Restore -> Command Palette.
    fs::write(&file_abs, "fn initial() {}\n").unwrap();
    let mut app = WorkbenchApp::new(vec![ws.path().to_path_buf()]);
    app.set_local_history_root_for_test(hist.path().to_path_buf());
    let resolved = ResolvedSettings::from_jsonc_layers(
        Some(r#"{ "workbench.localHistory.mergeWindow": 0, "workbench.localHistory.maxFileEntries": 10 }"#),
        None,
    )
    .unwrap();
    app.apply_resolved_settings(resolved);

    assert!(app.open_file(Path::new("notes.rs"), false));
    assert!(app.save_active_buffer());

    // Edit to v2 and save.
    let end = app.active_buffer_entry().unwrap().buffer.rope().len_chars();
    app.apply_edit_for_test(EditCommand::ReplaceRanges {
        edits: vec![(0..end, "fn edited_v2() {}\n".to_owned())],
    });
    assert!(app.save_active_buffer());

    // Poll background Local History worker until snapshot is visible in TIMELINE.
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        app.poll_background_updates();
        if !app.timeline_state.local_history().entries().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(
        !app.timeline_state.local_history().entries().is_empty(),
        "expected saved snapshots to surface in TIMELINE pane"
    );

    // Open dual-pane Diff (`Compare with File`).
    let diff_id = app
        .open_local_history_diff_tab(&file_abs, "snap1", "File Saved", b"fn initial() {}\n", None, None)
        .expect("open history diff");
    assert_eq!(app.active_diff_tab().unwrap().source, DiffSource::Timeline);
    assert!(matches!(
        app.editor_groups.active_group().unwrap().active_tab_ref().unwrap().kind,
        TabKind::Diff { diff_id: d } if d == diff_id
    ));

    // Restore prior contents (`fn initial() {}\n`).
    assert!(app.restore_local_history_bytes(&file_abs, b"fn initial() {}\n"));
    assert_eq!(fs::read_to_string(&file_abs).unwrap(), "fn initial() {}\n");

    // Command Palette `Local History: Find Entry to Restore` opens LocalHistoryPicker.
    assert!(app.commands.get(CommandId::LOCAL_HISTORY_FIND_ENTRY).is_some());
    app.execute_command(CommandId::LOCAL_HISTORY_FIND_ENTRY);
    assert!(app.quick_input_open);
    assert_eq!(app.quick_input_mode, QuickInputMode::LocalHistoryPicker);
}

#[test]
fn explorer_fuzzy_toggle_refilters_the_visible_tree_on_click() {
    use cpui_test::{Harness, Role, Setup};
    use rscode_theme::IconThemeProvider;

    let ws = TempDir::new("fuzzy-toggle");
    let root = ws.path().join("project");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("finder.rs"), "").unwrap();
    fs::write(root.join("fr.rs"), "").unwrap();
    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::new(vec![root]);
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let glyph = |name| app.icon_theme().codicon_char(name).unwrap().to_string();
    let mode = glyph("list-filter");
    let fuzzy = glyph("search-fuzzy");
    let mut harness = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    harness.settle();
    harness.shortcut(cpui::Shortcut::parse("cmd-alt-f").unwrap());
    harness.settle();
    harness.type_text("fr");
    harness.settle();
    for (toggle, expect_subsequence) in [(&mode, true), (&fuzzy, false), (&fuzzy, true)] {
        let center = harness.all(Role::Label).into_iter()
            .find(|el| el.name() == Some(toggle.as_str())).expect("tree toggle").center();
        harness.move_to(center);
        harness.click_at(center);
        harness.settle();
        let labels = harness.all(Role::Label);
        assert!(labels.iter().any(|el| el.name() == Some("fr")));
        assert_eq!(labels.iter().any(|el| el.name() == Some("inde")), expect_subsequence);
        assert!(!labels.iter().any(|el| el.name() == Some("finder.rs")));
    }
}
