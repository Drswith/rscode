//! Read-only editor and REPL surfaces from output.contribution.ts and repl.ts.
//! The same routing applies with or without a running task / debug session.

use crate::debug::DebugOutputLine;
use crate::menus::{MenuId, MenuWhenEnv, builders::append_commands};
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
    routes: &mut Vec<(usize, &'static str)>,
) {
    // Output owns a read-only editor independently of the selected document.
    let mut env = MenuWhenEnv::for_context_menu().with_view("workbench.panel.output");
    env.editor_buffer = true;
    env.editor_read_only = true;
    env.editor_writable = false;
    env.empty_selection_clipboard = true;
    let tasks_channel = tasks.selected_channel() == "Tasks";
    append_commands(
        m,
        MenuId::EditorContext,
        &env,
        |cmd| {
            let enabled = match cmd {
                "editor.action.clipboardCopyAction" => {
                    tasks_channel
                        && tasks
                            .output_lines
                            .iter()
                            .any(|line| contains(&line.text, tasks.filter_text.trim()))
                }
                "workbench.output.action.clearOutput" => {
                    tasks_channel
                        && (!tasks.output_lines.is_empty() || tasks.exit_summary.is_some())
                }
                "workbench.action.showCommands" => true,
                _ => return None,
            };
            Some((cmd, enabled))
        },
        routes,
    );
}

/// Returns whether the command palette should open.
pub(crate) fn output(ui: &mut Ui<'_>, body: &Response, tasks: &mut TasksUiState) -> bool {
    if body.hovered() {
        ui.set_cursor(CursorIcon::Text);
    }
    let mut routes = Vec::new();
    let picked = vsc_context_menu(ui, body, |m| {
        output_menu(m, tasks, &mut routes);
    });
    match routes
        .into_iter()
        .find_map(|(id, c)| (Some(id) == picked).then_some(c))
    {
        Some("workbench.action.showCommands") => return true,
        Some("workbench.output.action.clearOutput") => tasks.clear_output(),
        Some("editor.action.clipboardCopyAction") => copy_lines(
            ui,
            tasks
                .output_lines
                .iter()
                .filter(|l| contains(&l.text, tasks.filter_text.trim()))
                .map(|l| l.text.as_str()),
        ),
        _ => {}
    }
    false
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
            |cmd| {
                let enabled = match cmd {
                    "debug.replPaste" => input.is_some(),
                    "debug.replCopy" | "workbench.debug.action.copyAll" => !output.is_empty(),
                    "workbench.debug.panel.action.clearReplAction" | "repl.action.find" => true,
                    _ => return None,
                };
                Some((cmd, enabled))
            },
            &mut routes,
        );
    });
    match routes
        .into_iter()
        .find_map(|(id, c)| (Some(id) == picked).then_some(c))
    {
        Some("workbench.debug.panel.action.clearReplAction") => return true,
        Some("workbench.debug.action.copyAll") => {
            copy_lines(ui, output.iter().map(|l| l.text.as_str()))
        }
        Some("debug.replCopy") => {
            if let Some(last) = output.last() {
                ui.copy_text(&last.text);
            }
        }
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
    let mut tasks = TasksUiState::default();
    tasks.output_lines.push(crate::refactor::TaskOutputEntry {
        stream: rscode_workspace::TaskStream::Stdout,
        text: "hello".into(),
    });
    let mut routes = vec![];
    let mut menu = crate::vsc_ui::VscMenuBuilder::new();
    output_menu(&mut menu, &tasks, &mut routes);
    assert_eq!(
        routes.iter().map(|(_, id)| *id).collect::<Vec<_>>(),
        [
            "editor.action.clipboardCopyAction",
            "workbench.action.showCommands",
            "workbench.output.action.clearOutput"
        ]
    );
}
