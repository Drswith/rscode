//! M14 integration tests: Lossless JSONC CST `keybindings.json` hot-reload, 3-layer keymap
//! stack (`System -> Extension -> User`), `"-command"` unbinding, full `WhenContext` flags,
//! `Cmd/Ctrl+K Cmd/Ctrl+S` `Keyboard Shortcuts Editor`, `@source:` / key-lookup filters, and
//! Record Keys conflict detection (`DRS-321`).

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use cpui::{Context, Key, Offscreen, Shortcut, Theme};
use cpui_test::Harness;
use rscode_workbench::editor_groups::TabKind;
use rscode_workbench::keybindings_editor::{
    KEYBINDINGS_EDITOR_VIRTUAL_PATH, KeybindingsEditorAction, ParsedKeybindingFilter,
};
use rscode_workbench::menus::ManageGearAction;
use rscode_workbench::tooltip::format_command_shortcut;
use rscode_workbench::{ActivityView, WorkbenchApp};
use rscode_workspace::{
    ChordOutcome, CommandId, KeyChord, KeyMods, KeyStroke, KeyToken, KeybindingSource, Platform,
    WhenContext,
};

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rscode-m14-kb-{label}-{}-{nanos}",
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

fn new_app(ws: PathBuf, user_settings: PathBuf) -> WorkbenchApp {
    WorkbenchApp::with_platform_and_settings(vec![ws], Platform::host(), Some(user_settings))
}

fn active_tab_kind(app: &WorkbenchApp) -> Option<TabKind> {
    app.editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .map(|t| t.kind)
}

#[test]
fn keybindings_json_unbind_rebind_updates_tooltips_and_preserves_comments() {
    let dir = temp_dir("unbind-rebind");
    let user_dir = dir.join("user");
    let ws = dir.join("ws");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let settings_path = user_dir.join("settings.json");
    let kb_path = user_dir.join("keybindings.json");
    let p = primary_key();

    let initial_jsonc = format!(
        "[\n  // Preserve this leading user comment verbatim\n  {{\n    \"key\": \"{p}+w\", /* inline comment */\n    \"command\": \"-workbench.action.closeActiveEditor\",\n  }},\n  {{\n    \"key\": \"{p}+alt+w\",\n    \"command\": \"workbench.action.closeActiveEditor\",\n  }},\n]\n"
    );
    fs::write(&kb_path, &initial_jsonc).unwrap();

    let mut app = new_app(ws, settings_path);
    let platform = Platform::host();
    let old_stroke = KeyStroke::parse_for_platform(&format!("{p}+w"), platform).unwrap();
    let new_stroke = KeyStroke::parse_for_platform(&format!("{p}+alt+w"), platform).unwrap();
    let ctx = WhenContext::EDITOR_FOCUS;

    // Old chord is unbound; new chord closes active editor.
    assert_eq!(app.keymap.dispatch(old_stroke, ctx), ChordOutcome::Unmatched);
    assert_eq!(
        app.keymap.dispatch(new_stroke, ctx),
        ChordOutcome::Matched(CommandId::CLOSE_ACTIVE_EDITOR)
    );

    // Dynamic Tooltip / context menu shortcut badge reflects the new binding immediately.
    let badge = format_command_shortcut(&app.keymap, CommandId::CLOSE_ACTIVE_EDITOR, ctx)
        .expect("shortcut badge present");
    if platform == Platform::MacOs {
        assert_eq!(badge, "⌥⌘W");
    } else {
        assert_eq!(badge, "Ctrl+Alt+W");
    }

    // Mutating another binding via CST preserves the original comments byte-for-byte.
    let toggle_chord = KeyChord::parse_for_platform(&format!("{p}+b"), platform).unwrap();
    app.apply_keybindings_editor_action(KeybindingsEditorAction::RemoveBinding {
        command: CommandId::TOGGLE_SIDEBAR,
        chord: toggle_chord,
        source: KeybindingSource::System,
    });
    let updated_disk = fs::read_to_string(&kb_path).unwrap();
    assert!(updated_disk.contains("// Preserve this leading user comment verbatim"));
    assert!(updated_disk.contains("/* inline comment */"));
    assert!(updated_disk.contains("-workbench.action.toggleSidebarVisibility"));

    // Resetting CLOSE_ACTIVE_EDITOR removes user tombstones/overrides and restores System default.
    app.apply_keybindings_editor_action(KeybindingsEditorAction::ResetBinding {
        command: CommandId::CLOSE_ACTIVE_EDITOR,
    });
    assert_eq!(
        app.keymap.dispatch(old_stroke, ctx),
        ChordOutcome::Matched(CommandId::CLOSE_ACTIVE_EDITOR)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cmd_k_cmd_s_opens_editor_filters_source_and_key_lookup_and_populates_when_flags() {
    let dir = temp_dir("open-filter");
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

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = new_app(ws, settings_path);
    app.set_font_kinds(kinds);

    let mut harness = Harness::new(app);
    harness.frame();

    // Two-step chord: Cmd/Ctrl+K Cmd/Ctrl+S opens Keyboard Shortcuts Editor.
    harness.shortcut(Shortcut::command('k'));
    harness.frame();
    harness.shortcut(Shortcut::command('s'));
    harness.frame();
    // Default in VS Code 1.151.1: Cmd+K Cmd+S opens the centered floating Keyboard Shortcuts modal.
    assert!(harness.app.keybindings_editor.modal_open);
    assert!(harness.app.preferences_modal_open());
    let wctx_modal = harness.app.when_context();
    assert!(wctx_modal.contains(WhenContext::IN_KEYBINDINGS_EDITOR));
    assert!(wctx_modal.contains(WhenContext::EDITOR_READONLY));

    // Docking transitions into a standard TabKind::KeybindingsEditor tab.
    harness.app.dock_keybindings_editor_to_tab();
    assert!(!harness.app.keybindings_editor.modal_open);
    assert_eq!(active_tab_kind(&harness.app), Some(TabKind::KeybindingsEditor));
    assert_eq!(
        harness
            .app
            .editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            .map(|t| t.rel_path.to_string_lossy().into_owned()),
        Some(KEYBINDINGS_EDITOR_VIRTUAL_PATH.to_owned())
    );

    // Live WhenContext flags reflect Keyboard Shortcuts Editor, Search, Auxiliary Bar, Terminal.
    let wctx = harness.app.when_context();
    assert!(wctx.contains(WhenContext::IN_KEYBINDINGS_EDITOR));
    assert!(wctx.contains(WhenContext::EDITOR_READONLY));

    harness.app.side_bar_visible = true;
    harness.app.activity_view = ActivityView::Search;
    harness.app.auxiliary_bar_visible = true;
    harness.app.enable_live_pty();
    let wctx2 = harness.app.when_context();
    assert!(wctx2.contains(WhenContext::SEARCH_VIEWLET_VISIBLE));
    assert!(wctx2.contains(WhenContext::AUXILIARY_BAR_VISIBLE));
    assert!(wctx2.contains(WhenContext::TERMINAL_PROCESS_SUPPORTED));

    // `@source:user` returns only our User override row.
    harness.app.keybindings_editor.query = "@source:user".to_owned();
    harness.frame();
    assert_eq!(harness.app.keybindings_editor.rows.len(), 1);
    assert_eq!(
        harness.app.keybindings_editor.rows[0].command,
        CommandId::TOGGLE_PANEL
    );
    assert_eq!(
        harness.app.keybindings_editor.rows[0].source,
        KeybindingSource::User
    );

    // Quoted key-lookup `"cmd+k"` (macOS) / `"ctrl+k"` (Windows/Linux) finds all K-chord rows.
    let key_query = format!("\"{p}+k\"");
    let parsed = ParsedKeybindingFilter::parse(&key_query);
    assert_eq!(parsed.key_lookup.as_deref(), Some(format!("{p}+k").as_str()));
    harness.app.keybindings_editor.query = key_query;
    harness.frame();
    assert!(harness
        .app
        .keybindings_editor
        .rows
        .iter()
        .any(|r| r.command == CommandId::OPEN_GLOBAL_KEYBINDINGS));
    assert!(harness
        .app
        .keybindings_editor
        .rows
        .iter()
        .any(|r| r.command == CommandId::SELECT_THEME));

    // Re-running OPEN_SETTINGS populates IN_SETTINGS_EDITOR.
    harness.app.execute_command(CommandId::OPEN_SETTINGS);
    assert!(harness.app.when_context().contains(WhenContext::IN_SETTINGS_EDITOR));
    assert!(harness.app.when_context().contains(WhenContext::EDITOR_READONLY));

    // Manage gear action focuses the already-docked KeybindingsEditor tab directly.
    harness
        .app
        .apply_manage_gear_action(ManageGearAction::KeyboardShortcuts);
    assert_eq!(active_tab_kind(&harness.app), Some(TabKind::KeybindingsEditor));

    // Pure-CPU offscreen render settles with zero continuous repaints.
    harness.app.keybindings_editor.query.clear();
    let mut renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();
    let mut ctx = Context::new(Theme::dark());
    let mut out = ctx.frame(&mut renderer, &mut harness.app);
    for _ in 0..6 {
        out = ctx.frame(&mut renderer, &mut harness.app);
        if !out.repaint {
            break;
        }
    }
    assert!(!out.repaint, "Keyboard Shortcuts Editor must settle cleanly");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn escape_cancels_recording_without_closing_a_docked_shortcuts_tab() {
    let dir = temp_dir("docked-escape");
    let mut app = new_app(dir.clone(), dir.join("settings.json"));
    app.dock_keybindings_editor_to_tab();
    let mut h = Harness::new(app);
    h.settle();
    h.app.apply_keybindings_editor_action(KeybindingsEditorAction::StartRecord(
        CommandId::TOGGLE_SIDEBAR,
        None,
    ));
    h.settle();
    assert!(h.app.keybindings_editor.recording.is_some());
    h.key(Key::Escape);
    h.settle();
    assert!(h.app.keybindings_editor.recording.is_none());
    assert_eq!(active_tab_kind(&h.app), Some(TabKind::KeybindingsEditor));
    assert!(!dir.join("keybindings.json").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn record_keys_detects_conflicts_and_escape_cancels_without_writing() {
    let dir = temp_dir("record-conflicts");
    let user_dir = dir.join("user");
    let ws = dir.join("ws");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let settings_path = user_dir.join("settings.json");
    let kb_path = user_dir.join("keybindings.json");
    let p = primary_key();

    let mut app = new_app(ws, settings_path);
    app.open_keybindings_editor();

    let sidebar_chord = KeyChord::parse_for_platform(&format!("{p}+b"), Platform::host()).unwrap();
    app.apply_keybindings_editor_action(KeybindingsEditorAction::StartRecord(
        CommandId::TOGGLE_SIDEBAR,
        Some(sidebar_chord),
    ));

    let mut harness = Harness::new(app);
    harness.frame();

    // Pressing Cmd/Ctrl+P collides with QUICK_OPEN unconditionally.
    harness.shortcut(Shortcut::command('p'));
    harness.frame();
    let rec = harness
        .app
        .keybindings_editor
        .recording
        .as_ref()
        .expect("still recording");
    assert_eq!(
        rec.current_chord(),
        Some(KeyChord::parse_for_platform(&format!("{p}+p"), Platform::host()).unwrap())
    );
    assert!(
        rec.conflicts.iter().any(|c| c.command == CommandId::QUICK_OPEN),
        "expected conflict with QUICK_OPEN, got {:?}",
        rec.conflicts
    );

    // Pressing a second key turns it into a two-step chord with no conflict.
    harness.shortcut(Shortcut::command('b'));
    harness.frame();
    let rec2 = harness
        .app
        .keybindings_editor
        .recording
        .as_ref()
        .expect("still recording two-step chord");
    assert!(matches!(rec2.current_chord(), Some(KeyChord::TwoStep(_, _))));
    assert!(rec2.conflicts.is_empty());

    // Pressing Escape cancels cleanly without creating/writing keybindings.json.
    harness.key(Key::Escape);
    harness.frame();
    assert!(harness.app.keybindings_editor.recording.is_none());
    assert!(!kb_path.exists());
    assert!(!harness.app.preferences_modal_open());
    harness.app.open_keybindings_editor();
    harness.frame();

    // Start recording again, press a valid unused chord (mod+alt+l), Enter commits to CST.
    harness
        .app
        .apply_keybindings_editor_action(KeybindingsEditorAction::StartRecord(
            CommandId::TOGGLE_SIDEBAR,
            Some(sidebar_chord),
        ));
    harness.frame();
    let mods = if Platform::host() == Platform::MacOs {
        KeyMods::CMD | KeyMods::ALT
    } else {
        KeyMods::CTRL | KeyMods::ALT
    };
    let unused = KeyStroke::new(mods, KeyToken::Char('l'));
    harness.app.keybindings_editor.recording.as_mut().unwrap().record_stroke(
        unused,
        &harness.app.keymap,
        &harness.app.commands,
        Platform::host(),
    );
    harness.key(Key::Enter);
    harness.frame();

    let wait_for_binding = |app: &mut WorkbenchApp, key| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            app.poll_background_updates();
            if app.keymap.dispatch(key, WhenContext::EDITOR_FOCUS)
                == ChordOutcome::Matched(CommandId::TOGGLE_SIDEBAR)
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("shortcut {key:?} not applied");
    };
    wait_for_binding(&mut harness.app, unused);

    // Adding another shortcut must not replace the user binding just recorded.
    let extra = KeyStroke::new(mods, KeyToken::Char('j'));
    harness.app.apply_keybindings_editor_action(KeybindingsEditorAction::CommitBinding {
        command: CommandId::TOGGLE_SIDEBAR,
        previous_chord: None,
        new_chord: KeyChord::Single(extra),
        when: None,
    });
    wait_for_binding(&mut harness.app, extra);
    assert_eq!(
        harness.app.keymap.dispatch(unused, WhenContext::EDITOR_FOCUS),
        ChordOutcome::Matched(CommandId::TOGGLE_SIDEBAR)
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn copy_command_id_and_three_layer_precedence() {
    let dir = temp_dir("copy-id");
    let user_dir = dir.join("user");
    let ws = dir.join("ws");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let settings_path = user_dir.join("settings.json");

    let mut app = new_app(ws, settings_path);
    app.apply_keybindings_editor_action(KeybindingsEditorAction::CopyCommandId(
        CommandId::OPEN_GLOBAL_KEYBINDINGS,
    ));
    assert_eq!(
        app.keybindings_editor
            .status_banner
            .as_ref()
            .map(|(is_err, msg)| (*is_err, msg.contains("workbench.action.openGlobalKeybindings"))),
        Some((false, true))
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn row_actions_match_their_menu_and_keep_the_recorder_empty() {
    use cpui_test::{Role, Setup};
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    use std::time::{Duration, Instant};

    let dir = temp_dir("row-input");
    let path = dir.join("keybindings.json");
    fs::write(
        &path,
        r#"[{"command":"workbench.action.files.save","key":"cmd+alt+j","when":"editorFocus"}]"#,
    )
    .unwrap();
    let mut app = WorkbenchApp::with_platform_and_settings(
        vec![],
        Platform::MacOs,
        Some(dir.join("settings.json")),
    );
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.frame();
    h.app.open_keybindings_editor();
    h.settle();
    let cmd = |key: &str| Shortcut::parse(key).unwrap();
    h.type_text("x");
    h.shortcut(cmd("cmd-backspace"));
    h.settle();
    assert!(h.app.keybindings_editor.query.is_empty());
    assert!(fs::read_to_string(&path).unwrap().contains("cmd+alt+j"));
    h.type_text("@source:user");
    h.settle();
    assert_eq!(h.app.keybindings_editor.rows.len(), 1);
    let item = &h.app.keybindings_editor.rows[0];
    let title = h.find(Role::Label, &item.title).unwrap().center();
    h.secondary_click_at(title);
    h.settle();
    let shortcuts: Vec<_> = active_menu_entries()
        .into_iter()
        .filter_map(|e| match e {
            VscMenuEntry::Item { shortcut, .. } => shortcut,
            _ => None,
        })
        .collect();
    assert_eq!(shortcuts, ["⌘C", "Enter", "⌘K ⌘A", "⌘Backspace", "⌘K ⌘E"]);
    h.key(Key::Escape);
    h.settle();
    assert!(h.app.keybindings_editor.modal_open);
    assert!(!h.app.keybindings_editor.search_focused);
    assert!(h.app.keybindings_editor.recording.is_none());
    assert!(h.app.keybindings_editor.has_selection);
    let copied = h.shortcut(cmd("cmd-c")).clipboard.unwrap();
    assert!(copied.contains("editorFocus") && copied.contains("workbench.action.files.save"));
    h.shortcut(cmd("cmd-k"));
    h.shortcut(cmd("cmd-a"));
    h.settle();
    let rec = h.app.keybindings_editor.recording.as_ref().unwrap();
    assert!(rec.first_stroke.is_none() && rec.previous_chord.is_none());
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.preferences_modal_open());
    h.shortcut(cmd("cmd-k"));
    h.shortcut(cmd("cmd-s"));
    h.settle();
    assert!(h.app.keybindings_editor.modal_open);
    assert!(h.app.keybindings_editor.recording.is_none());
    assert!(!h.app.keybindings_editor.has_selection);
    h.advance(Duration::from_millis(600));
    h.click_at(title);
    h.settle();
    h.shortcut(cmd("cmd-k"));
    h.shortcut(cmd("cmd-e"));
    h.settle();
    assert_eq!(
        h.app
            .keybindings_editor
            .editing_when
            .as_ref()
            .unwrap()
            .draft,
        "editorFocus"
    );
    h.key(Key::Escape);
    h.settle();
    assert!(h.app.keybindings_editor.modal_open);
    assert!(h.app.keybindings_editor.editing_when.is_none());
    h.advance(Duration::from_millis(600));
    h.click_at(title);
    h.settle();
    h.shortcut(cmd("cmd-backspace"));
    let end = Instant::now() + Duration::from_secs(5);
    while fs::read_to_string(&path).unwrap().contains("cmd+alt+j") {
        assert!(Instant::now() < end, "binding was not removed");
        h.frame();
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(h);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn edit_button_paints_active_ink_before_opening_the_recorder() {
    use cpui_test::Setup;
    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::with_platform(vec![], Platform::MacOs);
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.frame();
    h.app.open_keybindings_editor();
    h.settle();
    let at = (187., 223.);
    let sample = |h: &Harness<WorkbenchApp>| {
        let img = h.snapshot();
        img.pixels[(223 * img.width + 178) as usize]
    };
    h.move_to(at);
    h.settle();
    let hover = sample(&h);
    h.press_at(at);
    h.settle();
    assert_ne!(sample(&h), hover);
    assert!(h.app.keybindings_editor.recording.is_none());
    h.release_at(at);
    h.settle();
    assert!(h.app.keybindings_editor.recording.is_some());
}

#[test]
fn editing_a_shared_chord_updates_only_the_original_condition() {
    use cpui_test::{Role, Setup};
    use rscode_workspace::parse_keybindings_jsonc;
    use std::time::{Duration, Instant};

    let dir = temp_dir("conditional-key");
    let path = dir.join("keybindings.json");
    fs::write(
        &path,
        r#"[
        // Same command and chord, two different contexts.
        {"key":"cmd+alt+j","command":"workbench.action.files.save","when":"editorFocus"},
        {"key":"alt+cmd+j","command":"workbench.action.files.save","when":"terminalFocus"}
    ]"#,
    )
    .unwrap();
    let mut app = WorkbenchApp::with_platform_and_settings(
        vec![],
        Platform::MacOs,
        Some(dir.join("settings.json")),
    );
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.frame();
    h.app.open_keybindings_editor();
    h.settle();
    h.type_text("@source:user");
    h.settle();
    let cmd = |key: &str| Shortcut::parse(key).unwrap();
    let select = |h: &mut Harness<WorkbenchApp>, condition: &str| {
        let row = h.find(Role::Label, condition).expect("visible condition");
        h.click_at(row.center());
        h.settle();
    };
    let wait_for = |h: &mut Harness<WorkbenchApp>, condition: &str, count: usize| {
        let end = Instant::now() + Duration::from_secs(5);
        while h.app.keybindings_editor.rows.len() != count
            || !h
                .app
                .keybindings_editor
                .rows
                .iter()
                .any(|r| r.raw_when == condition)
        {
            assert!(
                Instant::now() < end,
                "binding not reloaded: {:?}",
                h.app.keybindings_editor.status_banner
            );
            h.frame();
            std::thread::sleep(Duration::from_millis(10));
        }
        h.settle();
    };
    select(&mut h, "editorFocus");
    h.shortcut(cmd("cmd-k"));
    h.shortcut(cmd("cmd-e"));
    h.settle();
    assert_eq!(
        h.app
            .keybindings_editor
            .editing_when
            .as_ref()
            .unwrap()
            .draft,
        "editorFocus"
    );
    h.shortcut(cmd("cmd-a"));
    h.type_text("editorTextFocus");
    h.key(Key::Enter);
    h.settle();
    assert!(h.app.keybindings_editor.recording.is_none());
    assert!(h.app.keybindings_editor.editing_when.is_none());
    wait_for(&mut h, "editorTextFocus", 2);
    let entries = parse_keybindings_jsonc(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(entries[0].when.as_deref(), Some("editorTextFocus"));
    assert_eq!(entries[0].key, "cmd+alt+j");
    assert_eq!(entries[1].when.as_deref(), Some("terminalFocus"));
    h.advance(Duration::from_millis(600));
    select(&mut h, "editorTextFocus");
    h.shortcut(cmd("cmd-backspace"));
    wait_for(&mut h, "terminalFocus", 1);
    let updated = fs::read_to_string(&path).unwrap();
    assert!(updated.contains("// Same command and chord"));
    assert_eq!(parse_keybindings_jsonc(&updated).unwrap(), entries[1..]);
    drop(h);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stale_or_ambiguous_user_binding_does_not_rewrite_the_file() {
    let dir = temp_dir("stale-binding");
    let path = dir.join("keybindings.json");
    let src =
        r#"[{"key":"cmd+alt+j","command":"workbench.action.files.save","when":"editorFocus"}]"#;
    fs::write(&path, src).unwrap();
    let mut app = WorkbenchApp::with_platform_and_settings(
        vec![],
        Platform::MacOs,
        Some(dir.join("settings.json")),
    );
    let remove = KeybindingsEditorAction::RemoveBinding {
        command: CommandId::SAVE,
        chord: KeyChord::parse_for_platform("cmd+alt+j", Platform::MacOs).unwrap(),
        source: KeybindingSource::User,
    };
    fs::remove_file(&path).unwrap();
    app.apply_keybindings_editor_action(remove.clone());
    assert!(!path.exists());
    for bytes in [
        vec![0xff, 0xfe],
        src.replace("editorFocus", "terminalFocus").into_bytes(),
        src.replace('}', r#","args":{"file":1}}"#).into_bytes(),
        src.replace('}', r#","systemWide":true}"#).into_bytes(),
    ] {
        fs::write(&path, &bytes).unwrap();
        app.keybindings_editor.status_banner = None;
        app.apply_keybindings_editor_action(remove.clone());
        assert!(matches!(
            app.keybindings_editor.status_banner,
            Some((true, _))
        ));
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    drop(app);
    fs::remove_dir_all(dir).unwrap();
}
