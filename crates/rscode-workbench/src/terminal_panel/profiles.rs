//! terminalMenus.ts getTerminalActionBarArgs and terminalPlatformConfiguration.ts.
//! Discover installed shells off-thread. Never source an executable from workspace settings.

use std::sync::{Arc, OnceLock};

use cpui::{Response, Ui};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};
use serde_json::Value;

use super::TerminalPanelAction as Action;
use crate::WorkbenchApp;
use crate::menus::{MenuId, global_menu_registry, vsc_menu_item_for_cmd};
use crate::vsc_ui::{VscMenuBuilder, vsc_dropdown_menu_on_press};

#[derive(Clone, Debug)]
pub(crate) struct Shell {
    pub name: String,
    ai: bool,
    pub path: String,
    pub args: Vec<String>,
}

pub(crate) type Profiles = Arc<OnceLock<Vec<Shell>>>;

impl WorkbenchApp {
    pub(crate) fn discover_terminal_profiles(&mut self) {
        if self.terminal_split.profiles.is_some() {
            return;
        }
        let key = if cfg!(windows) {
            "terminal.integrated.profiles.windows"
        } else if cfg!(target_os = "macos") {
            "terminal.integrated.profiles.osx"
        } else {
            "terminal.integrated.profiles.linux"
        };
        let user = self.resolved_settings.user_raw().get(key).cloned();
        let profiles = Profiles::default();
        let worker = profiles.clone();
        let wake = self.make_wake_cb();
        if std::thread::Builder::new()
            .name("terminal-profiles".into())
            .spawn(move || {
                let _ = worker.set(installed(user.as_ref()));
                wake();
            })
            .is_ok()
        {
            self.terminal_split.profiles = Some(profiles);
        }
    }

    pub(crate) fn launch_terminal_profile(&mut self, index: usize, split: bool) {
        let Some(profile) = self
            .terminal_split
            .profiles
            .as_deref()
            .and_then(OnceLock::get)
            .and_then(|profiles| profiles.get(index))
            .cloned()
        else {
            return;
        };
        let parent = split
            .then(|| self.panel_terminal_idx())
            .flatten()
            .map(|index| self.terminals[index].id);
        self.spawn_terminal_internal(parent, Some(profile));
    }
}

fn installed(user: Option<&Value>) -> Vec<Shell> {
    let search = std::env::var_os("PATH").unwrap_or_default();
    let mut out = Vec::new();
    let programs: &[&str] = if cfg!(windows) {
        &["pwsh.exe", "powershell.exe", "cmd.exe"]
    } else {
        &["bash", "zsh", "fish", "tmux", "pwsh"]
    };
    for &program in programs {
        let name = program.trim_end_matches(".exe");
        if user.is_some_and(|s| s.get(name).is_some()) {
            continue;
        }
        let Some(path) = std::env::split_paths(&search)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(program))
            .find(|p| executable(p))
        else {
            continue;
        };
        let login = cfg!(target_os = "macos") && matches!(program, "bash" | "zsh" | "fish");
        out.push(Shell {
            name: name.into(),
            ai: false,
            path: path.to_string_lossy().into_owned(),
            args: if login { vec!["-l".into()] } else { Vec::new() },
        });
    }
    if let Some(map) = user.and_then(Value::as_object) {
        for (name, entry) in map {
            let Some(path) = entry.get("path").and_then(Value::as_str) else {
                continue;
            };
            if !std::path::Path::new(path).is_absolute() || !executable(std::path::Path::new(path))
            {
                continue;
            }
            let args = entry
                .get("args")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect();
            let name = name.replace(['\n', '\t', '\r'], "");
            let lower = name.to_ascii_lowercase();
            out.push(Shell {
                name,
                ai: lower.contains("copilot") || lower.contains("claude"),
                path: path.into(),
                args,
            });
        }
    }
    // terminalMenus.ts:854–864,918. Keep discovery order inside both groups.
    out.sort_by_key(|profile| !profile.ai);
    out
}

fn executable(path: &std::path::Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    meta.is_file()
}

pub(super) fn dropdown(
    ui: &mut Ui<'_>,
    response: &Response,
    profiles: &[Shell],
    keymap: &KeychordMachine,
    ctx: WhenContext,
) -> Action {
    let mut routes = Vec::new();
    let picked = vsc_dropdown_menu_on_press(ui, response, |menu| {
        for (label, cmd, act) in [
            ("New Terminal", CommandId::TERMINAL_NEW, Action::NewTerminal),
            (
                "Split Terminal",
                CommandId::TERMINAL_SPLIT,
                Action::SplitTerminal(None),
            ),
        ] {
            let id = vsc_menu_item_for_cmd(menu, label, Some(cmd), keymap, ctx, true);
            routes.push((id, act));
            // terminalMenus.ts:844 contributes this built-in action before Split.
            // The desktop host has no auxiliary-window target yet.
            if cmd == CommandId::TERMINAL_NEW {
                menu.item("New Terminal Window").disabled(true);
            }
        }
        if !profiles.is_empty() {
            menu.separator();
            let mut add = |menu: &mut VscMenuBuilder, split: bool| {
                for (index, profile) in profiles.iter().enumerate() {
                    if !split && index > 0 && !profile.ai && profiles[index - 1].ai {
                        menu.separator();
                    }
                    let id = menu.item(&profile.name).id();
                    routes.push((id, Action::LaunchProfile { index, split }));
                }
            };
            add(menu, false);
            menu.submenu("Split Terminal with Profile", |sub| add(sub, true));
        }
        menu.separator();
        crate::menus::builders::append_commands(
            menu,
            MenuId::TerminalNewDropdownContext,
            &crate::menus::MenuWhenEnv::from_when_context(ctx).with_view("terminal"),
            |id| {
                Some((match id {
                    "workbench.action.terminal.openSettings" => Action::ProfileSettings,
                    "workbench.action.terminal.selectDefaultShell" => Action::SelectProfile,
                    "workbench.action.tasks.runTask" => Action::RunTask,
                    "workbench.action.tasks.configureTaskRunner" => Action::ConfigureTasks,
                    _ => return None,
                }, true))
            },
            &mut routes,
        );
    });
    routes
        .into_iter()
        .find_map(|(id, a)| (Some(id) == picked).then_some(a))
        .unwrap_or(Action::None)
}

pub(super) fn empty_tabs_menu(
    ui: &mut Ui<'_>,
    resp: &Response,
    keymap: &KeychordMachine,
    ctx: WhenContext,
    on_right: bool,
) -> Option<Action> {
    let mut routes = Vec::new();
    let picked = crate::vsc_ui::vsc_context_menu(ui, resp, |menu| {
        for e in global_menu_registry().entries_for(MenuId::TerminalTabEmptyAreaContext) {
            if e.command_id == CommandId::TERMINAL_NEW.0 {
                let id = vsc_menu_item_for_cmd(menu, "New Terminal", Some(CommandId::TERMINAL_NEW), keymap, ctx, true);
                routes.push((id, Action::NewTerminal));
            } else {
                menu.item(&e.title_key).disabled(true);
            }
        }
        // terminalTabbedView.ts:582–592 appends the two live layout actions.
        menu.separator();
        let label = if on_right { "Move Tabs Left" } else { "Move Tabs Right" };
        routes.push((menu.item(label).id(), Action::MoveTabs));
        routes.push((menu.item("Hide Tabs").id(), Action::HideTabs));
    });
    routes
        .into_iter()
        .find_map(|(id, a)| (Some(id) == picked).then_some(a))
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    #[test]
    fn user_profiles_can_mask_defaults_and_supply_separate_arguments() {
        let user = serde_json::json!({"bash":null,"my shell":{"path":"/bin/sh","args":["-l"]},"relative":{"path":"./sh"}});
        let found = installed(Some(&user));
        assert!(
            found
                .iter()
                .all(|p| p.name != "bash" && p.name != "relative")
        );
        let own = found.iter().find(|p| p.name == "my shell").unwrap();
        assert_eq!(own.args, ["-l"]);
    }
}
