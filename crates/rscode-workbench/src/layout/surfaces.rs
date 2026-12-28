//! Read-only editor and REPL surfaces from output.contribution.ts and repl.ts.
//! The same routing applies with or without a running task / debug session.

use crate::debug::DebugOutputLine;
use crate::menus::{MenuId, global_menu_registry};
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

/// Returns whether the command palette should open.
pub(crate) fn output(ui: &mut Ui<'_>, body: &Response, tasks: &mut TasksUiState) -> bool {
    if body.hovered() {
        ui.set_cursor(CursorIcon::Text);
    }
    let mut routes = Vec::new();
    let picked = vsc_context_menu(ui, body, |m| {
        let entries = global_menu_registry();
        for cmd in [
            "editor.action.clipboardCopyAction",
            "workbench.action.showCommands",
            "workbench.output.action.clearOutput",
        ] {
            if let Some(e) = entries
                .entries_for(MenuId::EditorContext)
                .find(|e| e.command_id == cmd)
            {
                if !routes.is_empty() {
                    m.separator();
                }
                let disabled = cmd != "workbench.action.showCommands"
                    && (tasks.selected_channel() != "Tasks" || tasks.output_lines.is_empty());
                routes.push((m.item(&e.title_key).disabled(disabled).id(), cmd));
            }
        }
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
        let mut group = "";
        for e in global_menu_registry().entries_for(MenuId::DebugConsoleContext) {
            if !group.is_empty() && group != e.group {
                m.separator();
            }
            group = &e.group;
            let command = e.command_id.as_str();
            let enabled = match command {
                "debug.replPaste" => input.is_some(),
                "debug.replCopy" | "workbench.debug.action.copyAll" => !output.is_empty(),
                "workbench.debug.panel.action.clearReplAction" => true,
                _ => false,
            };
            routes.push((m.item(&e.title_key).disabled(!enabled).id(), command));
        }
        m.separator();
        routes.push((m.item("Debug Console: Focus Find").id(), "debug.replFind"));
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
        Some("debug.replFind") => ui.focus(filter),
        _ => {}
    }
    false
}

pub(crate) fn readonly_prompt(ui: &mut Ui<'_>, prompt: &Response) {
    if prompt.hovered() {
        ui.set_cursor(CursorIcon::Text);
    }
    // repl.ts makes the placeholder read-only until a session exists.
    vsc_context_menu(ui, prompt, |menu| {
        for label in ["Undo", "Redo", "Copy", "Select All"] {
            menu.item(label).disabled(true);
        }
    });
}
