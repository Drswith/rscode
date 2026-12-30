//! Integration tests for DRS-312 (`M10 [V2.1]`):
//! - Dynamic-keymap warm Hover Tooltips (`tooltip.rs`) with `100 ms` delay & `500 ms` warm handoff
//! - All 8 `WhenExpr`-driven native context menu zones (`menus/`) + keyboard nav + `Themes` submenu
//! - Dynamic `.vsix` `contributes.menus` mounting filtered by `WhenExpr`

use std::path::PathBuf;
use std::time::Duration;

use cpui::Key;
use cpui_test::{Harness, Role, Setup};
use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
use rscode_core::{Selection, SelectionSet};
use rscode_vsix::parse_extension_manifest_jsonc;
use rscode_workbench::extensions::ExtensionRecord;
use rscode_workbench::{ActivityView, PanelTab, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};

fn make_harness(app: WorkbenchApp) -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = app;
    app.set_font_kinds(kinds);
    let mut h = Harness::with(
        Setup::new()
            .size(1280.0, 800.0)
            .scale(1.0)
            .fonts(fonts)
            .motion(false),
        app,
    );
    h.settle();
    h
}

fn all_text_labels(h: &Harness<WorkbenchApp>) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter_map(|e| e.name().map(ToOwned::to_owned))
        .collect()
}

fn find_menu_label(
    h: &Harness<WorkbenchApp>,
    name: &str,
) -> Option<cpui_test::Element> {
    let menu_rect = rscode_workbench::vsc_ui::floating_menu::active_menu_rect()?;
    h.all(Role::Label).into_iter().find(|e| {
        e.name() == Some(name) && {
            let (cx, cy) = e.center();
            menu_rect.contains(cx, cy) || cy >= menu_rect.y - 2.0
        }
    })
}

fn has_menu_item(h: &Harness<WorkbenchApp>, name: &str) -> bool {
    let Some(menu_rect) = rscode_workbench::vsc_ui::floating_menu::active_menu_rect() else {
        return false;
    };
    let inside_root = h.all(Role::Label).into_iter().any(|e| {
        e.name() == Some(name) && {
            let (cx, cy) = e.center();
            menu_rect.contains(cx, cy)
        }
    });
    if inside_root {
        return true;
    }
    if let Some(sub_rect) = rscode_workbench::vsc_ui::floating_menu::active_submenu_rect() {
        return h.all(Role::Label).into_iter().any(|e| {
            e.name() == Some(name) && {
                let (cx, cy) = e.center();
                sub_rect.contains(cx, cy)
            }
        });
    }
    false
}

fn has_menu_checkbox(h: &Harness<WorkbenchApp>, name: &str) -> bool {
    use rscode_theme::{IconThemeProvider, VsCodeIconTheme};
    let Some(label) = find_menu_label(h, name) else { return false };
    let check = VsCodeIconTheme::builtin_for_appearance(true).codicon_char("check").unwrap().to_string();
    let (x, y) = label.center();
    h.all(Role::Label).into_iter().any(|item| {
        let (cx, cy) = item.center();
        (item.name() == Some(&check) || item.name() == Some("✓")) && cx < x && (cy - y).abs() < 3.0
    })
}

fn seed_demo_ext_menus(app: &mut WorkbenchApp) {
    let pkg = parse_extension_manifest_jsonc(
        r#"{
            "name": "menu-demo",
            "publisher": "acme",
            "version": "1.0.0",
            "contributes": {
                "commands": [
                    { "command": "acme.alwaysEditor", "title": "Acme Always", "category": "Acme" },
                    { "command": "acme.selEditor", "title": "Acme Selection Only" },
                    { "command": "acme.explorerAction", "title": "Acme Explorer Tool" },
                    { "command": "acme.tabAction", "title": "Acme Tab Tool" },
                    { "command": "acme.scmAction", "title": "Acme SCM Tool" }
                ],
                "menus": {
                    "editor/context": [
                        { "command": "acme.alwaysEditor", "group": "navigation@1" },
                        { "command": "acme.selEditor", "when": "editorHasSelection", "group": "1_edit@1" }
                    ],
                    "explorer/context": [
                        { "command": "acme.explorerAction", "group": "navigation@1" }
                    ],
                    "editor/title/context": [
                        { "command": "acme.tabAction", "group": "navigation@1" }
                    ],
                    "scm/resourceState/context": [
                        { "command": "acme.scmAction", "group": "navigation@1" }
                    ]
                }
            }
        }"#,
        PathBuf::from("/tmp/acme-menu-demo"),
    )
    .expect("parse demo package.json");
    app.extensions.installed.push(ExtensionRecord {
        pkg,
        disabled: false,
        meta_line: "acme.menu-demo · v1.0.0".into(),
        theme_ids: Vec::new(),
        icon_theme_ids: Vec::new(),
    });
}

#[test]
fn warm_tooltips_resolve_dynamic_keybindings_and_handoff_immediately() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.apply_settings_jsonc(Some(r#"{ "workbench.hover.delay": 100 }"#), None)
        .expect("configure 100ms hover delay for M10 tooltip test");
    app.side_bar_visible = true;
    app.panel_visible = true;
    // Rebind TOGGLE_SIDEBAR to confirm zero hardcoded shortcut badges.
    app.keymap
        .apply_keybindings_jsonc(
            r#"[
                { "key": "cmd+b", "command": "-workbench.action.toggleSidebarVisibility" },
                { "key": "cmd+shift+l", "command": "workbench.action.toggleSidebarVisibility" }
            ]"#,
            &app.commands,
        )
        .expect("apply custom keybinding");

    let mut h = make_harness(app);

    // Title bar right-hand buttons sit around y=16 (4 upstream LayoutControlMenu icons,
    // 22px wide, 4px gap, 8px right pad, matching live Electron `titlebar_layout_controls.png`):
    // Customize Layout (~x=1183), Toggle Primary Side Bar (~x=1209),
    // Toggle Panel (~x=1235), Toggle Secondary Side Bar (~x=1261)
    let toggle_sb_pos = (1209.0, 16.0);
    let toggle_panel_pos = (1235.0, 16.0);
    h.move_to(toggle_sb_pos);
    // Before 100ms delay, tooltip should NOT yet be open.
    h.advance(Duration::from_millis(40));
    assert!(
        h.all(Role::Tooltip).is_empty(),
        "tooltip should wait for cpui default 100ms delay"
    );

    // After crossing 100ms, tooltip MUST appear with dynamic rebound shortcut badge!
    h.advance(Duration::from_millis(90));
    let labels = all_text_labels(&h);
    assert!(
        labels.iter().any(|l| l.contains("Toggle Primary Side Bar")),
        "expected Toggle Primary Side Bar tooltip, got: {labels:?}"
    );
    let expected_badge = if Platform::host() == Platform::MacOs {
        "⇧⌘L"
    } else {
        "Cmd+Shift+L"
    };
    // `VscKeybindingLabel` renders each `+`-separated keycap as its own `Label` node on
    // Windows/Linux (`["Cmd", "+", "Shift", "+", "L"]`), and a single `"⇧⌘L"` node on macOS.
    let joined_labels = labels.concat();
    assert!(
        joined_labels.contains(expected_badge),
        "expected rebound shortcut badge {expected_badge} in tooltip, got: {labels:?}"
    );

    // Warm 500ms handoff: moving immediately to neighbor button shows its tooltip WITHOUT waiting 100ms!
    h.move_to(toggle_panel_pos);
    h.frame();
    let warm_labels = all_text_labels(&h);
    assert!(
        warm_labels.iter().any(|l| l.contains("Toggle Panel")),
        "expected immediate warm handoff to Toggle Panel tooltip, got: {warm_labels:?}"
    );

    // Activity Bar Explorer icon tooltip (left rail x=24, y=60).
    h.move_to((24.0, 60.0));
    h.advance(Duration::from_millis(120));
    let ab_labels = all_text_labels(&h);
    assert!(
        ab_labels.iter().any(|l| l.contains("Explorer")),
        "expected Activity Bar Explorer tooltip, got: {ab_labels:?}"
    );

    // Status Bar cursor tooltip (near bottom-right y=789).
    if let Some(ln_el) = h.all(Role::Label).into_iter().find(|e| {
        e.name().is_some_and(|n| n.starts_with("Ln "))
    }) {
        h.move_to(ln_el.center());
        h.advance(Duration::from_millis(120));
        let sb_labels = all_text_labels(&h);
        assert!(
            sb_labels.iter().any(|l| l.contains("Go to Line/Column")),
            "expected Status Bar Go to Line/Column tooltip, got: {sb_labels:?}"
        );
    }

    // Tab full relative path tooltip.
    let active_rel = h
        .app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .map(|t| t.rel_path.to_string_lossy().into_owned())
        .expect("seeded active tab");
    let tab_title = h
        .app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .map(|t| t.title.clone())
        .expect("tab title");
    if let Some(tab_el) = h.all(Role::Label).into_iter().find(|e| {
        e.name() == Some(tab_title.as_str()) && e.rect().y > 32.0 && e.rect().y < 70.0
    }) {
        h.move_to(tab_el.center());
        h.advance(Duration::from_millis(50));
        assert!(rscode_workbench::vsc_ui::active_tooltip_id().is_none(),
            "tab resource titles do not inherit the status bar warm hover");
        h.advance(Duration::from_millis(120));
        let tab_labels = all_text_labels(&h);
        assert!(
            tab_labels.iter().any(|l| l.contains(&active_rel)),
            "expected full relative path {active_rel} in tab tooltip, got: {tab_labels:?}"
        );
    }
}

#[test]
fn all_eight_context_menu_zones_and_ext_menus_work() {
    let mut app = WorkbenchApp::new(Vec::new());
    app.apply_settings_jsonc(Some(r#"{ "workbench.hover.delay": 100 }"#), None)
        .expect("configure 100ms hover delay for M10 tooltip test");
    app.side_bar_visible = true;
    app.panel_visible = true;
    app.execute_command(CommandId::TOGGLE_TERMINAL);
    app.panel_visible = true;
    app.panel_tab = PanelTab::Problems;
    seed_demo_ext_menus(&mut app);

    // Seed one diagnostic row on the active editor file for Zone 1 (`Quick Fix...`) & Zone 5 (Problems).
    let diag_file = app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .map_or_else(|| PathBuf::from("src/main.rs"), |t| t.rel_path.clone());
    app.diagnostics_mut_for_test().set_diagnostics(
        diag_file,
        None,
        vec![Diagnostic {
            range: Range::new(Position::new(0, 0), Position::new(0, 5)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: "expected semicolon".into(),
            ..Default::default()
        }],
    );

    let mut h = make_harness(app);

    // --- Zone 1: Editor code canvas (no selection -> Cut/Copy disabled, acme.selEditor hidden) ---
    h.secondary_click_at((650.0, 260.0));
    assert!(has_menu_item(&h, "Go to Definition"), "Zone 1 missing Go to Definition");
    assert!(has_menu_item(&h, "Find All References"), "Zone 1 missing Find All References");
    assert!(has_menu_item(&h, "Rename Symbol"), "Zone 1 missing Rename Symbol");
    assert!(has_menu_item(&h, "Quick Fix..."), "Zone 1 missing Quick Fix...");
    assert!(has_menu_item(&h, "Format Document"), "Zone 1 missing Format Document");
    assert!(has_menu_item(&h, "Paste"), "Zone 1 missing Paste");
    assert!(has_menu_item(&h, "Command Palette..."), "Zone 1 missing Command Palette...");
    assert!(has_menu_item(&h, "Acme: Acme Always"), "Zone 1 missing mounted ext menu item");
    assert!(
        !has_menu_item(&h, "Acme Selection Only"),
        "Zone 1 should hide editorHasSelection ext menu item when no selection"
    );
    // Keyboard navigation: Escape closes context menu.
    h.key(Key::Down);
    h.key(Key::Escape);
    h.settle();
    assert!(!has_menu_item(&h, "Go to Definition"), "Escape should close Zone 1 menu");

    // Now create a non-empty selection in active editor buffer -> acme.selEditor MUST appear!
    if let Some(buf) = h.app.active_buffer_entry_mut() {
        buf.buffer
            .set_selections(SelectionSet::single(Selection::range(0, 4)));
    }
    h.frame();
    let canvas = h.app.active_tab_view().unwrap().last_rect;
    h.secondary_click_at((canvas.x + 74.0, canvas.y + 10.0));
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.selections().primary(), Selection::range(0, 4));
    assert!(
        has_menu_item(&h, "Acme Selection Only"),
        "Zone 1 should mount editorHasSelection ext menu item when text is selected"
    );
    h.key(Key::Escape);
    h.settle();

    h.secondary_click_at((650.0, 260.0));
    let selection = h.app.active_buffer_entry().unwrap().buffer.selections().primary();
    assert_eq!(selection.anchor, selection.head);
    assert!(selection.head > 4);
    assert!(!has_menu_item(&h, "Acme Selection Only"));
    h.key(Key::Escape);
    h.settle();

    // --- Zone 2: Editor Tab context menu ---
    let tab_title = h
        .app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .map(|t| t.title.clone())
        .expect("active tab");
    let tab_pos = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(tab_title.as_str()) && e.rect().y > 32.0 && e.rect().y < 70.0)
        .expect("tab label")
        .center();
    h.secondary_click_at(tab_pos);
    for expected in [
        "Close",
        "Close Others",
        "Close to the Right",
        "Close Saved",
        "Keep Open",
        "Split & Move",
        "Copy Path",
        "Copy Relative Path",
        "Acme Tab Tool",
    ] {
        assert!(has_menu_item(&h, expected), "Zone 2 missing {expected}");
    }
    let split_move_pos = find_menu_label(&h, "Split & Move").unwrap().center();
    h.click_at(split_move_pos);
    h.settle();
    assert!(has_menu_item(&h, "Split Right"), "Zone 2 Split & Move submenu missing Split Right");
    assert!(has_menu_item(&h, "Split Down"), "Zone 2 Split & Move submenu missing Split Down");
    h.key(Key::Escape);
    h.settle();
    assert!(!has_menu_item(&h, "Split Down"));
    assert!(has_menu_item(&h, "Split & Move"));
    h.key(Key::Escape);
    h.settle();

    // --- Zone 3: Explorer file row, folder row & blank area (ref-menus.json) ---
    h.app.activity_view = ActivityView::Explorer;
    h.settle();
    let file_row_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some("lib.rs")
                && e.rect().x > 48.0
                && e.rect().x < 250.0
                && e.rect().y > 85.0
                && e.rect().y < 260.0
        })
        .expect("explorer regular file row lib.rs");
    h.secondary_click_at(file_row_el.center());
    assert!(
        !has_menu_item(&h, "New File..."),
        "Zone 3a regular file must hide New File... per ref-menus.json"
    );
    assert!(
        !has_menu_item(&h, "New Folder..."),
        "Zone 3a regular file must hide New Folder... per ref-menus.json"
    );
    for expected in [
        "Open With...",
        "Select for Compare",
        "Copy Path",
        "Copy Relative Path",
        "Rename...",
        "Delete",
        "Acme Explorer Tool",
    ] {
        assert!(has_menu_item(&h, expected), "Zone 3a(file) missing {expected}");
    }
    h.key(Key::Escape);
    h.settle();

    // Explorer folder row (`crates`) includes New File... / New Folder...
    let folder_row_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some("crates")
                && e.rect().x > 48.0
                && e.rect().x < 250.0
                && e.rect().y > 85.0
                && e.rect().y < 200.0
        })
        .expect("explorer folder row crates");
    h.secondary_click_at(folder_row_el.center());
    for expected in ["New File...", "New Folder...", "Rename...", "Delete", "Acme Explorer Tool"] {
        assert!(has_menu_item(&h, expected), "Zone 3a(folder) missing {expected}");
    }
    h.key(Key::Escape);
    h.settle();

    // Explorer blank area (lower inside sidebar).
    h.secondary_click_at((140.0, 620.0));
    assert!(has_menu_item(&h, "New File..."), "Zone 3b missing New File...");
    assert!(has_menu_item(&h, "New Folder..."), "Zone 3b missing New Folder...");
    h.key(Key::Escape);
    h.settle();

    // --- Zone 5: Problems diagnostic row ---
    let prob_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name().is_some_and(|n| n.contains("expected semicolon")))
        .expect("problem diagnostic row");
    h.secondary_click_at(prob_el.center());
    for expected in ["Copy", "Copy Message", "Quick Fix..."] {
        assert!(has_menu_item(&h, expected), "Zone 5 missing {expected}");
    }
    h.key(Key::Escape);
    h.settle();

    // --- Zone 6: Integrated Terminal canvas ---
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.app.panel_visible = true;
    h.app.panel_tab = PanelTab::Terminal;
    h.settle();
    h.secondary_click_at((650.0, 700.0));
    // `Split Terminal` lives in `TerminalTabContext` (not `TerminalInstanceContext`) per ref-menus.json.
    for expected in ["Copy", "Paste", "Select All", "Clear", "Kill Terminal"] {
        assert!(has_menu_item(&h, expected), "Zone 6 missing {expected}");
    }
    h.key(Key::Escape);
    h.settle();

    // --- Zone 7: Chrome visibility toggles (.checked checkboxes) ---
    h.secondary_click_at((24.0, 420.0));
    for label in ["Explorer", "Extensions", "Accounts"] {
        assert!(has_menu_checkbox(&h, label), "Zone 7 missing {label}");
    }
    assert!(!has_menu_item(&h, "Status Bar"));
    h.click_at(find_menu_label(&h, "Accounts").unwrap().center());
    h.settle();
    h.secondary_click_at((24.0, 420.0));
    assert!(has_menu_item(&h, "Accounts"));
    assert!(!has_menu_checkbox(&h, "Accounts"));
    h.click_at(find_menu_label(&h, "Accounts").unwrap().center());
    h.settle();
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    h.secondary_click_at((bar.x + bar.w * 0.5, bar.y + bar.h * 0.5));
    let sb_center = find_menu_label(&h, "Hide Status Bar").unwrap().center();
    h.click_at(sb_center);
    h.settle();
    assert!(!h.app.status_bar_visible, "Zone 7 clicking Status Bar should toggle visibility");
    h.key(Key::Escape);
    h.settle();

    // --- Zone 8: Activity Bar Manage Gear menu + Themes submenu ---
    h.secondary_click_at((24.0, 760.0));
    assert!(has_menu_item(&h, "Activity Bar Size"));
    assert!(!has_menu_item(&h, "Themes"));
    h.key(Key::Escape);
    h.settle();
    h.click_at((24.0, 760.0));
    for expected in [
        "Command Palette...",
        "Settings",
        "Keyboard Shortcuts",
        "Extensions",
        "Themes",
    ] {
        assert!(has_menu_item(&h, expected), "Zone 8 missing {expected}");
    }
    let themes_pos = find_menu_label(&h, "Themes").unwrap().center();
    h.click_at(themes_pos);
    h.settle();
    assert!(has_menu_item(&h, "Color Theme"), "Zone 8 Themes submenu missing Color Theme");
    assert!(has_menu_item(&h, "File Icon Theme"), "Zone 8 Themes submenu missing File Icon Theme");
    h.key(Key::Escape);
    h.settle();
    assert!(!has_menu_item(&h, "File Icon Theme"));
    assert!(has_menu_item(&h, "Themes"));
    h.key(Key::Escape);
    h.settle();
}

#[test]
fn zone4_scm_row_diff_canvas_and_extension_status_bar_tooltip() {
    use cpui::{App, Color, Style, Ui};
    use rscode_workbench::ext_ui::{ExtensionStatusBarItem, ExtensionUiState};
    use rscode_workbench::extensions::ExtensionsState;
    use rscode_workbench::menus::builders::{render_diff_context_menu, render_scm_row_menu};
    use rscode_workbench::menus::ScmRowContextAction;
    use rscode_workspace::{KeychordMachine, WhenContext};

    struct MiniMenuApp {
        ext_ui: ExtensionUiState,
        extensions: ExtensionsState,
        keymap: KeychordMachine,
        last_scm: ScmRowContextAction,
    }

    impl App for MiniMenuApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let ctx = WhenContext::EDITOR_FOCUS;
            ui.column().fill().gap(8).p(12).children(|ui| {
                let (_, scm_r) = ui
                    .container(Style::row().w(200).h(24))
                    .children_with_response(|ui| {
                        ui.text("modified.rs");
                    });
                let act = render_scm_row_menu(
                    ui,
                    &scm_r,
                    false,
                    &self.keymap,
                    ctx,
                    Some(&self.extensions),
                    &rscode_workspace::nls::NlsCatalog::english(),
                );
                if act != ScmRowContextAction::None {
                    self.last_scm = act;
                }

                let (_, diff_r) = ui
                    .container(Style::row().w(200).h(40))
                    .children_with_response(|ui| {
                        ui.text("diff canvas");
                    });
                let _ = render_diff_context_menu(
                    ui,
                    &diff_r,
                    std::path::Path::new("modified.rs"),
                    &self.keymap,
                    ctx,
                    Some(&self.extensions),
                    &rscode_workspace::nls::NlsCatalog::english(),
                );

                let _ = rscode_workbench::ext_ui::render::render_extension_status_bar_items(
                    &self.ext_ui,
                    ui,
                    Color::hex(0xFFFFFF),
                    Color::hex(0xFFFFFF),
                    Color::hex(0x333333),
                    &self.keymap,
                    ctx,
                );
            });
        }
    }

    let mut ext_ui = ExtensionUiState::default();
    ext_ui.status_bar_items.push(ExtensionStatusBarItem {
        plugin_id: "acme.demo".into(),
        item_id: "lint".into(),
        text: "Lint: OK".into(),
        tooltip: Some("Acme Linter Healthy".into()),
        command: None,
    });
    let mut extensions = ExtensionsState::new();
    let pkg = parse_extension_manifest_jsonc(
        r#"{
            "name": "scm-demo",
            "publisher": "acme",
            "version": "1.0.0",
            "contributes": {
                "commands": [{ "command": "acme.scmRun", "title": "Acme SCM Run" }],
                "menus": {
                    "scm/resourceState/context": [{ "command": "acme.scmRun", "group": "navigation@1" }]
                }
            }
        }"#,
        PathBuf::from("/tmp/acme-scm"),
    )
    .unwrap();
    extensions.installed.push(ExtensionRecord {
        pkg,
        disabled: false,
        meta_line: "acme.scm-demo · v1.0.0".into(),
        theme_ids: Vec::new(),
        icon_theme_ids: Vec::new(),
    });

    let mut h = Harness::with(
        Setup::new().size(480.0, 320.0).scale(1.0).fonts(cpui_test::fonts()).motion(false),
        MiniMenuApp {
            ext_ui,
            extensions,
            keymap: KeychordMachine::vscode_defaults(Platform::host()),
            last_scm: ScmRowContextAction::None,
        },
    );
    h.settle();

    // Zone 4a: SCM row context menu + mounted ext item
    let scm_pos = h.find(Role::Label, "modified.rs").unwrap().center();
    h.secondary_click_at(scm_pos);
    for expected in ["Stage Changes", "Discard Changes", "Open Changes", "Open File", "Acme SCM Run"] {
        assert!(h.find(Role::Label, expected).is_some(), "Zone 4a missing {expected}");
    }
    let stage_pos = h.find(Role::Label, "Stage Changes").unwrap().center();
    h.click_at(stage_pos);
    h.settle();
    assert_eq!(h.app.last_scm, ScmRowContextAction::Stage);

    // Zone 4b: Diff canvas context menu
    let diff_pos = h.find(Role::Label, "diff canvas").unwrap().center();
    h.secondary_click_at(diff_pos);
    for expected in ["Open File", "Previous Change", "Next Change", "Toggle Inline View", "Command Palette..."] {
        assert!(h.find(Role::Label, expected).is_some(), "Zone 4b missing {expected}");
    }
    h.key(Key::Escape);
    h.settle();

    // Extension Status Bar tooltip
    let ext_sb_pos = h.find(Role::Label, "Lint: OK").unwrap().center();
    h.move_to(ext_sb_pos);
    h.advance(Duration::from_millis(120));
    assert!(
        h.all(Role::Label).into_iter().any(|e| e.name() == Some("Acme Linter Healthy")),
        "expected ExtensionStatusBarItem.tooltip to appear on hover"
    );
}

#[test]
fn mac_hover_restarts_on_target_change_and_cancels_before_input_dispatch() {
    use rscode_workbench::vsc_ui::active_tooltip_id;

    let mut h = make_harness(WorkbenchApp::with_platform(Vec::new(), Platform::MacOs));
    let a = (1209., 16.);
    let b = (1235., 16.);
    let delay = Duration::from_millis(1550);
    h.move_to(a);
    h.advance(Duration::from_millis(1300));
    h.move_to(b);
    h.advance(Duration::from_millis(300));
    assert_eq!(active_tooltip_id(), None, "previous deadline must not open the next action");
    h.key(Key::Escape);
    h.advance(delay);
    assert_eq!(active_tooltip_id(), None);

    h.move_to(a);
    h.advance(delay);
    let first = active_tooltip_id().unwrap();
    h.move_to(b);
    assert_ne!(active_tooltip_id().unwrap(), first);
    h.scroll_at(b, 20., 0.);
    h.advance(delay);
    assert_eq!(active_tooltip_id(), None, "horizontal trackpad scroll cancels until movement");
    h.move_to((b.0 + 1., b.1));
    assert_eq!(active_tooltip_id(), None);
    h.advance(delay);
    assert!(active_tooltip_id().is_some());
    h.key(Key::Left);
    h.advance(delay);
    assert_eq!(active_tooltip_id(), None, "keys consumed by the editor still dismiss the hover");
    h.move_to(a);
    h.advance(delay);
    assert!(active_tooltip_id().is_some());
    h.press_at(a);
    assert_eq!(active_tooltip_id(), None);
    h.move_to(b);
    h.advance(delay);
    assert_eq!(active_tooltip_id(), None);
    h.release_at(b);
    h.advance(delay);
    assert_eq!(active_tooltip_id(), None);
}

#[test]
fn keyboard_toolbar_hover_uses_focus_then_yields_to_escape() {
    use rscode_workbench::vsc_ui::active_tooltip_id;

    let mut h = make_harness(WorkbenchApp::with_platform(Vec::new(), Platform::MacOs));
    h.shortcut(cpui::Shortcut::parse("cmd-,").unwrap());
    h.settle();
    assert!(h.app.preferences_modal_open());
    h.key(Key::Tab);
    h.advance(Duration::from_millis(1400));
    assert_eq!(active_tooltip_id(), None);
    h.advance(Duration::from_millis(150));
    let first = active_tooltip_id().expect("keyboard focus opens the settings action tooltip");
    assert!(h.find(Role::Label, "Open Settings (JSON)").is_some());
    h.key(Key::Right);
    h.advance(Duration::from_millis(1550));
    assert_ne!(active_tooltip_id().unwrap(), first);
    assert!(h.find(Role::Label, "Open Modal Editor in Main Window").is_some());
    for label in ["Maximize Modal Editor", "Close Modal Editor"] {
        h.key(Key::Right);
        h.advance(Duration::from_millis(1550));
        assert!(h.find(Role::Label, label).is_some(), "{label}");
    }
    assert!(h.find(Role::Label, " (Escape)").is_some());
    h.key(Key::Escape);
    h.advance(Duration::from_millis(1550));
    assert_eq!(active_tooltip_id(), None);
}
