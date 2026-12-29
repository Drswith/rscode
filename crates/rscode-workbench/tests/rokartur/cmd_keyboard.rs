use super::support::{editor, selection};
use super::{
    CommandId, Desktop, Key, Platform, WorkbenchApp, desktop, fixture, fs, json, key, run, shortcut,
};
use std::time::Duration;

fn bind(h: &mut Desktop, command: &str) {
    h.app
        .apply_user_keybindings_jsonc(Some(json!([{"key":"cmd+k","command":command}]).to_string()));
    h.settle();
}
fn composing() -> Desktop {
    let mut h = editor("");
    run(&mut h, CommandId::TOGGLE_TERMINAL);
    assert!(h.app.terminal_focused);
    bind(&mut h, CommandId::TOGGLE_SIDEBAR.0);
    h.compose("한");
    assert_eq!(h.ctx.input.preedit, "한");
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn terminal_ime_blocks_a_user_binding() {
    let mut h = composing();
    let before = h.app.side_bar_visible;
    shortcut(&mut h, "cmd-k");
    assert!(
        h.app.side_bar_visible == before && h.app.pending_chord_banner.is_none(),
        "[RK-1833] Cmd+K dispatched while terminal preedit was active"
    );
}
#[test]
fn terminal_binding_resumes_after_ime() {
    let mut h = composing();
    h.compose("");
    assert_eq!(h.ctx.input.preedit, "");
    let before = h.app.side_bar_visible;
    shortcut(&mut h, "cmd-k");
    assert_ne!(before, h.app.side_bar_visible);
}
#[test]
#[ignore = "explicit difference suite"]
fn spying_binding_runs_the_unprefixed_command() {
    let mut h = editor("");
    bind(&mut h, "^workbench.action.toggleSidebarVisibility");
    let before = h.app.side_bar_visible;
    shortcut(&mut h, "cmd-k");
    let actual = (
        before != h.app.side_bar_visible,
        h.app.pending_chord_banner.is_some(),
    );
    assert!(
        actual == (true, false),
        "[RK-1834] caret-prefixed binding toggled and waiting {actual:?}"
    );
}
#[test]
fn external_keybindings_edit_reaches_the_next_shortcut() {
    let ws = fixture();
    let file = ws.0.join("keybindings.json");
    let binding = |command: CommandId| json!([{"key":"cmd+k","command":command.0}]).to_string();
    fs::write(&file, binding(CommandId::TOGGLE_SIDEBAR)).unwrap();
    let mut h = desktop(WorkbenchApp::with_platform_and_settings(
        vec![],
        Platform::MacOs,
        Some(ws.0.join("settings.json")),
    ));
    assert_eq!(h.app.keybindings_file_path(), Some(file.clone()));
    let initial = h.app.side_bar_visible;
    shortcut(&mut h, "cmd-k");
    assert_ne!(h.app.side_bar_visible, initial);
    let panel = h.app.panel_visible;
    let rev = h.app.keymap_revision();
    std::thread::sleep(Duration::from_millis(200));
    fs::write(&file, binding(CommandId::TOGGLE_PANEL)).unwrap();
    for _ in 0..15 {
        std::thread::sleep(Duration::from_millis(200));
        h.advance(Duration::from_millis(60));
        h.frame();
        if h.app.keymap_revision() != rev {
            shortcut(&mut h, "cmd-k");
            if h.app.panel_visible != panel {
                break;
            }
        }
    }
    assert!(
        h.app.panel_visible != panel,
        "[RK-1837] external user binding edit did not dispatch the replacement"
    );
}
fn group_start() -> Desktop {
    let mut h = editor("abc");
    key(&mut h, Key::Right);
    shortcut(&mut h, "cmd-k");
    key(&mut h, Key::Right);
    h
}
fn last(h: &Desktop) -> Option<&'static str> {
    h.app.last_command.map(|id| id.0)
}
#[test]
#[ignore = "explicit difference suite"]
fn focus_group_repeats_require_the_same_modifiers() {
    let mut h = editor("abc");
    shortcut(&mut h, "cmd-k");
    let mut commands = Vec::new();
    for k in ["cmd-right", "cmd-up", "cmd-left"] {
        shortcut(&mut h, k);
        commands.push(last(&h));
    }
    assert!(
        commands
            == [
                Some("workbench.action.focusRightGroup"),
                Some("workbench.action.focusAboveGroup"),
                Some("workbench.action.focusLeftGroup")
            ],
        "[RK-1839] focus group repeat dispatched {commands:?}"
    );
    let before = selection(&h);
    key(&mut h, Key::Right);
    assert_eq!(selection(&h).1, before.1 + 1);
}
#[test]
#[ignore = "explicit difference suite"]
fn mouse_down_ends_group_move_repeat() {
    let mut h = group_start();
    let started = last(&h);
    h.press_at((50., 50.));
    h.release_at((50., 50.));
    h.settle();
    let before = selection(&h).1;
    key(&mut h, Key::Left);
    assert!(
        started == Some("workbench.action.moveActiveEditorGroupRight")
            && before > 0
            && selection(&h).1 == before - 1,
        "[RK-1840] mouse repeat start {started:?}, left moved={}",
        selection(&h).1 < before
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn focus_sidebar_reveals_hidden_search_and_focuses_it() {
    let mut h = editor("");
    run(&mut h, CommandId::VIEW_SEARCH);
    assert!(h.app.side_bar_visible);
    run(&mut h, CommandId::TOGGLE_SIDEBAR);
    assert!(!h.app.side_bar_visible);
    run(&mut h, CommandId("workbench.action.focusSideBar"));
    h.type_text("abc");
    h.settle();
    let actual = (h.app.side_bar_visible, h.app.search_view.query.as_str());
    assert!(
        actual == (true, "abc"),
        "[RK-1841] focusSideBar visibility and search text {actual:?}"
    );
}
fn scroll_keys(platform: Platform, keys: [&str; 4], id: &str) {
    let mut h = desktop(WorkbenchApp::with_platform(vec![], platform));
    let source: String = (0..300).map(|line| format!("line {line}\n")).collect();
    h.app.open_memory_buffer("long.txt".into(), &source, false);
    h.settle();
    let height = h
        .app
        .editor_settings_for_lang(rscode_syntax::LanguageId::PlainText)
        .render
        .line_height;
    let page = (h.app.active_tab_view().unwrap().last_rect.h / height).floor() - 2.;
    assert!(page > 1.);
    let mut checks = Vec::new();
    for (k, lines) in keys.into_iter().zip([page, page + 1., page, 0.]) {
        shortcut(&mut h, k);
        checks.push((
            h.app.active_tab_view().unwrap().scroll_y == lines * height,
            selection(&h) == (0, 0),
        ));
    }
    assert!(
        checks == [(true, true); 4],
        "[{id}] page and line scroll, caret checks {checks:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn mac_scroll_keys_leave_the_cursor() {
    scroll_keys(
        Platform::MacOs,
        ["cmd-pagedown", "ctrl-pagedown", "ctrl-pageup", "cmd-pageup"],
        "RK-1842",
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn windows_linux_scroll_keys_leave_the_cursor() {
    scroll_keys(
        Platform::WindowsLinux,
        ["alt-pagedown", "ctrl-down", "ctrl-up", "alt-pageup"],
        "RK-1843",
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn define_keybinding_inserts_the_rule_in_the_user_file() {
    let ws = fixture();
    fs::write(ws.0.join("keybindings.json"), "[\n]").unwrap();
    let mut h = desktop(WorkbenchApp::with_platform_and_settings(
        vec![],
        Platform::MacOs,
        Some(ws.0.join("settings.json")),
    ));
    h.app.open_memory_buffer("other.json".into(), "{}", false);
    h.settle();
    for _ in 0..2 {
        shortcut(&mut h, "cmd-k");
    }
    assert!(h.app.keybindings_editor.recording.is_none());
    run(&mut h, CommandId::OPEN_KEYBINDINGS_JSON);
    assert_eq!(super::text(&h), "[\n]");
    for _ in 0..2 {
        shortcut(&mut h, "cmd-k");
    }
    shortcut(&mut h, "cmd-u");
    key(&mut h, Key::Enter);
    let actual = super::text(&h);
    assert!(
        actual
            == "[{\n    \"key\": \"cmd+u\",\n    \"command\": \"commandId\",\n    \"when\": \"editorTextFocus\"\n}\n]",
        "[RK-1846] recorded JSON rule {actual:?}"
    );
    assert!(h.app.keybindings_editor.recording.is_none());
}

// Use visible commands for the keybinding callbacks. cpui exposes held Shift
// and Command independently of the normal shortcut queue.
fn modifier_editor(binding: &str) -> Desktop {
    let mut h = editor("");
    h.app.apply_user_keybindings_jsonc(Some(
        json!([
            {"key": binding, "command": CommandId::TOGGLE_SIDEBAR.0},
            {"key":"cmd+9", "command":CommandId::TOGGLE_SIDEBAR.0}
        ])
        .to_string(),
    ));
    h.settle();
    let before = h.app.side_bar_visible;
    shortcut(&mut h, "cmd-9");
    assert_ne!(h.app.side_bar_visible, before, "binding control");
    shortcut(&mut h, "cmd-9");
    assert_eq!(h.app.side_bar_visible, before);
    h
}

fn tap_modifier(h: &mut Desktop, shift: bool) -> bool {
    let before = h.app.side_bar_visible;
    h.ctx.input.shift = shift;
    h.ctx.input.command = !shift;
    h.frame();
    h.ctx.input.shift = false;
    h.ctx.input.command = false;
    h.frame();
    h.app.side_bar_visible != before
}

#[test]
#[ignore = "explicit difference suite"]
fn mod_double_taps_dispatch_once() {
    let toggles = ["shift shift", "meta meta"].map(|binding| {
        let mut h = modifier_editor(binding);
        let shift = binding.starts_with("shift");
        [tap_modifier(&mut h, shift), tap_modifier(&mut h, shift)]
    });
    assert!(
        toggles == [[false, true]; 2],
        "[RK-7000] double Shift and Command toggled the sidebar on taps {toggles:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn mod_timeout_separates_300_from_299_ms() {
    let mut h = modifier_editor("shift shift");
    let first = tap_modifier(&mut h, true);
    h.advance(Duration::from_millis(300));
    let second = tap_modifier(&mut h, true);
    h.advance(Duration::from_millis(299));
    let third = tap_modifier(&mut h, true);
    let toggles = [first, second, third];
    assert!(
        toggles == [false, false, true],
        "[RK-7001] Shift at 0, 300 and 599ms dispatched {toggles:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn mod_typing_shifted_letters_does_not_count_as_modifier_taps() {
    let mut h = modifier_editor("shift shift");
    let before = h.app.side_bar_visible;
    for _ in 0..2 {
        h.ctx.input.shift = true;
        h.frame();
        h.ctx.input.text.push('A');
        h.shortcut(cpui::Shortcut::parse("shift-a").unwrap());
        h.ctx.input.shift = false;
        h.frame();
    }
    assert_eq!(super::text(&h), "AA");
    let toggles = [
        before != h.app.side_bar_visible,
        tap_modifier(&mut h, true),
        tap_modifier(&mut h, true),
    ];
    assert!(
        toggles == [false, false, true],
        "[RK-7002] two uppercase letters then two Shift taps toggled {toggles:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn mod_taps_wait_for_composition_to_end() {
    let mut h = modifier_editor("shift shift");
    h.compose("한");
    assert_eq!(h.ctx.input.preedit, "한");
    let composing = [tap_modifier(&mut h, true), tap_modifier(&mut h, true)];
    h.compose("");
    h.advance(Duration::from_millis(300));
    let control = [tap_modifier(&mut h, true), tap_modifier(&mut h, true)];
    assert!(
        composing == [false, false] && control == [false, true],
        "[RK-7003] Shift taps during IME {composing:?}, dispatch control after IME {control:?}"
    );
}
