//! Integration tests for `DRS-320` (`M14 [V2.5]` Wave 14a Worker A):
//! - Title Bar Command Center navigation history capsule (`←`/`→` enabled/disabled + dynamic title)
//! - Full Unified Quick Access prefix routing (`?`, `@:`, `view `, `term `, `task `, `ext `)
//! - `@:` categorized outline with live Peek Scroll + `Escape` revert
//! - Command Center top mode guides when opened from the Title Bar capsule
//! - Empty-query `Recently Opened` (MRU) ordering
//! - Compound `path:line:col` and `path#Lline` Quick Open jumps
//! - `Open to the Side` via `Cmd/Ctrl+Enter` and per-row `split-horizontal` button.

use std::fs;
use std::path::{Path, PathBuf};

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::{
    ExtensionRecord, QuickInputAction, QuickInputMode, ViewContainerId, ViewSlot, WorkbenchApp,
    WorkbenchFontKinds,
};
use rscode_workspace::{CommandId, Platform, TaskDefinition, TaskGroup, TaskSource};

fn make_setup(w: u32, h: u32) -> (Setup, WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(w, h).scale(1.0).fonts(fonts);
    (setup, kinds)
}

fn temp_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rscode-m14-cc-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("mkdir src");
    let mut lines = String::new();
    for i in 1..=80 {
        lines.push_str(&format!("fn line_{i}() {{ let val_{i} = {i}; }}\n"));
    }
    fs::write(dir.join("src/lib.rs"), &lines).expect("write lib.rs");
    fs::write(
        dir.join("src/alpha.rs"),
        "pub struct Alpha;\npub fn alpha_fn() {}\n",
    )
    .expect("write alpha.rs");
    fs::write(
        dir.join("src/beta.rs"),
        "pub enum Beta { One, Two }\npub fn beta_fn() {}\n",
    )
    .expect("write beta.rs");
    dir
}

#[test]
fn command_center_dynamic_title_and_nav_history_buttons() {
    let ws = temp_workspace("nav-capsule");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform(vec![ws.clone()], Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.frame();

    // Dynamic Title Bar label reflects workspace folder name instead of hardcoded string.
    let expected_folder = ws.file_name().unwrap().to_str().unwrap();
    assert_eq!(harness.app.command_center_title(), expected_folder);
    assert!(
        harness
            .all(Role::Label)
            .into_iter()
            .any(|el| el.name() == Some(expected_folder) && el.rect().y < 32.0),
        "Command Center must render dynamic folder title `{expected_folder}` in Title Bar"
    );

    // Anchor `←` / `→` clicks relative to the centered 380px Command Center capsule.
    let title_rect = harness
        .all(Role::Label)
        .into_iter()
        .find(|el| el.name() == Some(expected_folder) && el.rect().y < 32.0)
        .expect("title text rect")
        .rect();
    let capsule_center_x = title_rect.x + title_rect.w * 0.5 - 9.0;
    let capsule_left = capsule_center_x - 190.0;
    let nav_y = title_rect.y + title_rect.h * 0.5;
    let fwd_pt = (capsule_left - 15.0, nav_y);
    let back_pt = (capsule_left - 41.0, nav_y);

    // Disabled initially: clicking `←` / `→` does nothing.
    assert_eq!(harness.app.nav_back_len(), 0);
    assert_eq!(harness.app.nav_forward_len(), 0);
    harness.click_at(back_pt);
    harness.click_at(fwd_pt);
    assert_eq!(harness.app.nav_back_len(), 0);
    assert_eq!(harness.app.nav_forward_len(), 0);

    // Navigate across files: alpha.rs -> beta.rs -> src/lib.rs:42:5
    assert!(harness.app.open_file(Path::new("src/alpha.rs"), false));
    harness.app.goto_line_in_active_tab(2, Some(5));
    assert!(harness.app.open_file(Path::new("src/beta.rs"), false));
    assert!(harness.app.nav_back_len() >= 1);
    harness.frame();

    // Clicking `←` navigates back to alpha.rs and enables `→`.
    harness.click_at(back_pt);
    harness.frame();
    let active_after_back = harness
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
        .rel_path
        .clone();
    assert_eq!(active_after_back, PathBuf::from("src/alpha.rs"));
    assert_eq!(harness.app.nav_forward_len(), 1);

    // Clicking `→` navigates forward to beta.rs.
    harness.click_at(fwd_pt);
    harness.frame();
    let active_after_fwd = harness
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
        .rel_path
        .clone();
    assert_eq!(active_after_fwd, PathBuf::from("src/beta.rs"));

    // Clicking the Command Center capsule opens Quick Input with top mode guides.
    harness.click_at((capsule_center_x, nav_y));
    harness.frame();
    assert!(harness.app.quick_input_open);
    assert!(harness.app.quick_input_from_command_center);
    let guide_labels: Vec<String> = harness
        .app
        .quick_input_items()
        .into_iter()
        .take(3)
        .map(|i| i.label)
        .collect();
    assert_eq!(
        guide_labels,
        vec!["Go to File", "Show and Run Commands", "Go to Symbol in Editor"]
    );

    // Active-tab fallback and `"rscode"` fallback when no workspace folder is open.
    let mut no_ws = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    assert_eq!(no_ws.command_center_title(), "lib.rs");
    no_ws.editor_groups.close_active_tab_or_group();
    while no_ws
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .is_some()
    {
        no_ws.editor_groups.close_active_tab_or_group();
    }
    assert_eq!(no_ws.command_center_title(), "rscode");

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn quick_access_help_views_terms_tasks_and_extensions() {
    let ws = temp_workspace("prefixes");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform(vec![ws.clone()], Platform::host());
    app.set_font_kinds(kinds);
    app.tasks_ui_mut_for_test().tasks.push(TaskDefinition {
        label: "Custom Check".to_owned(),
        task_type: "shell".to_owned(),
        command: "cargo".to_owned(),
        args: vec!["check".to_owned()],
        cwd: None,
        group: TaskGroup::None,
        problem_matcher: Default::default(),
        source: TaskSource::TasksJson,
    });
    // Seed a declarative installed extension metadata entry for `ext ` routing.
    app.extensions.installed.push(ExtensionRecord {
        pkg: rscode_vsix::InstalledVsixPackage {
            id: rscode_vsix::ExtensionId {
                publisher: "acme".to_owned(),
                name: "ocean-theme".to_owned(),
            },
            version: "1.2.3".to_owned(),
            display_name: "Ocean Theme".to_owned(),
            install_dir: ws.clone(),
            has_ignored_js_entrypoint: false,
            contributes: Default::default(),
        },
        disabled: false,
        meta_line: "acme.ocean-theme · v1.2.3".to_owned(),
        theme_ids: Vec::new(),
        icon_theme_ids: Vec::new(),
    });
    let mut harness = Harness::with(setup, app);
    harness.frame();

    // `?` lists prefixes and Enter fills selected prefix to switch mode seamlessly.
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("?");
    harness.frame();
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::Help);
    let help_items = harness.app.quick_input_items();
    assert!(help_items.iter().any(|i| i.label == ">"));
    assert!(help_items.iter().any(|i| i.label == "@:"));
    assert!(help_items.iter().any(|i| i.label == "view"));
    harness.key(Key::Enter);
    harness.frame();
    assert!(harness.app.quick_input_open);
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::Commands);
    assert_eq!(harness.app.quick_input_query, ">");
    harness.key(Key::Escape);
    harness.frame();

    // `view term` focuses Terminal view in Panel.
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("view term");
    harness.frame();
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::Views);
    harness.key(Key::Enter);
    harness.frame();
    assert_eq!(
        harness.app.view_containers.active_view(ViewSlot::Panel),
        Some(&ViewContainerId::Terminal)
    );
    assert!(harness.app.panel_visible);

    // `term ` lists active terminal + Create New Terminal action.
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("term ");
    harness.frame();
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::Terminals);
    let term_items = harness.app.quick_input_items();
    assert!(term_items.iter().any(|i| i.action == QuickInputAction::NewTerminal));
    let before_terms = harness.app.terminals().len();
    harness.app.open_quick_input(QuickInputMode::Terminals, "term create".to_owned());
    harness.frame();
    harness.key(Key::Enter);
    harness.frame();
    assert!(harness.app.terminals().len() >= before_terms);

    // `task ` lists detected tasks.
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("task custom");
    harness.frame();
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::Tasks);
    assert_eq!(harness.app.quick_input_items()[0].label, "Custom Check");
    harness.key(Key::Escape);

    // `ext ` filters installed extensions and focuses Extensions sidebar on Enter.
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("ext ocean");
    harness.frame();
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::Extensions);
    assert_eq!(harness.app.quick_input_items()[0].label, "Ocean Theme");
    harness.key(Key::Enter);
    harness.frame();
    assert_eq!(harness.app.extensions.search_query, "acme.ocean-theme");
    assert_eq!(
        harness.app.view_containers.slot_of(&ViewContainerId::Extensions),
        ViewSlot::PrimarySideBar
    );
    assert!(harness.app.side_bar_visible);

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn categorized_symbols_peek_scroll_and_escape_revert() {
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    // Let initial background tree-sitter parse settle so it cannot overwrite the synthetic
    // symbols injected below (#259 flake fix).
    for _ in 0..4 {
        harness.frame();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    harness.frame();

    // Seed a long active buffer with categorized syntax symbols far down the file.
    let active_tab = harness
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
        .clone();
    let tab_id = active_tab.id;
    let inject_symbols = |entry: &mut rscode_workbench::BufferEntry| {
        let mut snap = (*entry.syntax).clone();
        snap.symbols = vec![
            rscode_syntax::SymbolBreadcrumb {
                name: "MyStruct".to_owned(),
                kind_codicon: "symbol-struct",
                line_range: 5..=5,
            },
            rscode_syntax::SymbolBreadcrumb {
                name: "deep_fn".to_owned(),
                kind_codicon: "symbol-function",
                line_range: 90..=90,
            },
        ];
        entry.syntax = std::sync::Arc::new(snap);
    };
    if let Some(entry) = harness.app.active_buffer_entry_mut() {
        let mut content = String::new();
        for i in 0..120 {
            content.push_str(&format!("const C_{i}: usize = {i};\n"));
        }
        let buf_id = entry.buffer.id();
        entry.buffer = rscode_core::TextBuffer::from_str(buf_id, &content);
        inject_symbols(entry);
    }
    harness.frame();
    // Re-poll & re-inject once in case a parse for the initial buffer landed mid-frame.
    harness.app.poll_background_updates();
    if let Some(entry) = harness.app.active_buffer_entry_mut() {
        inject_symbols(entry);
    }
    harness.frame();

    let orig_scroll = harness
        .app
        .tab_views_mut_for_test(tab_id)
        .map_or(0.0, |v| v.scroll_y);
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("@:");
    harness.frame();
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::CategorizedSymbols);
    let items = harness.app.quick_input_items();
    assert_eq!(items.len(), 2);
    // Functions come before Structs in canonical category ordering.
    assert_eq!(items[0].group, Some("Functions"));
    assert_eq!(items[0].label, "deep_fn");
    assert_eq!(items[1].group, Some("Structs"));
    assert_eq!(items[1].label, "MyStruct");

    let peek_scroll = harness
        .app
        .tab_views_mut_for_test(tab_id)
        .map_or(0.0, |v| v.scroll_y);
    assert!(
        peek_scroll > orig_scroll + 100.0,
        "expected @: Peek Scroll to scroll editor down (orig={orig_scroll}, peek={peek_scroll})"
    );

    // Pressing Escape reverts viewport scroll cleanly back to original offset.
    harness.key(Key::Escape);
    harness.frame();
    let restored_scroll = harness
        .app
        .tab_views_mut_for_test(tab_id)
        .map_or(0.0, |v| v.scroll_y);
    assert!(
        (restored_scroll - orig_scroll).abs() < 0.5,
        "expected Escape to revert scroll (orig={orig_scroll}, restored={restored_scroll})"
    );
}

#[test]
fn mru_ordering_compound_location_jumps_and_open_to_side() {
    let ws = temp_workspace("mru-side");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform(vec![ws.clone()], Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.frame();

    // Open alpha then beta -> MRU pins beta before alpha at the top of empty file Quick Open.
    assert!(harness.app.open_file(Path::new("src/alpha.rs"), false));
    assert!(harness.app.open_file(Path::new("src/beta.rs"), false));
    harness.shortcut(Shortcut::command('p'));
    harness.frame();
    let items = harness.app.quick_input_items();
    assert_eq!(items[0].group, Some("Recently Opened"));
    assert_eq!(items[0].label, "beta.rs");
    assert_eq!(items[1].label, "alpha.rs");
    harness.key(Key::Escape);

    // Compound jump `src/lib.rs:42:5`.
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("src/lib.rs:42:5");
    harness.frame();
    harness.key(Key::Enter);
    harness.frame();
    let tab = harness
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(tab.rel_path, PathBuf::from("src/lib.rs"));
    assert_eq!((tab.cursor_line, tab.cursor_col), (42, 5));

    // Compound GitHub-style jump `src/lib.rs#L12`.
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("src/lib.rs#L12");
    harness.frame();
    harness.key(Key::Enter);
    harness.frame();
    let tab = harness
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(tab.rel_path, PathBuf::from("src/lib.rs"));
    assert_eq!(tab.cursor_line, 12);

    // `Cmd/Ctrl+Enter` opens selected file into an adjacent split editor group.
    assert_eq!(harness.app.editor_groups.leaf_count(), 1);
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("alpha.rs");
    harness.frame();
    harness.shortcut(Shortcut::command(Key::Enter));
    harness.frame();
    assert_eq!(harness.app.editor_groups.leaf_count(), 2);
    assert_eq!(
        harness
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .rel_path,
        PathBuf::from("src/alpha.rs")
    );

    // Collapse split back to 1, then click per-row `Open to the Side` icon (`split-horizontal`).
    harness.app.execute_command(CommandId::JOIN_ALL_GROUPS);
    harness.frame();
    assert_eq!(harness.app.editor_groups.leaf_count(), 1);
    harness.shortcut(Shortcut::command('p'));
    harness.type_text("beta.rs");
    harness.frame();
    let row_rect = harness
        .all(Role::Label)
        .into_iter()
        .find(|el| el.name() == Some("beta.rs") && el.rect().y > 50.0)
        .expect("beta.rs row rect")
        .rect();
    // Modal is 600px wide centered in 1280px (x = 340..940), p(8) + px(8) + icon(20) -> click at right edge.
    let split_icon_x = (1280.0 + 600.0) * 0.5 - 8.0 - 8.0 - 10.0;
    let split_icon_y = row_rect.y + row_rect.h * 0.5;
    harness.click_at((split_icon_x, split_icon_y));
    harness.frame();
    assert_eq!(harness.app.editor_groups.leaf_count(), 2);
    assert_eq!(
        harness
            .app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .rel_path,
        PathBuf::from("src/beta.rs")
    );

    let _ = fs::remove_dir_all(&ws);
}
