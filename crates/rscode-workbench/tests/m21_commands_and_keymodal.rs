//! M21 Wave 2B (`DRS-351`) integration tests:
//! 1. `ref-commands-and-keys.json` table-driven Command Palette & `Keyboard Shortcuts`
//!    (ignores whitespace IDs per `#452`, includes 100% of `View: Toggle *`).
//! 2. Zero raw `CommandId` string leak in UI rows while preserving background ID search &
//!    right-click `Copy Command ID`.
//! 3. `QuickInput` scrollbar `0px` edge-flush (outer `.p(8)` removed).
//! 4. Centered translucent-backdrop `Define Keybinding` modal recorder, row-start hover pencil,
//!    zebra row striping, and inline search-box filter icons (`Record Keys`, `Clear`,
//!    `Sort by Precedence`).
//! 5. Top-right tab bar `editor-actions` `Open Settings (JSON)` and
//!    `Open Keyboard Shortcuts (JSON)` icon buttons (no duplicate inline body buttons).

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use cpui::{Key, Shortcut, Snapshot};
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::editor_groups::TabKind;
use rscode_workbench::keybindings_editor::KeybindingsEditorAction;
use rscode_workbench::keybindings_editor::render::DEFINE_KEYBINDING_PROMPT;
use rscode_workbench::quick_input::{QuickInputAction, QuickInputMode, ref_command_catalog};
use rscode_workbench::{WorkbenchApp, WorkbenchFontKinds};
use rscode_workspace::{CommandId, KeyChord, KeybindingSource, Platform};

const REF_COMMANDS_JSON: &str =
    include_str!("../../../specs/vscode-1.151.1-ref/ref-commands-and-keys.json");

fn make_setup(w: u32, h: u32) -> (Setup, WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(w, h).scale(1.0).fonts(fonts).motion(false);
    (setup, kinds)
}

fn snap_px(snap: &Snapshot, x: u32, y: u32) -> u32 {
    let cx = x.min(snap.width.saturating_sub(1));
    let cy = y.min(snap.height.saturating_sub(1));
    snap.pixels[(cy * snap.width + cx) as usize]
}

fn color_dist(a: u32, b: u32) -> i32 {
    let ar = ((a >> 16) & 0xFF) as i32;
    let ag = ((a >> 8) & 0xFF) as i32;
    let ab = (a & 0xFF) as i32;
    let br = ((b >> 16) & 0xFF) as i32;
    let bg = ((b >> 8) & 0xFF) as i32;
    let bb = (b & 0xFF) as i32;
    (ar - br).abs() + (ag - bg).abs() + (ab - bb).abs()
}

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rscode-m21-w2b-{label}-{}-{nanos}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn primary_key() -> &'static str {
    if Platform::host() == Platform::MacOs {
        "cmd"
    } else {
        "ctrl"
    }
}

fn expected_view_toggle_ids() -> Vec<String> {
    let val: serde_json::Value =
        serde_json::from_str(REF_COMMANDS_JSON).expect("parse ref-commands-and-keys.json");
    let mut out = Vec::new();
    for c in val["commands"].as_array().expect("commands array") {
        let Some(id) = c.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if id.is_empty() || id.chars().any(char::is_whitespace) || id.starts_with('_') {
            continue;
        }
        let cat = c.get("category").and_then(serde_json::Value::as_str);
        let title = c.get("title").and_then(serde_json::Value::as_str);
        if cat == Some("View") && title.is_some_and(|t| t.starts_with("Toggle ")) {
            // The bundle AST attached this F1 title to its non-F1 neighbour.
            // layoutActions.ts and the live Command Palette identify Toggle separately.
            if id == "workbench.action.moveSideBarRight" {
                assert_eq!(title, Some("Toggle Primary Side Bar Position"));
                assert_eq!(c["nls_key"], "vs/workbench/browser/actions/layoutActions::toggleSidebarPosition");
                out.push("workbench.action.toggleSidebarPosition".to_owned());
            } else {
                out.push(id.to_owned());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

#[test]
fn ref_commands_catalog_ignores_whitespace_and_includes_all_view_toggles() {
    let catalog = ref_command_catalog();
    assert!(
        catalog.entries().len() > 1500,
        "expected full VS Code command catalog, got {}",
        catalog.entries().len()
    );
    assert!(
        catalog
            .entries()
            .iter()
            .all(|e| !e.id.is_empty() && !e.id.chars().any(char::is_whitespace)),
        "catalog must drop every upstream entry whose id contains whitespace (#452)"
    );
    // Known upstream dict-title entry (`title.message`) must be parsed cleanly.
    let md_copy_down = catalog
        .get("markdown.editor.copyLinesDown")
        .expect("markdown.editor.copyLinesDown parsed from dict title.message");
    assert_eq!(md_copy_down.title, "Copy Line Down");

    let view_toggles = expected_view_toggle_ids();
    assert!(
        view_toggles.len() >= 25,
        "expected >= 25 View: Toggle * commands, got {}",
        view_toggles.len()
    );

    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.open_quick_input(QuickInputMode::Commands, ">View: Toggle".to_owned());
    let qi_ids: Vec<String> = app
        .quick_input_items()
        .into_iter()
        .filter_map(|it| match it.action {
            QuickInputAction::RunCommand(cmd) => Some(cmd.0.to_owned()),
            _ => None,
        })
        .collect();
    for id in &view_toggles {
        assert!(
            qi_ids.iter().any(|x| x == id),
            "QuickInput `>View: Toggle` missing `{id}`"
        );
    }

    app.open_keybindings_editor();
    app.keybindings_editor.ensure_synced(&app.keymap, &app.commands, app.keymap_revision());
    let kb_ids: Vec<String> = app
        .keybindings_editor
        .rows
        .iter()
        .map(|r| r.command.0.to_owned())
        .collect();
    for id in &view_toggles {
        assert!(
            kb_ids.iter().any(|x| x == id),
            "Keyboard Shortcuts missing `{id}`"
        );
    }
}

#[test]
fn quick_input_commands_zero_raw_id_leak_and_background_id_search() {
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    app.commit_theme("2026-dark");
    app.open_quick_input(QuickInputMode::Commands, ">View: Toggle".to_owned());

    let mut h = Harness::with(setup, app);
    h.settle();

    let items = h.app.quick_input_items();
    assert!(!items.is_empty());
    assert!(
        items.iter().all(|it| it.detail.is_empty()),
        "Command Palette rows must not expose raw CommandId in `detail`"
    );

    let qi_rect = h.app.quick_input_rect().expect("quick input rect");
    let leaked_labels: Vec<String> = h
        .all(Role::Label)
        .into_iter()
        .filter(|el| {
            let r = el.rect();
            r.x >= qi_rect.x && r.x <= qi_rect.x + qi_rect.w && r.y >= qi_rect.y && r.y <= qi_rect.y + qi_rect.h
        })
        .filter_map(|el| el.name().map(str::to_owned))
        .filter(|txt| txt.contains("workbench.action.") || txt.contains("editor.action."))
        .collect();
    assert!(
        leaked_labels.is_empty(),
        "QuickInput UI must not leak raw CommandIds: {leaked_labels:?}"
    );

    // Background search by raw CommandId still finds the human-readable command.
    h.app.open_quick_input(
        QuickInputMode::Commands,
        ">workbench.action.toggleMenuBar".to_owned(),
    );
    h.settle();
    let matched = h.app.quick_input_items();
    assert!(
        matched.iter().any(|it| it.label == "View: Toggle Menu Bar"
            && it.action == QuickInputAction::RunCommand(CommandId("workbench.action.toggleMenuBar"))),
        "expected background CommandId search to match `View: Toggle Menu Bar`, got {matched:?}"
    );
}

#[test]
fn quick_input_scrollbar_is_edge_flush_zero_px_inset() {
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    app.commit_theme("2026-dark");
    app.open_quick_input(QuickInputMode::Commands, ">".to_owned());

    let mut h = Harness::with(setup, app);
    h.settle();
    let qi_rect = h.app.quick_input_rect().expect("quick input rect");

    // Hover inside the Quick Input list region so the overlay scrollbar thumb is visible.
    h.move_to((qi_rect.x + qi_rect.w * 0.5, qi_rect.y + 120.0));
    h.frame();
    h.frame();

    let img = h.snapshot();
    // Move pointer into an empty right margin below row 0 (`y = qi_rect.y + 72..92`, wait:
    // row 0 is selected/blue, row 1 is unselected; avoid hovering a row so hover_bg stays clear).
    // Even simpler: compare `modal_right_inner` vs `modal_right_inner - 10` on the unselected
    // bottom row area where `bg_px` is the modal surface.
    let modal_right_inner = (qi_rect.x + qi_rect.w - 2.0).round() as u32;
    let probe_y = (qi_rect.y + 44.0).round() as u32;
    let bg_px = snap_px(img, qi_rect.x as u32 + 2, (qi_rect.y + 120.0).round() as u32);
    let mut found_thumb_flush = false;
    let mut found_thumb_inset = false;
    for y in probe_y..(probe_y + 24) {
        let edge_px = snap_px(img, modal_right_inner, y);
        if color_dist(edge_px, bg_px) > 10 {
            found_thumb_flush = true;
        }
        // Check `10px` left of the inner border: for a `6px` flush thumb this lies in the
        // empty gutter (only lit if an outer `.p(8)` inset pushed the thumb inward!).
        let inset_px = snap_px(img, modal_right_inner.saturating_sub(10), y);
        // Ignore row 0's blue focus fill (`y < qi_rect.y + 68`) when checking inset.
        if y >= (qi_rect.y + 68.0).round() as u32 && color_dist(inset_px, bg_px) > 10 {
            found_thumb_inset = true;
        }
    }
    assert!(
        found_thumb_flush,
        "expected QuickInput scrollbar thumb flush at x={modal_right_inner} (0px inset from modal border)"
    );
    assert!(
        !found_thumb_inset,
        "did not expect QuickInput scrollbar thumb inset 10px away from modal border"
    );
}

#[test]
fn keybinding_command_hover_tracks_the_label_and_leaves_the_row_clickable() {
    use std::time::Duration;
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    app.set_font_kinds(kinds);
    app.open_keybindings_editor();
    let mut h = Harness::with(setup, app);
    h.settle();
    h.type_text("editor.action.clipboardCopyAction");
    h.advance(Duration::from_millis(500));
    h.settle();
    let label = h.find(Role::Label, "Copy").unwrap().center();
    let tip = "Copy (editor.action.clipboardCopyAction)";
    for blank in [(label.0 + 70., label.1), (label.0, label.1 - 11.)] {
        h.move_to(blank);
        h.settle();
        h.advance(Duration::from_millis(1600));
        h.settle();
        assert!(h.find(Role::Label, tip).is_none());
    }
    h.move_to(label);
    h.settle();
    assert!(h.find(Role::Label, tip).is_none());
    h.advance(Duration::from_millis(1600));
    h.settle();
    assert!(h.find(Role::Label, tip).is_some());
    h.double_click(Role::Label, "Copy");
    h.settle();
    assert!(h.app.keybindings_editor.recording.is_some());
    assert!(h.find(Role::Label, tip).is_none());
}

#[test]
fn keybindings_editor_centered_modal_zero_id_leak_and_search_icons() {
    let dir = temp_dir("kb-modal");
    let user_dir = dir.join("user");
    let ws = dir.join("ws");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let settings_path = user_dir.join("settings.json");
    let kb_path = user_dir.join("keybindings.json");
    let p = primary_key();
    fs::write(
        &kb_path,
        format!(
            "[\n  {{ \"key\": \"{p}+alt+j\", \"command\": \"workbench.action.togglePanel\" }},\n]\n"
        ),
    )
    .unwrap();

    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform_and_settings(vec![ws], Platform::host(), Some(settings_path));
    app.set_font_kinds(kinds);
    app.commit_theme("2026-dark");
    app.open_keybindings_editor();

    let mut h = Harness::with(setup, app);
    h.settle();

    // Zero raw CommandId leak inside Keyboard Shortcuts table rows.
    let leaked: Vec<String> = h
        .all(Role::Label)
        .into_iter()
        .filter_map(|el| el.name().map(str::to_owned))
        .filter(|txt| txt.contains("workbench.action.") || txt.contains("editor.action."))
        .collect();
    assert!(
        leaked.is_empty(),
        "Keyboard Shortcuts rows must not leak raw CommandIds: {leaked:?}"
    );

    // Background CommandId search still works.
    h.app.keybindings_editor.query = "workbench.action.toggleMenuBar".to_owned();
    h.app.keybindings_editor.mark_dirty();
    h.settle();
    assert!(
        h.app
            .keybindings_editor
            .rows
            .iter()
            .any(|r| r.command.0 == "workbench.action.toggleMenuBar")
    );
    h.app.keybindings_editor.query.clear();
    h.app.keybindings_editor.mark_dirty();
    h.settle();

    // Sort by Precedence puts User override rows before System rows.
    h.app.keybindings_editor.sort_by_precedence = true;
    h.app.keybindings_editor.mark_dirty();
    h.settle();
    assert_eq!(
        h.app.keybindings_editor.rows[0].source,
        KeybindingSource::User,
        "Sort by Precedence must place User overrides first"
    );

    // Inline Record Keys filter mode writes quoted chord lookup on shortcut press.
    h.app.keybindings_editor.record_filter_active = true;
    h.frame();
    h.shortcut(Shortcut::command('k'));
    h.frame();
    assert!(!h.app.keybindings_editor.record_filter_active);
    assert_eq!(h.app.keybindings_editor.query, format!("\"{p}+k\""));

    // The editor offsets the centered content by its padding and the widget box edges.
    let sidebar_chord = KeyChord::parse_for_platform(&format!("{p}+b"), Platform::host()).unwrap();
    h.app.apply_keybindings_editor_action(KeybindingsEditorAction::StartRecord(
        CommandId::TOGGLE_SIDEBAR,
        Some(sidebar_chord),
    ));
    h.settle();

    let modal = h
        .app
        .keybindings_editor
        .last_record_modal_rect
        .expect("centered define keybinding modal rect");
    let center_x = modal.x + modal.w * 0.5;
    let center_y = modal.y + modal.h * 0.5;
    // keybindingsEditor.css + keybindingWidgets.ts: 27px editor inset, 10px padding, 1px stroke.
    let expected_x = 640.0 + 27.0 + 10.0 + 1.0;
    assert!(
        (center_x - expected_x).abs() <= 1.0 && (center_y - 439.0).abs() <= 1.0,
        "expected recorder at x={expected_x} inside Preferences body (y=373..505), got {modal:?} (center=({center_x}, {center_y}))"
    );
    let prompt_el = h
        .all(Role::Label)
        .into_iter()
        .find(|el| el.name() == Some(DEFINE_KEYBINDING_PROMPT))
        .expect("expected exact Define Keybinding prompt text");
    let prompt_rect = prompt_el.rect();
    assert!(
        prompt_rect.y > 300.0 && prompt_rect.y < 460.0 && prompt_rect.x > 400.0,
        "expected prompt visually centered in 1280x800 window (not top inline banner), got {prompt_rect:?}"
    );

    // Pressing colliding shortcut displays conflict warning without raw CommandId leak.
    h.shortcut(Shortcut::command('p'));
    h.settle();
    let conflict_labels: Vec<String> = h
        .all(Role::Label)
        .into_iter()
        .filter_map(|el| el.name().map(str::to_owned))
        .collect();
    assert!(
        conflict_labels
            .iter()
            .any(|s| s.contains("existing command(s) have this keybinding")),
        "expected conflict warning link in centered modal"
    );
    assert!(
        conflict_labels
            .iter()
            .all(|s| !s.contains("workbench.action.")),
        "centered modal conflict list must not leak raw CommandIds"
    );

    // Escape cancels cleanly.
    h.key(Key::Escape);
    h.settle();
    assert!(h.app.keybindings_editor.recording.is_none());
    assert!(h.app.keybindings_editor.last_record_modal_rect.is_none());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn top_right_editor_actions_open_json_without_inline_duplicates() {
    let dir = temp_dir("open-json");
    let user_dir = dir.join("user");
    let ws = dir.join("ws");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let settings_path = user_dir.join("settings.json");

    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::with_platform_and_settings(vec![ws], Platform::host(), Some(settings_path));
    app.set_font_kinds(kinds);
    app.commit_theme("2026-dark");

    let mut h = Harness::with(setup, app);
    h.settle();
    let go_to_file_char = char::from_u32(60052)
        .expect("go-to-file codicon")
        .to_string();
    // The empty editor's Go to File watermark remains under the modal in the accessibility tree.
    let watermark = h.get(Role::Label, &go_to_file_char).id;
    let modal = rscode_workbench::preferences_modal::preferences_modal_rect(1280.0, 800.0, false);
    let modal_json_icons = |h: &Harness<WorkbenchApp>| {
        h.all(Role::Label)
            .into_iter()
            .filter(|el| {
                let (x, y) = el.center();
                el.id != watermark && el.name() == Some(go_to_file_char.as_str()) && modal.contains(x, y)
            })
            .collect::<Vec<_>>()
    };

    h.app.execute_command(CommandId::OPEN_SETTINGS);
    h.settle();
    let settings_json_icons = modal_json_icons(&h);
    assert_eq!(settings_json_icons.len(), 1, "expected one Open Settings (JSON) icon in the entire modal");
    let icon_rect = settings_json_icons[0].rect();
    assert!(
        icon_rect.y >= 94.0 && icon_rect.y < 129.0 && icon_rect.x > 1000.0,
        "expected Open Settings (JSON) icon in 35px floating modal header, got {icon_rect:?}"
    );

    // Docked mode keeps the single `go-to-file` icon inside the top-right tab bar (y < 72, x > 1100).
    h.app.dock_settings_editor_to_tab();
    h.settle();
    let docked_icons: Vec<_> = h
        .all(Role::Label)
        .into_iter()
        .filter(|el| el.name() == Some(go_to_file_char.as_str()))
        .collect();
    assert_eq!(docked_icons.len(), 1);
    let docked_rect = docked_icons[0].rect();
    assert!(
        docked_rect.y < 72.0 && docked_rect.x > 1100.0,
        "expected docked Open Settings (JSON) icon in top-right tab bar, got {docked_rect:?}"
    );

    // Close docked Settings tab, then verify floating Keyboard Shortcuts modal header icon.
    h.app.execute_command(CommandId("workbench.action.closeActiveEditor"));
    h.app.open_keybindings_editor();
    h.settle();
    assert!(
        h.all(Role::Label)
            .iter()
            .all(|el| el.name() != Some("Open JSON")),
        "duplicate inline `Open JSON` body button must be removed"
    );
    let kb_json_icons = modal_json_icons(&h);
    assert_eq!(kb_json_icons.len(), 1, "expected one Open Keyboard Shortcuts (JSON) icon in the entire modal");
    let kb_icon_rect = kb_json_icons[0].rect();
    assert!(
        kb_icon_rect.y >= 94.0 && kb_icon_rect.y < 129.0 && kb_icon_rect.x > 1000.0,
        "expected Open Keyboard Shortcuts (JSON) icon in 35px modal header, got {kb_icon_rect:?}"
    );

    // Clicking the top-right icon opens `keybindings.json` in a text tab.
    h.click_at(kb_json_icons[0].center());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        h.app.poll_background_updates();
        h.frame();
        if h.app
            .editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            .is_some_and(|t| t.kind == TabKind::Text && t.title == "keybindings.json")
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let active = h
        .app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .expect("active tab");
    assert_eq!(active.kind, TabKind::Text);
    assert_eq!(active.title, "keybindings.json");

    let _ = fs::remove_dir_all(&dir);
}
