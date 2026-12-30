//! Read-only editor and REPL surfaces from output.contribution.ts and repl.ts.
//! The same routing applies with or without a running task / debug session.

use crate::debug::DebugOutputLine;
use crate::menus::{MenuId, MenuWhenEnv, builders::contributions::append_entries};
use crate::refactor::TasksUiState;
use crate::vsc_ui::vsc_context_menu;
use cpui::{CursorIcon, Response, Ui};

pub(crate) fn contains(text: &str, needle: &str) -> bool {
    needle.is_empty()
        || text
            .as_bytes()
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

fn copy_lines<'a>(ui: &mut Ui<'_>, lines: impl Iterator<Item = &'a str>) {
    let mut text = String::new();
    for line in lines {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(line);
    }
    if !text.is_empty() {
        ui.copy_text(&text);
    }
}

fn output_menu(
    m: &mut crate::vsc_ui::VscMenuBuilder,
    tasks: &TasksUiState,
    keymap: Option<&rscode_workspace::KeychordMachine>,
    routes: &mut Vec<(usize, &'static str)>,
) {
    // Output owns a read-only editor independently of the selected document.
    let mut env = MenuWhenEnv::for_context_menu().with_view("workbench.panel.output");
    env.editor_buffer = true;
    env.editor_read_only = true;
    env.editor_writable = false;
    env.empty_selection_clipboard = true;
    let tasks_channel = tasks.selected_channel() == "Tasks";
    append_entries(
        m,
        MenuId::EditorContext,
        &env,
        &[],
        keymap,
        |cmd| {
            let enabled = match cmd {
                // clipboard.ts:78 and output.contribution.ts:317 have no content precondition.
                "editor.action.clipboardCopyAction" | "workbench.output.action.clearOutput" => {
                    tasks_channel
                }
                "workbench.action.showCommands" => true,
                _ => return None,
            };
            Some((cmd, enabled))
        },
        routes,
    );
}

fn copy_output(ui: &mut Ui<'_>, tasks: &TasksUiState) {
    let filter = tasks.filter_text.trim();
    copy_lines(
        ui,
        tasks
            .output_lines
            .iter()
            .filter(|line| contains(&line.text, filter))
            .map(|line| line.text.as_str()),
    );
}

/// Returns whether the command palette should open.
pub(crate) fn output(
    ui: &mut Ui<'_>,
    body: &Response,
    tasks: &mut TasksUiState,
    keymap: Option<&rscode_workspace::KeychordMachine>,
) -> bool {
    if body.hovered() {
        ui.set_cursor(CursorIcon::Text);
    }
    let mut routes = Vec::new();
    let picked = vsc_context_menu(ui, body, |m| {
        output_menu(m, tasks, keymap, &mut routes);
    });
    match routes
        .into_iter()
        .find_map(|(id, c)| (Some(id) == picked).then_some(c))
    {
        Some("workbench.action.showCommands") => return true,
        Some("workbench.output.action.clearOutput") => tasks.clear_output(),
        Some("editor.action.clipboardCopyAction") => copy_output(ui, tasks),
        _ => {}
    }
    false
}

fn console_action(cmd: &str, editable: bool) -> Option<(&str, bool)> {
    // repl.ts:1142–1216 only requires an active session for Paste.
    let enabled = match cmd {
        "debug.replPaste" => editable,
        "debug.replCopy"
        | "workbench.debug.action.copyAll"
        | "workbench.debug.panel.action.clearReplAction"
        | "repl.action.find" => true,
        _ => return None,
    };
    Some((cmd, enabled))
}

fn copy_console(ui: &mut Ui<'_>, output: &[DebugOutputLine], all: bool) {
    if all {
        copy_lines(ui, output.iter().map(|line| line.text.as_str()));
    } else if let Some(last) = output.last().filter(|line| !line.text.is_empty()) {
        ui.copy_text(&last.text);
    }
}

/// Returns whether to clear the REPL.
pub(crate) fn console(
    ui: &mut Ui<'_>,
    body: &Response,
    output: &[DebugOutputLine],
    input: Option<&mut String>,
    filter: &Response,
) -> bool {
    let mut routes = Vec::new();
    let picked = vsc_context_menu(ui, body, |m| {
        let env = MenuWhenEnv::for_context_menu().with_view("workbench.panel.repl.view");
        crate::menus::builders::contributions::append_declared_commands(
            m,
            MenuId::DebugConsoleContext,
            &env,
            |cmd| console_action(cmd, input.is_some()),
            &mut routes,
        );
    });
    match routes
        .into_iter()
        .find_map(|(id, c)| (Some(id) == picked).then_some(c))
    {
        Some("workbench.debug.panel.action.clearReplAction") => return true,
        Some("workbench.debug.action.copyAll") => copy_console(ui, output, true),
        Some("debug.replCopy") => copy_console(ui, output, false),
        Some("debug.replPaste") => {
            if let Some(input) = input
                && let Some(text) = ui.clipboard_text()
            {
                input.push_str(&text);
            }
        }
        Some("repl.action.find") => ui.focus(filter),
        _ => {}
    }
    false
}

#[test]
fn output_owns_its_clipboard_target_and_ungrouped_clear_action() {
    let _frame = crate::menus::when_eval::enter_menu_context(MenuWhenEnv::default());
    let commands = |tasks: &TasksUiState| {
        let mut routes = vec![];
        let mut menu = crate::vsc_ui::VscMenuBuilder::new();
        output_menu(&mut menu, tasks, None, &mut routes);
        routes.into_iter().map(|(_, id)| id).collect::<Vec<_>>()
    };
    let expected = [
        "editor.action.clipboardCopyAction",
        "workbench.action.showCommands",
        "workbench.output.action.clearOutput",
    ];
    struct CopyOutput(TasksUiState);
    impl cpui::App for CopyOutput {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.copy_text("previous");
            copy_output(ui, &self.0);
        }
    }
    let mut target = cpui::Offscreen::with_fonts(32., 32., 1., &cpui_test::fonts()).unwrap();
    let mut ctx = cpui::Context::new(cpui::Theme::dark());
    let mut copy = |app: &mut CopyOutput| ctx.frame(&mut target, app).clipboard;
    let mut app = CopyOutput(TasksUiState::default());
    assert_eq!(commands(&app.0), expected);
    assert_eq!(copy(&mut app).as_deref(), Some("previous"));
    app.0.output_lines.push(crate::refactor::TaskOutputEntry {
        stream: rscode_workspace::TaskStream::Stdout,
        text: "hello".into(),
    });
    assert_eq!(commands(&app.0), expected);
    assert_eq!(copy(&mut app).as_deref(), Some("hello"));
    app.0.filter_text = "missing".into();
    assert_eq!(commands(&app.0), expected);
    assert_eq!(copy(&mut app).as_deref(), Some("previous"));
    app.0.filter_text.clear();
    app.0.active_channel = "Git".into();
    assert_eq!(commands(&app.0), ["workbench.action.showCommands"]);
}

#[test]
fn console_copy_preserves_the_clipboard_when_empty_and_paste_requires_input() {
    for cmd in ["debug.replCopy", "workbench.debug.action.copyAll"] {
        assert_eq!(console_action(cmd, false), Some((cmd, true)));
    }
    let paste = "debug.replPaste";
    for editable in [false, true] {
        assert_eq!(console_action(paste, editable), Some((paste, editable)));
    }

    struct CopyConsole(Vec<DebugOutputLine>, bool);
    impl cpui::App for CopyConsole {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.copy_text("previous");
            copy_console(ui, &self.0, self.1);
        }
    }
    let mut target = cpui::Offscreen::with_fonts(32., 32., 1., &cpui_test::fonts()).unwrap();
    let mut ctx = cpui::Context::new(cpui::Theme::dark());
    let mut copy = |app: &mut CopyConsole| ctx.frame(&mut target, app).clipboard;
    for (all, expected) in [(false, "two"), (true, "one\ntwo")] {
        let mut app = CopyConsole(vec![], all);
        assert_eq!(copy(&mut app).as_deref(), Some("previous"));
        app.0.extend(["one", "two"].map(|text| DebugOutputLine {
            kind: crate::debug::DebugOutputKind::Stdout,
            text: text.into(),
        }));
        assert_eq!(copy(&mut app).as_deref(), Some(expected));
    }
}
