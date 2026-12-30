//! Preference and Quick Input interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/preferences_modal.rs"]
mod modal_controls;
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform, WhenContext};
use std::{fs, path::Path, time::Duration};
use support::{
    Desktop, Fixture, caret, center, desktop, fixture, icon, label, selection, shortcut, wait_for,
};

fn setup(settings: &str, n: usize, platform: Platform) -> (Fixture, Desktop) {
    let f = fixture();
    let root = f.0.join("repo");
    fs::create_dir_all(root.join("folder")).unwrap();
    fs::create_dir(f.0.join("User")).unwrap();
    let file = f.0.join("User/settings.json");
    fs::write(&file, settings).unwrap();
    fs::write(root.join("a.txt"), "the cat\nthe dog").unwrap();
    fs::write(root.join("folder/main.rs"), "fn main() {}").unwrap();
    for i in 0..n {
        fs::write(root.join(format!("item{i:03}.txt")), "").unwrap();
    }
    let mut app = WorkbenchApp::with_options(
        vec![root],
        platform,
        Some(file),
        Some(f.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(f.0.join("History"));
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|w| w.file_count() == n + 2)
    });
    (f, h)
}
fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.settle();
}
fn wait(h: &mut Desktop, ms: u64) {
    h.advance(Duration::from_millis(ms));
    h.frame();
    h.settle();
}
fn key(h: &mut Desktop, k: Key) {
    h.key(k);
    h.settle();
}
fn open(h: &mut Desktop) {
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
}
fn has(h: &Desktop, text: &str) -> bool {
    h.all(Role::Label)
        .into_iter()
        .any(|e| e.name().is_some_and(|n| n.contains(text)))
}
fn picker(n: usize, query: &str) -> (Fixture, Desktop) {
    let (f, mut h) = setup("{}", n, Platform::MacOs);
    shortcut(&mut h, "cmd-p");
    assert!(h.app.quick_input_open);
    h.type_text(query);
    h.settle();
    (f, h)
}
fn pixel(h: &Desktop, at: (f32, f32)) -> u32 {
    let s = h.snapshot();
    s.pixels[at.1 as usize * s.width as usize + at.0 as usize] & 0xffffff
}
#[test]
fn preferences_interactions_neighbor_hover() {
    let (_f, mut h) = picker(3, "item");
    let q = h.app.quick_input_rect().unwrap();
    let items = h.app.quick_input_items();
    assert_eq!(items.len(), 3);
    let b = label(&h, q, &items[1].label);
    let c = label(&h, q, &items[2].label);
    let samples = |h: &Desktop| [b, c].map(|r| pixel(h, (q.right() - 24., center(r).1)));
    let before = samples(&h);
    h.move_to(center(b));
    h.settle();
    let middle = samples(&h);
    h.move_to(center(c));
    h.settle();
    let after = samples(&h);
    assert!(
        before[0] != middle[0]
            && before[1] == middle[1]
            && after[0] == before[0]
            && after[1] == middle[0],
        "[RK-9200] Quick Input row backgrounds did not follow the pointer to the neighboring row: {before:x?} {middle:x?} {after:x?}"
    );
}
#[test]
fn preferences_interactions_wheel() {
    let (_f, mut h) = picker(1000, "item");
    let q = h.app.quick_input_rect().unwrap();
    let row = h.app.quick_input_items()[6].label.clone();
    let y = |h: &Desktop| center(label(h, q, &row)).1;
    let before = y(&h);
    let thumb = |h: &Desktop| pixel(h, (q.right() - 5., q.y + 56.));
    let hidden = thumb(&h);
    h.move_to(center(q));
    wait(&mut h, 150);
    assert_ne!(hidden, thumb(&h), "hover should reveal the scrollbar thumb");
    h.scroll_at(center(q), 0., 50.);
    h.settle();
    let delta = before - y(&h);
    assert!(
        (delta - 50.).abs() < 0.1,
        "[RK-9201] Quick Input wheel should displace a visible row by 50px, got {delta}px"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_description() {
    let (_f, mut h) = picker(0, "folder/");
    let q = h.app.quick_input_rect().unwrap();
    let r = label(&h, q, "folder/main.rs");
    assert!((r.y - label(&h, q, "main.rs").y).abs() < 4.);
    let count = |h: &Desktop| {
        h.all(Role::Label)
            .into_iter()
            .filter(|e| e.name() == Some("folder/main.rs"))
            .count()
    };
    let before = count(&h);
    assert!(before >= 1);
    h.move_to(center(r));
    wait(&mut h, 1500);
    assert!(
        count(&h) > before,
        "[RK-9202] Resting on main.rs's folder description for 1500ms did not display the description tooltip"
    );
    h.type_text("m");
    h.settle();
    assert_eq!(count(&h), before);
}
#[test]
fn preferences_interactions_palette_surface() {
    // cpui exposes the composited pixel, not GPUI's individual painted quads.
    for (reduce, expected) in [("off", 0x343434), ("on", 0x202020)] {
        let settings = format!(r##"{{
            "workbench.modernUIFrostedGlass": true,
            "workbench.reduceTransparency": "{reduce}",
            "workbench.colorCustomizations": {{
                "quickInput.background": "#202020", "editor.background": "#848484"
            }}
        }}"##);
        let (_f, mut h) = setup(&settings, 0, Platform::WindowsLinux);
        shortcut(&mut h, "ctrl-shift-p");
        let q = h.app.quick_input_rect().unwrap();
        let surface = h.app.colors.quick_input_bg;
        assert_eq!((surface.a, surface.to_rgb_u32()), (255, 0x202020));
        let p = pixel(&h, center(q));
        assert_eq!(p, expected, "[RK-9203] Quick Input center with reduceTransparency={reduce}: {p:x}");
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_focus_keys() {
    let (_f, mut h) = setup("{}", 0, Platform::MacOs);
    h.app.apply_user_keybindings_jsonc(Some(r#"[{"key":"a","command":"workbench.action.toggleSidebarVisibility","when":"!inputFocus"}]"#.into()));
    h.settle();
    let sidebar = |h: &Desktop| h.app.side_bar_visible;
    let initial = sidebar(&h);
    assert!(!h.app.when_context().contains(WhenContext::EDITOR_FOCUS));
    shortcut(&mut h, "a");
    let outside = sidebar(&h);
    open(&mut h);
    assert!(h.app.when_context().contains(WhenContext::EDITOR_FOCUS));
    shortcut(&mut h, "a");
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.text(),
        "athe cat\nthe dog"
    );
    let inside = sidebar(&h);
    assert!(
        outside != initial && inside == outside,
        "[RK-9204] The !inputFocus shortcut should toggle the sidebar only outside a text editor, got {initial} -> {outside} -> {inside}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_fresh_focus() {
    let (_f, mut h) = setup("{}", 0, Platform::MacOs);
    h.app.apply_user_keybindings_jsonc(Some(r#"[
 {"key":"b","command":"workbench.action.toggleSidebarVisibility"},
 {"key":"m","command":"workbench.action.toggleSidebarVisibility","when":"terminalFocus && !terminalFindFocused"}
 ]"#.into()));
    run(&mut h, CommandId::TOGGLE_TERMINAL);
    assert!(h.app.terminal_focused && h.app.active_terminal().unwrap().child_pid().is_none());
    h.settle();
    let sidebar = |h: &Desktop| h.app.side_bar_visible;
    let initial = sidebar(&h);
    shortcut(&mut h, "a");
    assert_eq!(sidebar(&h), initial);
    shortcut(&mut h, "b");
    let unconditional = sidebar(&h);
    assert!(h.app.terminal_focused);
    shortcut(&mut h, "m");
    let terminal = sidebar(&h);
    open(&mut h);
    assert!(!h.app.terminal_focused);
    shortcut(&mut h, "m");
    let editor = sidebar(&h);
    assert!(
        unconditional != initial && terminal == initial && editor == initial,
        "[RK-9205] Expected b and terminal-only m to toggle the sidebar, then m in the editor to leave it alone, got {initial} -> {unconditional} -> {terminal} -> {editor}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_word_highlights() {
    let (_f, mut h) = setup(
        r##"{"workbench.colorCustomizations":{"editor.wordHighlightBackground":"#e702b4"}}"##,
        0,
        Platform::MacOs,
    );
    h.resize(1680, 800);
    open(&mut h);
    wait(&mut h, 300);
    assert_eq!(h.app.colors.editor_word_highlight_bg.to_rgb_u32(), 0xe702b4);
    let first = caret(&h);
    key(&mut h, Key::Down);
    let second = caret(&h);
    assert!(second.y > first.y);
    key(&mut h, Key::Up);
    wait(&mut h, 300);
    let highlight = |h: &Desktop| {
        [first, second].map(|r| {
            (4..22).any(|x| (0..12).any(|y| pixel(h, (r.x + x as f32, r.y + y as f32)) == 0xe702b4))
        })
    };
    let initial = highlight(&h);
    shortcut(&mut h, "cmd-p");
    let q = h.app.quick_input_rect().unwrap();
    assert!(first.x + 23. < q.x);
    let during = highlight(&h);
    key(&mut h, Key::Escape);
    wait(&mut h, 100);
    let restored = highlight(&h);
    assert!(
        initial == [true; 2] && during == [false; 2] && restored == initial,
        "[RK-9207] Both occurrences of “the” should highlight before and after Quick Open, got {initial:?} -> {during:?} -> {restored:?}"
    );
}
fn settings(text: &str) -> (Fixture, Desktop) {
    let (f, mut h) = setup(text, 0, Platform::MacOs);
    run(&mut h, CommandId::OPEN_SETTINGS_JSON);
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), text);
    (f, h)
}
fn at(h: &mut Desktop, line: u32, column: u32) -> Rect {
    h.app.goto_line_in_active_tab(line, Some(column));
    h.settle();
    caret(h)
}
const UNKNOWN: &str = "Unknown Configuration Setting";
fn shown(h: &mut Desktop, line: u32, col: u32, what: &str) -> bool {
    let r = at(h, line, col);

    h.move_to(center(r));
    h.settle();
    run(h, CommandId::SHOW_HOVER);
    wait(h, 500);
    let result = has(h, what);
    key(h, Key::Escape);
    result
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_unknown_while_open() {
    let (_f, mut h) = settings("{\n\t\"editor.tabSize\": 2,\n\t\"editor.unknownSetting\": true\n}");
    wait(&mut h, 200);
    assert!(!shown(&mut h, 2, 11, UNKNOWN));
    assert!(
        shown(&mut h, 3, 14, UNKNOWN),
        "[RK-9208] After 200ms the editor did not show Unknown Configuration Setting over editor.unknownSetting on line 3"
    );
    run(&mut h, CommandId::CLOSE_ACTIVE_EDITOR);
    wait(&mut h, 200);
    run(&mut h, CommandId::VIEW_PROBLEMS);
    assert!(!has(&h, UNKNOWN));
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_pencil() {
    let text = "{\n\t\"editor.wordWrap\": \"off\",\n\t\"editor.tabSize\": 2\n}";
    let (_f, mut h) = settings(text);
    wait(&mut h, 250);
    let edit = icon("edit");
    let pencil = |h: &mut Desktop, line: u32| {
        let r = at(h, line, 5);
        let gutter = h.app.active_tab_view().unwrap().last_rect;
        h.move_to((gutter.x + 9., center(r).1));
        h.settle();
        h.all(Role::Label)
            .into_iter()
            .find(|e| {
                e.name() == Some(&edit)
                    && e.center().0 >= gutter.x
                    && e.center().0 < r.x
                    && (e.center().1 - center(r).1).abs() < 8.
            })
            .map(|e| e.center())
    };
    assert!(pencil(&mut h, 3).is_none());
    let Some(point) = pencil(&mut h, 2) else {
        panic!(
            "[RK-9209] The editor.wordWrap enum line did not show an edit pencil in the settings gutter"
        )
    };
    h.click_at(point);
    h.settle();
    h.click_at(h.find(Role::Label, "on").unwrap().center());
    h.settle();
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.text(),
        text.replace("off", "on")
    );
    assert_eq!(selection(&h), (22, 26));
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_stores() {
    let text = r#"{
	"extensions.stores": [
		{ "id": "a", "type": "vscode", "url": "https://a.example" },
		{ "id": "a", "type": "vscode", "url": "https://b.example" },
		{ "id": "b", "type": "vscode", "url": "https://c.example", "mirrors": [] }
	]
}"#;
    let (_f, mut h) = settings(text);
    wait(&mut h, 250);
    run(&mut h, CommandId::VIEW_PROBLEMS);
    assert!(h.app.last_layout.panel_rect.is_some());
    assert_eq!(h.app.panel_tab, rscode_workbench::PanelTab::Problems);
    assert!(
        has(
            &h,
            "The store 'a' is listed more than once; only the first entry is used."
        ) && has(&h, "[4, 3]"),
        "[RK-9210] Problems did not show the duplicate extension store warning at line 4 column 3"
    );
    assert!(!has(&h, "[5, 3]"));
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_language_override() {
    let (_f, mut h) = settings(
        "{\n\t\"[plaintext]\": {\n\t\t\"editor.tabSize\": 2,\n\t\t\"workbench.colorTheme\": \"Dark Modern\",\n\t\t\"nope\": 1\n\t}\n}",
    );
    wait(&mut h, 250);
    let reason =
        "This setting cannot be applied because it is not registered as language override setting.";
    assert!(!shown(&mut h, 3, 13, reason));
    let window = shown(&mut h, 4, 13, reason);
    let unknown = shown(&mut h, 5, 12, UNKNOWN);
    assert!(
        window && unknown,
        "[RK-9211] Expected separate window-scope and unknown hints in [plaintext], got {window} and {unknown}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_scope() {
    let text = r#"{"update.mode":"manual","git.path":"","workbench.colorTheme":"Dark Modern","files.exclude":{}}"#;
    let (f, mut h) = settings(text);
    wait(&mut h, 250);
    let app = "This setting has an application scope and can only be set in the settings file from the Default profile.";
    let machine = "This setting can only be applied in user settings in local window or in remote settings in remote window.";
    assert!(!shown(&mut h, 1, 7, app) && !shown(&mut h, 1, 28, machine));
    fs::create_dir_all(f.0.join("repo/.vscode")).unwrap();
    fs::write(f.0.join("repo/.vscode/settings.json"), text).unwrap();
    run(&mut h, CommandId::OPEN_WORKSPACE_SETTINGS_JSON);
    wait(&mut h, 250);
    assert!(
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .rel_path
            .ends_with(".vscode/settings.json")
    );
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), text);
    let a = shown(&mut h, 1, 7, app);
    let m = shown(&mut h, 1, 28, machine);
    assert!(
        a && m,
        "[RK-9212] Expected workspace-only hints over update.mode and git.path, got {a} and {m}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_nested() {
    let (f, mut h) = setup("{}", 0, Platform::MacOs);
    let file = f.0.join("project.code-workspace");
    let text = r#"{"folders": [], "nope": 1, "settings": {"nope.too": 1, "mcp": {}}}"#;
    fs::write(&file, text).unwrap();
    h.app.open_workspace_file(&file).unwrap();
    assert!(h.app.open_workspace_config_file());
    wait(&mut h, 250);
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), text);
    let outer = shown(&mut h, 1, 19, UNKNOWN);
    let inner = shown(&mut h, 1, 43, UNKNOWN);
    let mcp = shown(&mut h, 1, 58, UNKNOWN);
    assert!(
        !outer && inner && !mcp,
        "[RK-9213] Only nested settings.nope.too should show Unknown Configuration Setting, got outer={outer}, inner={inner}, mcp={mcp}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_unknown_ranges() {
    let (f, mut h) = settings(
        "{\n\t\"editor.fontSize\": 14,\n\t\"nope.unknown\": { \"a\": 1 },\n\t\"é\": true\n}",
    );
    wait(&mut h, 250);
    // Both samples must use the same canvas, and Escape after hover must not close the file.
    modal_controls::dock_preferences_json(&mut h);
    wait(&mut h, 250);
    // Compare the same glyphs against an ordinary JSON file using the same theme.
    // Visual columns include expanded tabs. Move the caret away before measuring.
    let region = |h: &mut Desktop, line: u32, start: u32, end: u32| {
        let left = at(h, line, start);
        let right = at(h, line, end);
        assert!(right.x > left.x);
        at(h, 1, 1);
        let mut brightest = 0;
        for x in left.x as i32..right.x as i32 {
            for y in left.y as i32..left.bottom() as i32 {
                let c = pixel(h, (x as f32, y as f32));
                brightest = brightest.max((c >> 16) + ((c >> 8) & 255) + (c & 255));
            }
        }
        brightest
    };
    let measure = |h: &mut Desktop| {
        [(2, 6, 21), (3, 6, 18), (3, 28, 29), (4, 6, 7), (4, 10, 14)]
            .map(|(l, a, b)| region(h, l, a, b))
    };
    let text = h.app.active_buffer_entry().unwrap().buffer.text();
    let settings = measure(&mut h);
    assert!(!shown(&mut h, 2, 10, UNKNOWN));
    let hints = [(3, 8), (3, 28), (4, 6), (4, 12)].map(|(l, c)| shown(&mut h, l, c, UNKNOWN));
    fs::write(f.0.join("repo/control.json"), text).unwrap();
    assert!(h.app.open_file(Path::new("control.json"), false));
    wait(&mut h, 250);
    let normal = measure(&mut h);

    assert_eq!(normal[0], settings[0]);
    let faded = [1, 2, 3, 4].map(|i| settings[i] < normal[i]);
    assert!(
        hints == [true; 4] && faded == [true; 4],
        "[RK-9214] Expected faded keys and values of nope.unknown and é, got faded={faded:?}, hints={hints:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn preferences_interactions_modifier_mismatch() {
    let (_f, mut h) = setup("{}", 0, Platform::MacOs);
    open(&mut h);
    h.app.apply_user_keybindings_jsonc(Some(
        r#"[
 {"key":"shift shift","command":"workbench.action.toggleSidebarVisibility"},
 {"key":"meta meta","command":"workbench.action.toggleSidebarVisibility"},
 {"key":"cmd+9","command":"workbench.action.toggleSidebarVisibility"}
 ]"#
        .into(),
    ));
    h.settle();
    let initial = h.app.side_bar_visible;
    shortcut(&mut h, "cmd-9");
    assert_ne!(h.app.side_bar_visible, initial);
    shortcut(&mut h, "cmd-9");
    assert_eq!(h.app.side_bar_visible, initial);
    let tap = |h: &mut Desktop, shift: bool| {
        let previous = h.app.side_bar_visible;
        h.ctx.input.shift = shift;
        h.ctx.input.command = !shift;
        h.frame();
        h.ctx.input.shift = false;
        h.ctx.input.command = false;
        h.frame();
        h.app.side_bar_visible != previous
    };
    let mismatched = [tap(&mut h, true), tap(&mut h, false), tap(&mut h, false)];
    key(&mut h, Key::Right);
    assert_eq!(selection(&h), (1, 1));
    let after_key = [tap(&mut h, false), tap(&mut h, false)];
    assert!(
        mismatched == [false; 3] && after_key == [false, true],
        "[RK-9215] Shift and two Command taps then Right and two more Command taps toggled {mismatched:?} and {after_key:?}"
    );
}

#[cfg(unix)]
#[test]
fn preferences_interactions_cyrillic() {
    let (f, mut h) = setup("{}", 0, Platform::WindowsLinux);
    run(&mut h, CommandId::TOGGLE_TERMINAL);
    assert!(h.app.terminal_focused);
    let t = h.app.active_terminal_mut().unwrap();
    assert!(t.child_pid().is_none());
    *t = rscode_terminal::TerminalSession::spawn_with_options(
        &f.0,
        rscode_terminal::TerminalSpawnOptions {
            id: t.id,
            title: None,
            shell: Some("/bin/cat".into()),
            args: vec![],
            cols: t.cols,
            rows: t.rows,
            palette: Default::default(),
            scrollback_limit: 100,
            wake: Box::new(|| {}),
        },
    )
    .unwrap();
    h.settle();
    // Pair cpui's physical shortcuts with the layout's committed glyphs.
    // Harness::shortcut would additionally insert the US character itself.
    for (k, c) in [
        ("shift-g", 'П'),
        ("h", 'р'),
        ("", 'и'),
        ("d", 'в'),
        ("t", 'е'),
        ("n", 'т'),
        ("", 'Ё'),
        ("", '№'),
    ] {
        h.ctx.input.text.push(c);
        h.ctx.input.shift = c.is_uppercase();
        if !k.is_empty() {
            h.ctx.input.push_shortcut(cpui::Shortcut::parse(k).unwrap());
        }
        h.frame();
        h.ctx.input.shift = false;
    }
    key(&mut h, Key::Enter);
    let text = |app: &WorkbenchApp, row| {
        let t = app.active_terminal().unwrap();
        t.selection_text((row, 0), (row, t.cols - 1))
            .trim_end()
            .to_owned()
    };
    wait_for(&mut h, |app| !text(app, 1).is_empty());
    let echoed = text(&h.app, 0);
    let received = text(&h.app, 1);
    assert!(
        echoed == "ПриветЁ№" && received == echoed,
        "[RK-9216] Expected one Cyrillic line, got PTY echo {echoed:?} and readback {received:?}"
    );
}

#[test]
fn preferences_interactions_without_layout() {
    let (_f, mut h) = setup("{}", 0, Platform::MacOs);
    h.resize(1280, 800);
    h.settle();
    run(&mut h, CommandId::OPEN_SETTINGS);
    let tab = |h: &Desktop, name: &str| h.find(Role::Label, name).unwrap().rect();
    let u = tab(&h, "User");
    let w = tab(&h, "Workspace");
    assert!((u.y - w.y).abs() < 2.);
    assert!(
        !h.all(Role::Label)
            .into_iter()
            .any(|e| e.name() == Some("Layout") && (e.rect().y - u.y).abs() < 2.)
    );
    let sample = |h: &Desktop| [u, w].map(|r| pixel(h, (r.x - 3., center(r).1)));
    let initial = sample(&h);
    h.click_at(center(w));
    h.move_to((0., 0.));
    h.settle();
    let workspace = sample(&h);
    h.click_at(center(u));
    h.move_to((0., 0.));
    h.settle();
    let user = sample(&h);

    assert_eq!(initial, user);
    assert_ne!(initial[0], initial[1]);
    assert_eq!(workspace, [initial[1], initial[0]]);
}
