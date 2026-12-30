//! Settings and layout interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/preferences_modal.rs"]
mod modal_controls;
use cpui::{Key, Rect, Shortcut};
use cpui_test::Role;
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::{PanelLocation, PanelTab, WorkbenchApp};
use rscode_workspace::{
    CommandId, Platform,
    import::{DiscoveryPlatform, DiscoveryRoots, ImportTargets},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use support::{Desktop, Fixture, center, desktop, fixture, label, shortcut, wait_for};
struct Offline;
impl HttpTransport for Offline {
    fn get_bytes(&self, _: &str) -> Result<Vec<u8>, VsixError> {
        Err(VsixError::Transport("offline".into()))
    }
}
fn advance(h: &mut Desktop, ms: u64) {
    h.advance(Duration::from_millis(ms));
    frame(h);
}
fn frame(h: &mut Desktop) {
    h.frame();
    h.settle();
}
fn click(h: &mut Desktop, r: Rect) {
    h.click_at(center(r));
    h.settle();
}
fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    frame(h);
}
fn names(h: &Desktop, area: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}
fn status(h: &Desktop) -> Vec<String> {
    names(h, h.app.last_layout.status_bar_rect.unwrap())
}
fn seen(h: &Desktop, text: &str) -> bool {
    h.all(Role::Label)
        .into_iter()
        .any(|e| e.name().is_some_and(|s| s.contains(text)))
}
fn make(user: &str) -> Fixture {
    let f = fixture();
    for name in ["User", "workspace", "extensions"] {
        fs::create_dir(f.0.join(name)).unwrap();
    }
    fs::write(f.0.join("workspace/a.txt"), "a\n").unwrap();
    fs::write(f.0.join("User/settings.json"), user).unwrap();
    f
}
fn window(f: &Fixture, platform: Platform) -> Desktop {
    let mut a = WorkbenchApp::with_options(
        vec![f.0.join("workspace")],
        platform,
        Some(f.0.join("User/settings.json")),
        Some(f.0.join("session.jsonc")),
        false,
    );
    a.timeline_state
        .local_history_mut()
        .set_history_root(f.0.join("History"));
    a.set_extensions_dir(f.0.join("extensions"));
    a.set_extensions_transport(Arc::new(Offline));
    a.set_import_discovery_roots(DiscoveryRoots::for_testing(
        f.0.join("home"),
        None,
        None,
        DiscoveryPlatform::MacOs,
    ));
    a.set_import_transport(Arc::new(Offline));
    let user = f.0.join("User");
    a.set_import_target_paths(ImportTargets {
        settings_path: Some(user.join("settings.json")),
        keybindings_path: Some(user.join("keybindings.json")),
        snippets_dir: Some(user.join("snippets")),
        extensions_registry_dir: Some(f.0.join("extensions")),
        argv_path: Some(f.0.join("argv.json")),
        existing_recents: vec![],
    });
    let mut h = desktop(a);
    h.resize(1540, 900);
    frame(&mut h);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    h
}
fn file(f: &Fixture) -> Desktop {
    let mut h = window(f, Platform::MacOs);
    assert!(h.app.open_file(Path::new("a.txt"), false));
    frame(&mut h);
    h
}
fn ext(f: &Fixture, id: &str, contributes: Value) -> PathBuf {
    let (publisher, name) = id.split_once('.').unwrap();
    let dir = f.0.join("extensions").join(id).join("extension");
    fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"name":name,"publisher":publisher,"version":"1.0.0","engines":{"vscode":"*"},"contributes":contributes});
    fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
    dir
}
fn refresh(h: &mut Desktop) {
    h.app.refresh_installed_extensions();
    wait_for(h, |a| {
        !a.extensions.installed.is_empty() || a.extensions.error_message.is_some()
    });
    assert!(h.app.extensions.error_message.is_none());
    frame(h);
}
fn abyss(f: &Fixture, h: &mut Desktop) {
    let dir = ext(
        f,
        "vscode.theme-abyss",
        json!({"themes":[{"id":"Abyss","label":"Abyss","uiTheme":"vs-dark","path":"./theme.json"}]}),
    );
    fs::write(dir.join("theme.json"),json!({"name":"Abyss","type":"dark","colors":{"editor.background":"#000c18"},"tokenColors":[]}).to_string()).unwrap();
    refresh(h);
}
fn pixels(h: &mut Desktop, color: u32) -> bool {
    let a = h.app.last_layout.editor_rect;
    let shot = h.snapshot();
    let mut hits = 0;
    for y in a.y as usize..a.bottom() as usize {
        let x = y * shot.width as usize;
        hits += shot.pixels[(x + a.x as usize)..(x + a.right() as usize)]
            .iter()
            .filter(|p| *p & 0xffffff == color)
            .count();
    }
    hits as f32 > a.w * a.h * 0.5
}
fn reload(f: &Fixture, h: &mut Desktop, raw: &str) {
    let path = f.0.join("User/settings.json");
    fs::write(&path, raw).unwrap();
    let rev = h.app.settings_revision();
    h.app
        .attach_settings_watcher(Some(path), Some(f.0.join("workspace")));
    wait_for(h, |a| a.settings_revision() != rev);
    frame(h);
}

#[test]
#[ignore = "explicit difference suite"]
fn clicking_the_markdown_shortcut_source_opens_the_matching_extension() {
    let f = make("{}");
    let mut h = file(&f);
    let id = "vscode.markdown-language-features";
    ext(
        &f,
        id,
        json!({"commands":[{"command":"markdown.showPreviewToSide","title":"Open Preview to the Side"}],"keybindings":[{"key":"ctrl+k v","mac":"cmd+k v","command":"markdown.showPreviewToSide"}]}),
    );
    refresh(&mut h);
    keyboard_table(&mut h, "@source:extension");
    let rows = &h.app.keybindings_editor.rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].command.0, "markdown.showPreviewToSide");
    let area = modal_controls::preferences_rect(&h);
    let cmd = label(&h, area, "Markdown: Open Preview to the Side");
    let source = label(&h, area, "Extension");
    assert!((center(cmd).1 - center(source).1).abs() < 3.);
    click(&mut h, source);
    advance(&mut h, 250);
    assert!(
        h.app
            .extensions
            .detail_tabs
            .values()
            .any(|detail| detail.id.to_string() == id)
            && seen(&h, "Feature Contributions"),
        "[RK-10008] clicking the Extension source of Open Preview to the Side must open the Markdown Language Features editor"
    );
}
fn open_keys(contents: &str) -> (Fixture, Desktop) {
    let f = make("{}");
    let p = f.0.join("User/keybindings.json");
    fs::write(&p, contents).unwrap();
    let mut h = file(&f);
    run(&mut h, CommandId::OPEN_KEYBINDINGS_JSON);
    advance(&mut h, 500);
    let buffer = &h.app.active_buffer_entry().unwrap().buffer;
    assert_eq!(buffer.path(), Some(p.as_path()));
    assert_eq!(buffer.text(), contents);
    modal_controls::dock_preferences_json(&mut h);
    label(&h, h.app.last_layout.editor_rect, "keybindings.json");
    (f, h)
}
fn show_key_hover(h: &mut Desktop, line: u32, col: u32) -> bool {
    h.app.goto_line_in_active_tab(line, Some(col));
    frame(h);
    let caret = support::caret(h);
    h.move_to(center(caret));
    frame(h);
    run(h, CommandId::SHOW_HOVER);
    advance(h, 500);
    let found = seen(
        h,
        "You won't be able to produce this key combination under your current keyboard layout.",
    );
    h.key(Key::Escape);
    frame(h);
    found
}
#[test]
#[ignore = "explicit difference suite"]
fn show_hover_explains_the_unknown_key_under_the_caret() {
    let (_f, mut h) = open_keys(r#"[{ "key": "cmd+nokey" }]"#);
    let shown = show_key_hover(&mut h, 1, 13);
    assert!(status(&h).contains(&"Ln 1, Col 13".to_owned()));
    assert!(
        shown,
        "[RK-10009] Show Hover at column 13 inside cmd+nokey must explain that the combination cannot be produced"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn valid_shortcuts_stay_unmarked_while_an_untypable_key_shows_the_error() {
    let document = "[\n { \"key\": \"ctrl+k ctrl+;\", \"command\": \"a\" },\n { \"key\": \"shift+ctrl+p\", \"command\": \"b\" },\n { \"key\": \"ctrl+abnt_c1\", \"command\": \"c\" }\n]";
    let (_f, mut h) = open_keys(document);
    let shown = [2, 3, 4].map(|line| show_key_hover(&mut h, line, 14));
    assert!(
        shown == [false, false, true],
        "[RK-10010] the US layout should flag ctrl+abnt_c1 without flagging ctrl+k ctrl+; or shift+ctrl+p"
    );
}

// Use measured character boundaries, including the leading tab, to inspect
// the diagnostic band below each key. The neutral control is the valid key.
fn key_decoration(h: &mut Desktop, line: u32, start: u32, end: u32) -> (usize, usize) {
    let mut at = |column| {
        h.app.goto_line_in_active_tab(line, Some(column + 1));
        frame(h);
        support::caret(h)
    };
    let a = at(start);
    let b = at(end);
    assert!(a.x < b.x && a.y == b.y);
    let shot = h.snapshot();
    let mut red = 0;
    let mut blue = 0;
    for x in a.x as usize..b.x as usize {
        let mut error = false;
        let mut info = false;
        for y in (a.bottom() as usize - 5)..a.bottom() as usize {
            let p = shot.pixels[y * shot.width as usize + x];
            let (r, g, b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255);
            error |= r > g + 65 && r > b + 65;
            info |= b > r + 85 && b > g + 35;
        }
        red += usize::from(error);
        blue += usize::from(info);
    }
    (red, blue)
}
#[test]
#[ignore = "explicit difference suite"]
fn keybinding_array_marks_the_two_key_strings_in_their_own_columns() {
    let lines = [
        "[",
        "\t{ \"key\": \"ctrl+abnt_c1\", \"command\": \"a\" },",
        "\t{ \"key\": \"ctrl+k\", \"command\": \"b\" },",
        "\t{ \"command\": \"c\", \"key\": \"cmd+oem_1\" }",
        "]",
    ];
    let (_f, mut h) = open_keys(&lines.join("\n"));
    let bad = key_decoration(&mut h, 2, 10, 24);
    let good = key_decoration(&mut h, 3, 10, 18);
    let info = key_decoration(&mut h, 4, 26, 37);
    assert!(
        bad.0 > good.0 && bad.0 > bad.1 && info.1 > good.1 && info.1 > info.0,
        "[RK-10013] keybindings.json should mark ctrl+abnt_c1 as an error and cmd+oem_1 as information at their respective key strings"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_second_command_tap_must_still_release_the_terminal_link_modifier() {
    use rscode_workbench::terminal_panel::{TERMINAL_PAD_X, TERMINAL_PAD_Y};
    let f = make("{}");
    fs::write(
        f.0.join("User/keybindings.json"),
        r#"[{"key":"meta meta","command":"workbench.action.files.save"}]"#,
    )
    .unwrap();
    let mut h = file(&f);
    run(&mut h, CommandId::TOGGLE_TERMINAL);
    let term = h.app.active_terminal_mut().unwrap();
    assert!(term.child_pid().is_none());
    term.clear();
    term.feed_output(b"\x1b[?25l./a.txt:1:1");
    let cols = term.cols;
    frame(&mut h);
    let pane = h.app.terminal_pane_snapshot(0).unwrap();
    let x = pane.last_rect.x + TERMINAL_PAD_X;
    let y = pane.last_rect.y + TERMINAL_PAD_Y;
    let cw = ((pane.last_rect.w - 2. * TERMINAL_PAD_X) / f32::from(cols)).floor();
    let height = pane.line_height;
    h.move_to((x + 3. * cw, y + height / 2.));
    frame(&mut h);
    let capture = |h: &Desktop| {
        let s = h.snapshot();
        (y as usize..(y + height) as usize)
            .flat_map(|row| {
                let at = row * s.width as usize + x as usize;
                s.pixels[at..at + (cw * 11.) as usize].iter().copied()
            })
            .collect::<Vec<_>>()
    };
    let normal = capture(&h);
    assert!(normal.iter().any(|p| *p != normal[0]));
    let mut held = |down| {
        h.hold_command(down);
        frame(&mut h);
        capture(&h)
    };
    let _first = held(true);
    let released = held(false);
    let pressed = held(true);
    let final_state = held(false);
    assert!(
        released == normal && pressed != normal && final_state == normal,
        "[RK-10014] on the second Command tap the terminal link should highlight while held and return to its original pixels on release"
    );
}

fn cursor_source() -> Fixture {
    let f = make("{}");
    let source = f.0.join("home/Library/Application Support/Cursor/User");
    fs::create_dir_all(&source).unwrap();
    fs::write(source.join("settings.json"), r#"{"editor.fontSize":17}"#).unwrap();
    fs::write(
        source.join("keybindings.json"),
        r#"[{"key":"cmd+alt+7","command":"workbench.action.files.save"}]"#,
    )
    .unwrap();
    f
}
fn scan(h: &mut Desktop) {
    run(h, CommandId::IMPORT_SETTINGS_FROM_EXTERNAL_EDITOR);
    wait_for(h, |a| {
        a.settings_import.step
            == rscode_workbench::settings_import::SettingsImportStep::SelectSource
    });
    frame(h);
}
fn pick(h: &mut Desktop, name: &str) {
    let r = label(h, h.app.quick_input_rect().unwrap(), name);
    click(h, r);
    frame(h);
}

fn keyboard_table(h: &mut Desktop, filter: &str) {
    shortcut(h, "cmd-k");
    shortcut(h, "cmd-s");
    assert!(h.app.keybindings_editor.modal_open);
    h.type_text(filter);
    advance(h, 500);
}
fn dirty(h: &Desktop) -> bool {
    names(h, h.app.last_layout.editor_rect).contains(&support::icon("circle-filled"))
}
#[test]
fn accepting_cursor_import_changes_editor_size_and_activates_the_shortcut() {
    let f = cursor_source();
    let mut h = file(&f);
    let old = support::caret(&h).h;
    scan(&mut h);
    pick(&mut h, "Cursor");
    let area = h.app.quick_input_rect().unwrap();
    for asset in [
        "[x] Settings (settings.json)",
        "[x] Keyboard Shortcuts (keybindings.json)",
    ] {
        label(&h, area, asset);
    }
    pick(&mut h, "Import Selected from Cursor");
    wait_for(&mut h, |a| a.last_import_report().is_some());
    frame(&mut h);
    assert!(seen(&h, "Imported from Cursor"));
    assert_eq!(h.app.resolved_settings().user_raw()["editor.fontSize"], 17);
    assert!(support::caret(&h).h > old);
    h.type_text("edit");
    frame(&mut h);
    assert!(dirty(&h));
    shortcut(&mut h, "cmd-alt-7");
    assert!(!dirty(&h));
    assert_eq!(
        fs::read_to_string(f.0.join("workspace/a.txt")).unwrap(),
        "edita\n"
    );
    keyboard_table(&mut h, "@source:user");
    assert!(seen(&h, "File: Save") && seen(&h, "User"));
}
#[test]
fn closing_a_newer_picker_does_not_resurrect_the_import_preview() {
    let f = cursor_source();
    let mut h = file(&f);
    h.app.open_settings_import_wizard();
    assert_eq!(
        h.app.settings_import.step,
        rscode_workbench::settings_import::SettingsImportStep::Scanning
    );
    h.app.open_quick_input(
        rscode_workbench::quick_input::QuickInputMode::Files,
        String::new(),
    );
    frame(&mut h);
    label(&h, h.app.quick_input_rect().unwrap(), "a.txt");
    h.key(Key::Escape);
    frame(&mut h);
    wait_for(&mut h, |a| {
        a.settings_import.step
            == rscode_workbench::settings_import::SettingsImportStep::SelectSource
    });
    frame(&mut h);
    assert!(h.app.quick_input_rect().is_none() && !seen(&h, "Detected Editors"));
    scan(&mut h);
    label(&h, h.app.quick_input_rect().unwrap(), "Cursor");
}
#[test]
#[ignore = "explicit difference suite"]
fn opening_json_from_the_language_filter_places_the_caret_inside_a_new_block() {
    let f = make("{}");
    let settings = f.0.join("User/settings.json");
    fs::remove_file(&settings).unwrap();
    let mut h = file(&f);
    run(&mut h, CommandId::OPEN_SETTINGS);
    h.type_text("@lang:json");
    advance(&mut h, 500);
    assert!(seen(&h, "[json] "));
    h.click(Role::Label, &support::icon("go-to-file"));
    frame(&mut h);
    wait_for(&mut h, |a| {
        a.active_buffer_entry()
            .is_some_and(|b| b.buffer.path() == Some(settings.as_path()))
    });
    label(&h, modal_controls::preferences_rect(&h), "settings.json");
    let position = status(&h);
    shortcut(&mut h, "cmd-a");
    let text = h
        .shortcut(Shortcut::parse("cmd-c").unwrap())
        .clipboard
        .unwrap();
    assert!(
        text.trim_end() == "{\n    \"[json]\": {\n        \n    }\n}"
            && position.contains(&"Ln 3, Col 9".to_owned()),
        "[RK-10003] opening JSON for the json language should reveal its new block at line 3, column 9"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn reopen_with_lists_split_settings_before_the_text_editor() {
    let f = make(r#"{"workbench.settings.useSplitJSON":true}"#);
    let mut h = file(&f);
    // Keep the isolated User/settings.json inside the workspace so the
    // ordinary tab action can enumerate its available editors.
    h.app
        .open_cli_targets(&[f.0.clone().into_os_string()], None);
    frame(&mut h);
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    modal_controls::dock_preferences_json(&mut h);
    let tab = label(&h, h.app.last_layout.editor_rect, "settings.json");
    h.secondary_click_at(center(tab));
    frame(&mut h);
    let popup = rscode_workbench::vsc_ui::floating_menu::active_menu_rect().unwrap();
    let reopen = label(&h, popup, "Reopen Editor With...");
    click(&mut h, reopen);
    let picker = h.app.quick_input_rect().unwrap();
    let text = label(&h, picker, "Text Editor");
    let split = h.all(Role::Label).into_iter().any(|e| {
        e.name().is_some_and(|s| s.contains("Settings"))
            && picker.contains(e.center().0, e.center().1)
            && e.center().1 < text.y
    });
    assert!(
        split,
        "[RK-10004] Reopen Editor With for settings.json should list the split settings editor before Text Editor"
    );
}

fn side(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}
fn arranged(f: &Fixture) -> Desktop {
    fs::write(f.0.join("workspace/b.txt"), "b\n").unwrap();
    let mut h = window(f, Platform::MacOs);
    wait_for(&mut h, |a| {
        a.workspace_index.as_ref().unwrap().file_count() >= 2
    });
    h.secondary_click_at(center(label(&h, side(&h), "a.txt")));
    h.settle();
    h.key(Key::Escape);
    h.leave();
    frame(&mut h);
    h.app.panel_tab = PanelTab::Output;
    h.app.panel_location = PanelLocation::Right;
    h.app.side_bar_width = 280.;
    h.app.auxiliary_bar_width = 300.;
    // The auxiliary bar owns the outer margin. This slot includes one sash.
    h.app.panel_width = 320. + 4.;
    h.app.auxiliary_bar_visible = true;
    h.app.panel_visible = true;
    frame(&mut h);
    h
}
fn rects(h: &Desktop) -> [Rect; 4] {
    let a = h.app.last_layout;
    [
        side(h),
        a.editor_rect,
        a.panel_rect.unwrap(),
        a.secondary_side_bar_rect.unwrap(),
    ]
}
fn row_backgrounds(h: &Desktop) -> [u32; 2] {
    let shot = h.snapshot();
    ["a.txt", "b.txt"].map(|name| {
        let y = center(label(h, side(h), name)).1 as usize;
        shot.pixels[y * shot.width as usize + (side(h).right() - 48.) as usize] & 0xffffff
    })
}

#[test]
fn arranging_three_parts_keeps_keyboard_focus_on_explorer() {
    let f = make("{}");
    let mut h = arranged(&f);
    let [primary, editor, panel, other] = rects(&h);
    assert_eq!(primary.w, 280.);
    assert_eq!(panel.w, 320.);
    assert!(primary.right() <= editor.x && editor.right() <= panel.x && panel.right() <= other.x);
    let before = row_backgrounds(&h);
    assert_ne!(before[0], before[1]);
    shortcut(&mut h, "b");
    assert_eq!(row_backgrounds(&h), [before[1], before[0]]);
}
#[test]
#[ignore = "explicit difference suite"]
fn reopening_an_arranged_workspace_restores_the_right_hand_panel() {
    let f = make("{}");
    let h = arranged(&f);
    let before = rects(&h);
    assert!(before[1].right() <= before[2].x);
    h.app.save_session_now().unwrap();
    drop(h);
    let h = window(&f, Platform::MacOs);
    assert!(
        rects(&h) == before,
        "[RK-10000] the reopened workspace must retain all four visible bounds, including the right-hand Output panel"
    );
}
fn style_change(key: &str, value: &str) -> (Fixture, Desktop) {
    let user = r#"{"window.controlsStyle":"hidden","window.dialogStyle":"custom"}"#;
    let f = make(user);
    let mut h = window(&f, Platform::WindowsLinux);
    assert!(!seen(&h, "Restart"));
    let mut contents: Value = serde_json::from_str(user).unwrap();
    contents[key] = json!(value);
    reload(&f, &mut h, &contents.to_string());
    assert_eq!(h.app.resolved_settings().user_raw()[key], value);
    (f, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn changing_title_bar_style_prompts_before_restart() {
    let (_f, h) = style_change("window.titleBarStyle", "native");
    assert!(
        seen(&h, "Restart") || seen(&h, "Relaunch"),
        "[RK-10001] switching the title bar to native must ask to restart before changing the controls"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn changing_hidden_caption_controls_prompts_before_restart() {
    let (_f, h) = style_change("window.controlsStyle", "custom");
    assert!(
        seen(&h, "Restart") || seen(&h, "Relaunch"),
        "[RK-10002] switching window controls from hidden to custom must ask to restart"
    );
}

const ABYSS: u32 = 0x000c18;
const CUSTOM: u32 = 0x123456;
#[test]
fn settings_file_changes_update_live_indentation_and_abyss_pixels() {
    let f = make(r#"{"editor.detectIndentation":false}"#);
    let mut h = file(&f);
    abyss(&f, &mut h);
    assert!(!pixels(&mut h, ABYSS));
    assert!(status(&h).contains(&"Spaces: 4".to_owned()));
    let edited =
        r#"{"editor.detectIndentation":false,"editor.tabSize":2,"workbench.colorTheme":"Abyss"}"#;
    reload(&f, &mut h, edited);
    assert!(status(&h).contains(&"Spaces: 2".to_owned()));
    assert_eq!(h.app.active_theme().label, "Abyss");
    assert!(pixels(&mut h, ABYSS));
    assert_eq!(
        fs::read_to_string(f.0.join("User/settings.json")).unwrap(),
        edited
    );
    reload(
        &f,
        &mut h,
        r##"{"workbench.colorTheme":"Abyss","workbench.iconTheme":"vs-seti","workbench.colorCustomizations":{"[Abyss]":{"editor.background":"#123456"}}}"##,
    );
    assert!(pixels(&mut h, CUSTOM));
    reload(
        &f,
        &mut h,
        r#"{"workbench.colorTheme":"Abyss","workbench.iconTheme":null}"#,
    );
    assert!(pixels(&mut h, ABYSS));
}
#[test]
#[ignore = "explicit difference suite"]
fn installing_the_configured_abyss_theme_should_repaint_without_a_manual_preview() {
    let f = make(r#"{"workbench.colorTheme":"Abyss","workbench.iconTheme":"vs-seti"}"#);
    let mut h = file(&f);
    assert_eq!(
        h.app.resolved_settings().user_raw()["workbench.colorTheme"],
        "Abyss"
    );
    assert_eq!(h.app.active_theme().label, "Dark 2026");
    assert!(!pixels(&mut h, ABYSS));
    abyss(&f, &mut h);
    assert!(h.app.theme_registry().get("Abyss").is_some());
    assert!(
        pixels(&mut h, ABYSS) && h.app.active_theme().label == "Abyss",
        "[RK-10005] installing the already configured Abyss theme should immediately paint the active editor with #000c18"
    );
}
fn icon_package(f: &Fixture, h: &mut Desktop) {
    let dir = ext(
        f,
        "test.icons",
        json!({"iconThemes":[{"id":"Default","label":"None","path":"./icons.json"}]}),
    );
    fs::write(
        dir.join("icons.json"),
        r#"{"iconDefinitions":{"x":{"iconPath":"./text.svg"}},"fileExtensions":{"txt":"x"}}"#,
    )
    .unwrap();
    fs::write(dir.join("text.svg"),r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 2 L22 20 L2 20 Z" fill="#5A67D8"/></svg>"##).unwrap();
    refresh(h);
    assert_eq!(
        h.app
            .extensions
            .hot_reload
            .find_icon_theme("test.icons.default")
            .unwrap()
            .label,
        "None"
    );
    let catalog = rscode_workspace::nls::NlsCatalog::from_contents(
        "nb",
        [(
            "vs/workbench/contrib/themes/browser/themes.contribution",
            [
                ("fileIconThemeCategory", "filikoner"),
                ("noIconThemeLabel", "Ingen"),
                ("noIconThemeDesc", "Deaktiver filikoner"),
                ("manage extension", "Administrer utvidelse"),
                ("defaultProductIconThemeLabel", "Standard"),
            ],
        )],
    );
    h.app.set_nls_catalog(Arc::new(catalog));
    frame(h);
}
fn open_icon_command(h: &mut Desktop, prefix: &str) {
    h.app
        .execute_menubar_action(None, rscode_workbench::MenubarAction::FileIconTheme);
    frame(h);
    let palette = h.app.quick_input_rect().unwrap();
    let row = label(h, palette, prefix);
    click(h, row);
    advance(h, 500);
}
#[test]
#[ignore = "explicit difference suite"]
fn file_icon_picker_keeps_the_package_label_beside_translated_none() {
    let f = make("{}");
    let mut h = file(&f);
    icon_package(&f, &mut h);
    open_icon_command(&mut h, "Preferences: File ");
    let shown = h
        .app
        .quick_input_rect()
        .map(|r| names(&h, r))
        .unwrap_or_default();
    assert!(
        [
            "filikoner",
            "Ingen",
            "Deaktiver filikoner",
            "None",
            "Default"
        ]
        .iter()
        .all(|s| shown.iter().any(|l| l == s)),
        "[RK-10006] File Icon Theme should show Ingen and the contributed None label with its Default settings ID"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn product_icon_picker_translates_the_default_entry() {
    let f = make("{}");
    let mut h = file(&f);
    icon_package(&f, &mut h);
    open_icon_command(&mut h, "Preferences: Product ");
    assert!(
        h.app
            .quick_input_rect()
            .is_some_and(|r| names(&h, r).iter().any(|s| s == "Standard")),
        "[RK-10007] Product Icon Theme should show the localized default entry Standard"
    );
}

fn file_icon_on_explorer_row(h: &Desktop) -> bool {
    let row = label(h, side(h), "a.txt");
    h.all(Role::Label).into_iter().any(|e| {
        let (x, y) = e.center();
        let glyph = e
            .name()
            .and_then(|s| s.chars().next())
            .is_some_and(|c| ('\u{e000}'..='\u{f8ff}').contains(&c));
        glyph && (y - center(row).1).abs() < 3. && x < row.x && x > row.x - 26.
    })
}
#[test]
#[ignore = "explicit difference suite"]
fn disabling_the_seti_file_icons_removes_the_explorer_glyph() {
    let f = make("{}");
    let mut h = file(&f);
    abyss(&f, &mut h);
    reload(
        &f,
        &mut h,
        r##"{"workbench.colorTheme":"Abyss","workbench.iconTheme":"vs-seti","workbench.colorCustomizations":{"[Abyss]":{"editor.background":"#123456"}}}"##,
    );
    assert!(pixels(&mut h, CUSTOM));
    assert!(file_icon_on_explorer_row(&h));
    reload(
        &f,
        &mut h,
        r#"{"workbench.colorTheme":"Abyss","workbench.iconTheme":null}"#,
    );
    assert!(pixels(&mut h, ABYSS));
    assert!(
        !file_icon_on_explorer_row(&h),
        "[RK-10015] setting workbench.iconTheme to null should remove the visible Seti glyph from the a.txt Explorer row"
    );
}

fn source_packages(f: &Fixture, ids: &[&str]) -> PathBuf {
    let root = f.0.join("home/.vscode/extensions");
    fs::create_dir_all(&root).unwrap();
    let profile = f.0.join("home/Library/Application Support/Code/User");
    fs::create_dir_all(&profile).unwrap();
    fs::write(profile.join("settings.json"), "{}").unwrap();
    let listing:Vec<_>=ids.iter().map(|id|json!({"identifier":{"id":id},"version":"1.0.0","relativeLocation":format!("{id}-1.0.0")})).collect();
    fs::write(root.join("extensions.json"), json!(listing).to_string()).unwrap();
    root
}
fn import_extensions(f: &Fixture) -> Desktop {
    let mut h = file(f);
    scan(&mut h);
    pick(&mut h, "VS Code");
    label(
        &h,
        h.app.quick_input_rect().unwrap(),
        "[x] Extensions, Themes, Icons & Language Packs",
    );
    pick(&mut h, "Import Selected from VS Code");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while h.app.last_import_report().is_none() && !seen(&h, "Do you trust publishers") {
        assert!(
            std::time::Instant::now() < deadline,
            "import did not reach a prompt or finish"
        );
        std::thread::yield_now();
        frame(&mut h);
    }
    frame(&mut h);
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn the_import_notification_names_the_extension_missing_from_both_sources() {
    let f = make("{}");
    let root = source_packages(&f, &["alpha.one", "beta.two"]);
    let alpha = root.join("alpha.one-1.0.0");
    fs::create_dir(&alpha).unwrap();
    fs::write(
        alpha.join("package.json"),
        r#"{"name":"one","publisher":"alpha","version":"1.0.0"}"#,
    )
    .unwrap();
    let h = import_extensions(&f);
    let report = h.app.last_import_report().unwrap();
    assert_eq!(report.extension_candidates.len(), 2);
    assert!(
        report
            .extensions
            .details
            .iter()
            .any(|s| s.contains("beta.two") && s.contains("not available"))
    );
    assert!(
        seen(&h, "Extensions from VS Code that were not installed") && seen(&h, "beta.two"),
        "[RK-10011] an import notification should name beta.two when it is unavailable from the registry and the local source"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_import_of_two_extension_publishers_prompts_once_for_trust() {
    let f = make("{}");
    let root = source_packages(&f, &["redhat.vscode-yaml", "beta.vscode-yaml"]);
    for (publisher, display) in [("redhat", "Red Hat"), ("beta", "Beta")] {
        let ext = root.join(format!("{publisher}.vscode-yaml-1.0.0"));
        fs::create_dir(&ext).unwrap();
        let package = json!({"name":"vscode-yaml","version":"1.0.0","publisher":publisher,"publisherDisplayName":display,"engines":{"vscode":"*"},"contributes":{"languages":[{"id":"yaml","extensions":[".yaml"]}]}});
        fs::write(ext.join("package.json"), package.to_string()).unwrap();
    }
    let h = import_extensions(&f);
    if let Some(report) = h.app.last_import_report() {
        assert_eq!(report.extension_candidates.len(), 2);
    }
    let messages = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| {
            e.name()
                .is_some_and(|s| s.contains("Do you trust publishers"))
        })
        .count();
    assert!(
        messages == 1 && seen(&h, "Red Hat") && seen(&h, "Beta"),
        "[RK-10012] importing Red Hat and Beta extensions should ask for publisher trust once"
    );
}
