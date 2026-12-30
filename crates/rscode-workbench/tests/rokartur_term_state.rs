//! Terminal state assertions from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{App, Frame, Key, Rect, Ui};
use cpui_test::{Harness, Role, Setup};
use rscode_terminal::{TermCursorShape, TerminalPalette, TerminalSession};
use rscode_workbench::{WorkbenchApp, terminal_panel};
use rscode_workspace::{CommandId, Platform};
use std::{
    fs,
    time::{Duration, Instant},
};
use support::{Desktop, Fixture, center, desktop, fixture, icon, label};

fn isolated(tmp: &Fixture, platform: Platform) -> WorkbenchApp {
    let mut app = WorkbenchApp::with_options(
        vec![],
        platform,
        Some(tmp.0.join("settings.json")),
        Some(tmp.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    app
}

fn terminal() -> (Fixture, Desktop) {
    let tmp = fixture();
    let mut h = desktop(isolated(&tmp, Platform::MacOs));
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    assert_eq!(h.app.terminals().len(), 1);
    assert!(h.app.terminal_focused);
    assert!(h.app.active_terminal().unwrap().child_pid().is_none());
    (tmp, h)
}
fn pane(h: &Desktop) -> Rect {
    h.app.terminal_pane_snapshot(0).unwrap().last_rect
}
fn second(h: &mut Desktop) {
    h.app.execute_command(CommandId::TERMINAL_NEW);
    h.settle();
    assert_eq!(h.app.terminals().len(), 2);
}
fn blur(h: &mut Desktop) {
    h.app
        .open_memory_buffer("notes.txt".into(), "file text", false);
    h.settle();
    h.click_at((530., 240.));
    h.settle();
    assert!(!h.app.terminal_focused);
}
fn tab_menu(h: &mut Desktop, action: &str) {
    let row = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some("shell") && e.center().0 > pane(h).right() && e.center().1 > pane(h).y
        })
        .unwrap();
    h.secondary_click_at(row.center());
    h.settle();
    h.click(Role::Label, action);
    h.settle();
}

#[test]
#[ignore = "explicit difference suite"]
fn term_state_new_with_compact_window_request() {
    let tmp = fixture();
    let mut h = desktop(isolated(&tmp, Platform::MacOs));
    assert!(h.output().open_windows.is_empty());
    h.app
        .execute_command(CommandId("workbench.action.terminal.newInNewWindow"));
    let frame = h.frame();
    assert!(
        frame.open_windows.len() == 1,
        "[RK-3200] newInNewWindow expected one auxiliary window request, got {}",
        frame.open_windows.len()
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn term_state_move_panel_session_to_window() {
    let (_tmp, mut h) = terminal();
    let id = h.app.active_terminal().unwrap().id;
    assert_eq!(h.app.terminal_split_groups().len(), 1);
    h.app
        .execute_command(CommandId("workbench.action.terminal.moveIntoNewWindow"));
    let frame = h.frame();
    assert!(
        frame.open_windows.len() == 1
            && h.app.terminal_split_groups().is_empty()
            && h.app.terminals().iter().any(|t| t.id == id),
        "[RK-3201] moving a panel terminal expected an auxiliary window, no panel groups and the same live session"
    );
}

#[test]
fn term_state_create_editor_for_drop() {
    let tmp = fixture();
    let file = tmp.0.join("drop.txt");
    fs::write(&file, "dropped\n").unwrap();
    let mut h = desktop(isolated(&tmp, Platform::MacOs));
    h.app
        .execute_command(CommandId("workbench.action.createTerminalEditor"));
    h.settle();
    let editor = h
        .app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref());
    assert!(
        !h.app.terminals().is_empty()
            && editor.is_some_and(|tab| tab
                .rel_path
                .to_string_lossy()
                .starts_with("vscode-terminal:")),
        "createTerminalEditor did not create an active terminal editor for a file drop"
    );
    h.move_to((530., 240.));
    h.ctx.input.file_hover = true;
    h.frame();
    h.ctx.input.file_hover = false;
    h.ctx.input.dropped.push(file.clone());
    h.settle();
    // The file reader publishes from App::update, which Harness::frame does not call.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        cpui::doctest::update(|ctx| h.app.update(ctx));
        h.frame();
        if h.app.editor_groups.active_group().and_then(|g| g.active_tab_ref())
            .is_some_and(|t| t.rel_path == file)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .active_tab_ref()
            .unwrap()
            .rel_path,
        file
    );
    assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), "dropped\n");
}

#[test]
#[ignore = "explicit difference suite"]
fn term_state_panel_drop_takes_focus() {
    let (tmp, mut h) = terminal();
    blur(&mut h);
    let folder = tmp.0.join("a folder");
    fs::create_dir(&folder).unwrap();
    let files = [folder.join("it's.txt"), tmp.0.join("second.txt")];
    for file in &files {
        fs::write(file, "sample").unwrap();
    }
    h.move_to(center(pane(&h)));
    h.ctx.input.file_hover = true;
    h.frame();
    assert!(!h.app.terminal_focused);
    h.ctx.input.file_hover = false;
    h.ctx.input.dropped.extend(files);
    h.frame();
    h.settle();
    assert!(
        h.app.terminal_focused,
        "[RK-3204] dropping two files at the center of the terminal did not focus it"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn term_state_icon_search_height() {
    let (_tmp, mut h) = terminal();
    second(&mut h);
    let inputs = h.all(Role::TextInput);
    tab_menu(&mut h, "Change Icon...");
    let added = h
        .all(Role::TextInput)
        .into_iter()
        .find(|e| !inputs.iter().any(|old| old.id == e.id));
    assert!(
        added.is_some_and(|e| e.rect().h == 25.),
        "[RK-3205] Change Icon expected a 25 px search field above the icon list"
    );
}

fn localized_rename() -> (Fixture, Desktop) {
    use rscode_workspace::nls::NlsCatalog;
    let (tmp, mut h) = terminal();
    second(&mut h);
    let module = "vs/workbench/contrib/terminal/browser/terminalActions";
    let key = "workbench.action.terminal.rename.prompt";
    let catalog = NlsCatalog::from_contents("pl", [(module, [(key, "Podaj nazwę terminala")])]);
    h.app.set_nls_catalog(catalog.into());
    assert!(h.app.nls().contains(module, key));
    tab_menu(&mut h, "Rename...");
    assert!(h.focused().is_some());
    (tmp, h)
}

#[test]
fn term_state_localized_rename_retains_title() {
    let (_tmp, mut h) = localized_rename();
    // Append at the end to observe the initial value through the rename commit.
    h.key(Key::End);
    h.type_text("-build");
    h.key(Key::Enter);
    h.settle();
    assert!(
        h.app
            .terminals()
            .iter()
            .any(|t| t.process_title() == "shell-build")
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn term_state_localized_rename_prompt() {
    let (_tmp, h) = localized_rename();
    assert!(
        [Role::TextInput, Role::Label]
            .into_iter()
            .any(|role| h.find(role, "Podaj nazwę terminala").is_some()),
        "[RK-3206] Polish terminal rename prompt Podaj nazwę terminala was not shown"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn term_state_resize_overlay_lifetime() {
    let (_tmp, mut h) = terminal();
    h.advance(Duration::from_secs(2));
    let before = h.app.active_terminal().unwrap().cols;
    h.resize(1250, 768);
    h.settle();
    let t = h.app.active_terminal().unwrap();
    assert_ne!(t.cols, before);
    let dimensions = format!("{} x {}", t.cols, t.rows);
    let shown = |h: &Desktop| h.find(Role::Label, &dimensions).is_some();
    let initial = shown(&h);
    h.advance(Duration::from_millis(400));
    let during = shown(&h);
    h.advance(Duration::from_millis(200));
    let after = shown(&h);
    assert!(
        [initial, during, after] == [true, true, false],
        "[RK-3207] terminal size label visibility at 0, 400 and 600 ms expected [true, true, false], got [{initial}, {during}, {after}]"
    );
}

#[test]
fn term_state_ai_shell_priority() {
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    let tmp = fixture();
    let mut app = isolated(&tmp, Platform::MacOs);
    let key = if cfg!(windows) {
        "terminal.integrated.profiles.windows"
    } else if cfg!(target_os = "macos") {
        "terminal.integrated.profiles.osx"
    } else {
        "terminal.integrated.profiles.linux"
    };
    let exe = std::env::current_exe().unwrap();
    // A leading tab puts bash before Copilot in either ordered or sorted settings maps.
    // Discovery removes control characters from display names.
    let cfg = serde_json::json!({ (key):{"bash":null,"zsh":null,"fish":null,"tmux":null,"cmd":null,"powershell":null,"pwsh":null,"\tbash":{"path":exe},"Copilot CLI":{"path":exe}}});
    app.apply_settings_jsonc(Some(&cfg.to_string()), None)
        .unwrap();
    let mut h = desktop(app);
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    let start = Instant::now();
    let entries = loop {
        let button = label(
            &h,
            h.app.last_layout.panel_rect.unwrap(),
            &icon("chevron-down"),
        );
        h.click_at(center(button));
        h.settle();
        let entries = active_menu_entries();
        if entries
            .iter()
            .any(|e| matches!(e,VscMenuEntry::Item{label,..} if label=="Copilot CLI"))
        {
            break entries;
        }
        h.key(Key::Escape);
        h.settle();
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "profile discovery timeout"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    let names = |rows: &[VscMenuEntry]| {
        rows.iter()
            .filter_map(|e| match e {
                VscMenuEntry::Item { label, .. } if label == "bash" || label == "Copilot CLI" => {
                    Some(label.clone())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let create = names(&entries);
    assert!(entries.windows(3).any(|rows| matches!(
        rows,
        [VscMenuEntry::Item {label: ai, ..}, VscMenuEntry::Separator, VscMenuEntry::Item {label: shell, ..}]
            if ai == "Copilot CLI" && shell == "bash"
    )));
    let split = entries
        .iter()
        .find_map(|e| match e {
            VscMenuEntry::Submenu {
                label, children, ..
            } if label == "Split Terminal with Profile" => {
                assert!(!children.iter().any(|row| matches!(row, VscMenuEntry::Separator)));
                Some(names(children))
            }
            _ => None,
        })
        .unwrap();
    h.key(Key::Escape);
    h.settle();
    assert!(create.len() == 2 && split.len() == 2);
    assert!(
        create == ["Copilot CLI", "bash"] && split == create,
        "Copilot CLI should precede bash for create and split, got {create:?} and {split:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn term_state_mouse_reporting_sash_drag() {
    let (_tmp, mut h) = terminal();
    h.resize(1800, 768);
    second(&mut h);
    h.app
        .active_terminal_mut()
        .unwrap()
        .feed_output(b"\x1b[?1000h\x1b[?1006h");
    h.settle();
    let r = pane(&h);
    let from = (r.right(), r.y + r.h / 2.);
    let to = (from.0 - 600., from.1);
    h.press_at(from);
    h.settle();
    h.move_to(to);
    h.settle();
    let panel = h.app.last_layout.panel_rect.unwrap();
    let width = panel.right() - 1. - pane(&h).right();
    let over_pane = pane(&h).contains(to.0, to.1);
    h.release_at(to);
    h.settle();
    assert!(over_pane);
    assert!(
        width == 500.,
        "[RK-3210] a 600 px tabs sash drag over a mouse-reporting terminal should clamp at 500 px, got {width}"
    );
}

struct RowList {
    workbench: WorkbenchApp,
    width: f32,
}
impl App for RowList {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let w = &self.workbench;
        terminal_panel::render_terminal_tabs_list(
            ui,
            w.terminals(),
            w.terminal_settings(),
            0,
            w.terminal_split_pairs(),
            w.terminal_split_groups(),
            self.width,
            true,
            w.active_theme(),
            w.icon_theme(),
            w.font_kinds(),
            &w.keymap,
            w.when_context(),
        );
    }
}
fn row_state(width: f32) -> (bool, bool) {
    let tmp = fixture();
    let mut workbench = isolated(&tmp, Platform::MacOs);
    let mut fonts = cpui_test::fonts();
    workbench.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    workbench.new_terminal();
    let mut h = Harness::with(
        Setup::new().size(200, 128).fonts(fonts).motion(false),
        RowList { workbench, width },
    );
    h.settle();
    let first = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(icon("terminal").as_str()))
        .unwrap();
    let text = h
        .all(Role::Label)
        .iter()
        .any(|e| e.name() == Some("shell") && e.rect().w > 0.);
    h.move_to(first.center());
    h.settle();
    let actions = h
        .all(Role::Label)
        .iter()
        .any(|e| e.name() == Some(icon("trash").as_str()));
    (text, actions)
}
#[test]
#[ignore = "explicit difference suite"]
fn term_state_tabs_text_and_actions_thresholds() {
    let text = [46., 63., 80.].map(|width| row_state(width).0);
    let actions = [105., 106.].map(|width| row_state(width).1);
    assert!(
        text == [false, true, true] && actions == [false, true],
        "[RK-3211] terminal tab text at [46,63,80] and actions at [105,106] expected [false,true,true] and [false,true]"
    );
}

// Render the actual viewport with the bundled cpui-test font. A small surface
// isolates cell ink from terminal decorations and the workbench title bar.
struct Grid {
    session: TerminalSession,
    palette: TerminalPalette,
    select: bool,
    cursor: bool,
    cell_w: f32,
}
impl App for Grid {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.custom_area(1, cpui::Sizing::FILL, cpui::Sizing::FILL);
    }
    fn paint(&mut self, _: u32, frame: &mut Frame<'_>, rect: Rect) {
        self.cell_w = terminal_panel::paint_terminal_viewport_with_metrics(
            frame,
            rect,
            &self.session,
            self.palette,
            true,
            self.cursor,
            self.select.then_some(((0, 0), (0, 0))),
            cpui::Color::hex(0x185fab),
            20.,
            28.,
            TermCursorShape::Block,
            &mut String::new(),
        );
    }
}
fn grid(text: &str, select: bool, cursor: bool, adjust: bool) -> Harness<Grid> {
    grid_with_fonts(text, select, cursor, adjust, cpui_test::fonts())
}
fn grid_with_fonts(
    text: &str,
    select: bool,
    cursor: bool,
    adjust: bool,
    fonts: cpui::FontSet,
) -> Harness<Grid> {
    let mut palette = TerminalPalette::dark_modern();
    // Identical foreground on both paths. A bright ANSI slot with the same RGB
    // opts the cell into the real 4.5:1 contrast correction path.
    palette.background = rscode_theme::Rgba8::rgb(0x111111);
    palette.foreground = rscode_theme::Rgba8::rgb(0x555555);
    if adjust {
        palette.ansi[8] = palette.foreground;
    }
    let mut session = TerminalSession::headless(5, "shell", 12, 1, palette);
    session.feed_output(text.as_bytes());
    let mut h = Harness::with(
        Setup::new().size(210, 48).fonts(fonts).motion(false),
        Grid {
            session,
            palette,
            select,
            cursor,
            cell_w: 0.,
        },
    );
    h.settle();
    assert!(h.app.cell_w >= 4.);
    h
}
fn cell(h: &Harness<Grid>, col: usize) -> Vec<u32> {
    let s = h.snapshot();
    let x = terminal_panel::TERMINAL_PAD_X as usize + h.app.cell_w as usize * col;
    let y = terminal_panel::TERMINAL_PAD_Y as usize;
    let mut result = vec![];
    for row in y..y + 28 {
        let start = row * s.width as usize + x;
        result.extend_from_slice(&s.pixels[start..start + h.app.cell_w as usize]);
    }
    result
}

#[test]
#[ignore = "explicit difference suite"]
fn term_state_box_drawing_contrast() {
    let ink = |c: char, adjust: bool| cell(&grid(&c.to_string(), false, false, adjust), 0);
    assert!(ink('A', true) != ink('A', false));
    for c in ['\u{2500}', '\u{2588}', '\u{259F}'] {
        let before = ink(c, false);
        assert!(
            before != ink(' ', false),
            "fixture glyph absent: U+{:04X}",
            c as u32
        );
        assert!(
            before == ink(c, true),
            "[RK-3213] U+{:04X} should keep its original color under terminal contrast correction",
            c as u32
        );
    }
}

#[test]
fn term_state_adjacent_emoji_keeps_arrow_ink() {
    let mut fonts = cpui_test::fonts();
    fonts
        .mono
        .extend(["DejaVu Serif", "DejaVu Sans"].map(|face| cpui::FontSpec::Name(face.into())));
    let isolated = grid_with_fonts("⟳", false, false, false, fonts.clone());
    let adjacent = grid_with_fonts("😀⟳", false, false, false, fonts);
    let row = adjacent.app.session.visible_row(0);
    let arrow = row.iter().position(|c| c.ch == '⟳').unwrap();
    assert_eq!(arrow, 2);
    let expected = cell(&isolated, 0);
    assert!(expected != cell(&isolated, 1));
    let tofu = grid("\u{10ffff}", false, false, false);
    assert!(expected != cell(&tofu, 0), "fallback needs the arrow");
    assert!(cell(&adjacent, arrow) == expected);
}

#[test]
#[ignore = "explicit difference suite"]
fn term_state_overflowing_preedit_keeps_tail() {
    let (_tmp, mut h) = terminal();
    h.app.set_terminal_cursor_blinking(false);
    let term = h.app.active_terminal_mut().unwrap();
    term.clear();
    let n = term.cols as usize + 10;
    h.settle();
    let capture = |h: &mut Desktop, mark: &str| {
        h.compose(mark);
        h.settle();
        let r = pane(h);
        let s = h.snapshot();
        let mut pixels = vec![];
        for row in r.y as usize..r.bottom() as usize {
            let offset = row * s.width as usize;
            pixels.extend_from_slice(&s.pixels[offset + r.x as usize..offset + r.right() as usize]);
        }
        pixels
    };
    let common = "a".repeat(n);
    let prefix = capture(&mut h, &format!("W{common}A"));
    let same_tail = capture(&mut h, &format!("i{common}A"));
    let changed_tail = capture(&mut h, &format!("i{common}X"));
    assert!(
        prefix == same_tail && same_tail != changed_tail,
        "[RK-3214] a grid-wide terminal preedit should clip its start and show its last character"
    );
}

// cpui reads a same-frame copy before consulting any native clipboard. The
// offscreen Harness consumes FrameOutput directly, without a desktop driver.
struct LocalPaste {
    core: WorkbenchApp,
    text: &'static str,
    request: bool,
}
impl App for LocalPaste {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.copy_text(self.text);
        if std::mem::take(&mut self.request) {
            self.core
                .execute_command(CommandId("workbench.action.terminal.paste"));
        }
        self.core.ui(ui);
    }
    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        self.core.paint(tag, frame, rect);
    }
}
fn local_paste(tmp: &Fixture, text: &'static str) -> Harness<LocalPaste> {
    let mut core = isolated(tmp, Platform::MacOs);
    let mut fonts = cpui_test::fonts();
    core.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(
        Setup::new().size(1024, 768).fonts(fonts).motion(false),
        LocalPaste {
            core,
            text,
            request: false,
        },
    );
    h.settle();
    h.app.core.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    assert!(h.app.core.terminal_focused);
    assert!(h.app.core.active_terminal().unwrap().child_pid().is_none());
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn term_state_empty_paste_restores_panel_focus() {
    let tmp = fixture();
    let mut h = local_paste(&tmp, "");
    h.app
        .core
        .open_memory_buffer("notes.txt".into(), "file text", false);
    h.settle();
    h.click_at((530., 240.));
    h.settle();
    assert!(!h.app.core.terminal_focused);
    h.app.request = true;
    let frame = h.frame();
    assert_eq!(frame.clipboard.as_deref(), Some(""));
    h.settle();
    assert!(
        h.app.core.terminal_focused,
        "[RK-3215] terminal.paste with empty clipboard text did not refocus the terminal"
    );
}

// Replace only the active in-memory session. The launcher is fixed to /bin/cat
// with no arguments and a temporary cwd. No defaults or shell can be selected.
#[cfg(unix)]
fn attach_echo(tmp: &Fixture, app: &mut WorkbenchApp) {
    let session = app.active_terminal_mut().unwrap();
    assert!(session.child_pid().is_none());
    let opts = rscode_terminal::TerminalSpawnOptions {
        id: session.id,
        title: None,
        shell: Some("/bin/cat".into()),
        args: vec![],
        cols: session.cols,
        rows: session.rows,
        palette: TerminalPalette::default(),
        scrollback_limit: 100,
        wake: Box::new(|| {}),
    };
    *session = TerminalSession::spawn_with_options(&tmp.0, opts).unwrap();
    assert!(session.child_pid().is_some());
    assert_eq!(session.process_title(), "cat");
}
#[cfg(unix)]
fn echo_line(h: &mut Desktop, slot: usize) -> String {
    h.key(Key::Enter);
    support::wait_for(h, |a| a.terminals()[slot].cursor_state().row >= 2);
    let t = &h.app.terminals()[slot];
    t.selection_text((1, 0), (1, t.cols - 1))
        .trim_end()
        .to_owned()
}

#[cfg(unix)]
#[test]
fn term_state_marked_replacement_commits_vietnamese() {
    let (tmp, mut h) = terminal();
    attach_echo(&tmp, &mut h.app);
    h.compose("â");
    assert_eq!(h.ctx.input.preedit, "â");
    h.type_text("ấ");
    assert_eq!(echo_line(&mut h, 0), "ấ");
}

#[cfg(unix)]
#[test]
fn term_state_commit_then_blur_drops_second_preedit() {
    let (tmp, mut h) = terminal();
    attach_echo(&tmp, &mut h.app);
    h.compose("Việt");
    h.type_text("Việt");
    h.compose("한");
    h.ctx.set_window_focused(false);
    h.frame();
    h.settle();
    assert!(!h.app.window_focused());
    h.ctx.set_window_focused(true);
    h.frame();
    assert_eq!(echo_line(&mut h, 0), "Việt");
}

#[cfg(unix)]
#[test]
fn term_state_switching_terminals_never_sends_uncommitted_input() {
    for split in [false, true] {
        let (tmp, mut h) = terminal();
        attach_echo(&tmp, &mut h.app);
        let old = h.app.active_terminal().unwrap().id;
        h.compose("한");
        if split {
            h.app.split_terminal(Some(0));
        } else {
            h.app.new_terminal();
        }
        assert_ne!(h.app.active_terminal().unwrap().id, old);
        h.app.kill_active_terminal();
        assert_eq!(h.app.active_terminal().unwrap().id, old);
        h.settle();
        h.compose("tiế");
        h.compose("");
        h.type_text("end");
        assert_eq!(echo_line(&mut h, 0), "end");
    }
}

#[cfg(unix)]
#[test]
fn term_state_output_suppresses_terminal_composition() {
    let (tmp, mut h) = terminal();
    attach_echo(&tmp, &mut h.app);
    h.compose("한");
    h.settle();
    assert!(h.output().ime);
    h.app.execute_command(CommandId::TOGGLE_OUTPUT);
    h.settle();
    assert!(h.app.panel_visible && h.app.panel_tab == rscode_workbench::PanelTab::Output);
    assert!(!h.output().ime);
    h.type_text("한");
    h.app.execute_command(CommandId::TOGGLE_TERMINAL);
    h.settle();
    assert!(h.app.terminal_focused);
    h.type_text("end");
    assert_eq!(echo_line(&mut h, 0), "end");
}

#[cfg(unix)]
#[test]
#[ignore = "explicit difference suite"]
fn term_state_multiline_paste_waits_for_its_owner() {
    let tmp = fixture();
    let mut h = local_paste(&tmp, "a\nb");
    h.app.core.new_terminal();
    h.settle();
    assert_eq!(h.app.core.terminals().len(), 2);
    attach_echo(&tmp, &mut h.app.core);
    let target = h.app.core.active_terminal().unwrap().id;
    h.shortcut(cpui::Shortcut::command('v'));
    h.settle();
    let start = Instant::now();
    while h.app.core.active_terminal().unwrap().cursor_state().row == 0
        && h.find(
            Role::Label,
            "Are you sure you want to paste 2 lines of text into the terminal?",
        )
        .is_none()
    {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "no input or paste prompt"
        );
        std::thread::sleep(Duration::from_millis(10));
        h.frame();
    }
    let t = h.app.core.active_terminal().unwrap();
    assert_eq!(t.id, target);
    assert!(
        t.cursor_state().row == 0 && t.cursor_state().col == 0,
        "[RK-3216] the active panel terminal received multiline input before confirmation in a two-session panel"
    );
}

fn terminal_strip(h: &Desktop) -> Vec<u32> {
    let r = pane(h);
    let s = h.snapshot();
    let x = (r.x + terminal_panel::TERMINAL_PAD_X) as usize;
    let y = (r.y + terminal_panel::TERMINAL_PAD_Y) as usize;
    let mut strip = Vec::new();
    for row in y..y + 20 {
        let offset = row * s.width as usize + x;
        strip.extend_from_slice(&s.pixels[offset..offset + 120]);
    }
    strip
}
fn custom_glyphs(enabled: bool, chars: &str) -> Vec<u32> {
    let (_tmp, mut h) = terminal();
    h.app
        .apply_settings_jsonc(
            Some(
                &serde_json::json!({
                  "terminal.integrated.customGlyphs":enabled,
                  "terminal.integrated.gpuAcceleration":"auto"
                })
                .to_string(),
            ),
            None,
        )
        .unwrap();
    let t = h.app.active_terminal_mut().unwrap();
    t.clear();
    t.feed_output(b"\x1b[?25l");
    t.feed_output(chars.as_bytes());
    h.settle();
    assert_eq!(
        h.app.active_terminal().unwrap().visible_row(0)[0].ch,
        chars.chars().next().unwrap()
    );
    terminal_strip(&h)
}
#[test]
#[ignore = "explicit difference suite"]
fn term_state_custom_powerline_separators() {
    let regular = "x\u{E0A0}\u{E0D6}\u{E0D7}\u{F303}";
    assert!(custom_glyphs(false, regular) == custom_glyphs(true, regular));
    let separators = "\u{E0B0}\u{E0B5}\u{E0BF}\u{E0C4}\u{E0D2}\u{E0D4}";
    assert!(
        custom_glyphs(false, separators) != custom_glyphs(true, separators),
        "[RK-3219] toggling customGlyphs did not change the six Powerline separator cells"
    );
}

#[test]
fn term_state_powerline_keeps_original_foreground() {
    let ink = |c: char, adjust: bool| cell(&grid(&c.to_string(), false, false, adjust), 0);
    let blank = ink(' ', false);
    for c in ['A', '0'] {
        assert!(ink(c, true) != ink(c, false));
    }
    for c in ['\u{E0A4}', '\u{E0B0}', '\u{E0BA}', '\u{E0BC}'] {
        let before = ink(c, false);
        assert!(before != blank, "fixture glyph absent: U+{:04X}", c as u32);
        assert!(before == ink(c, true), "U+{:04X} color changed", c as u32);
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn term_state_tabs_list_width_limits() {
    // The panel uses these bounds in view_host.rs before laying out its list.
    // Compare the narrow and wide endpoints of the upstream 100/900 px cases.
    let narrow = terminal_panel::MIN_TERMINAL_TABS_WIDTH;
    let wide = terminal_panel::MAX_TERMINAL_TABS_WIDTH;
    assert!(
        (narrow, wide) == (46., 500.),
        "[RK-3220] terminal list limits expected 46 to 500 px, got {narrow} to {wide}"
    );
}

#[cfg(unix)]
#[test]
fn term_state_bound_shift_a_and_plain_x_arrive_once() {
    let (tmp, mut h) = terminal();
    attach_echo(&tmp, &mut h.app);
    // Use a real workbench binding outside the default shell exclusions.
    h.app.apply_user_keybindings_jsonc(Some(
        r#"[{"key":"shift+a","command":"workbench.action.toggleSidebarVisibility"}]"#.into(),
    ));
    let key = rscode_workspace::KeyStroke::parse_for_platform("shift+a", Platform::MacOs).unwrap();
    assert_eq!(
        h.app.keymap.dispatch(key, h.app.when_context()),
        rscode_workspace::ChordOutcome::Matched(CommandId::TOGGLE_SIDEBAR)
    );
    let before = h.app.side_bar_visible;
    // The native adapter reports printable text and shortcut in the same frame.
    h.ctx.input.text.push('A');
    h.shortcut(cpui::Shortcut::new('a').shift());
    h.shortcut(cpui::Shortcut::new('x'));
    let actual = echo_line(&mut h, 0);
    assert_eq!(actual, "Ax");
    assert_eq!(before, h.app.side_bar_visible);
}
