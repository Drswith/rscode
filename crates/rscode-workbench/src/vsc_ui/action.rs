//! WorkbenchToolBar (platform/actions/browser/toolbar.ts) binds context actions
//! to the command under the pointer, independently of the action's primary click.
mod navigation;
pub(crate) use navigation::{
    blur, button, focus_group, focused_group, keyboard_activated, keyboard_focus, navigate,
    navigate_in, vertical_button,
};
use std::cell::RefCell;

use cpui::{Response, Side, Ui};

use super::{VscHoverTooltip, floating_menu};
use crate::{CommandId, WorkbenchApp, menus::MenuWhenEnv};

#[derive(Default)]
struct Actions {
    nav: navigation::Navigation,
    hidden: Vec<(&'static str, &'static str)>,
    open: Option<Context>,
}

struct Context {
    id: cpui::Id,
    command: String,
    group: &'static str,
    buttons: Vec<(&'static str, &'static str)>,
    overflow: bool,
}

thread_local! {
    // cpui locals are parent-scoped. The root shares visibility across virtualized
    // rows and keeps an open action alive after its hover button disappears.
    static ACTIONS: RefCell<Actions> = RefCell::default();
}

pub(crate) fn begin_frame(ui: &mut Ui<'_>) {
    ACTIONS.replace(ui.local_mut("toolbar-actions", Actions::default, std::mem::take));
    ACTIONS.with_borrow_mut(|state| state.nav.begin(ui));
}

pub(crate) fn bind(ui: &mut Ui<'_>, resp: &Response, command: &str, tooltip: &str) {
    if !tooltip.is_empty() {
        VscHoverTooltip::show_attached(ui, resp, tooltip, None::<&str>, Side::Bottom);
    }
    context(ui, resp, command);
}

pub(crate) fn context(ui: &mut Ui<'_>, resp: &Response, command: &str) {
    if !command.is_empty() && resp.secondary_clicked() && floating_menu::open_action(ui, resp) {
        ACTIONS.with_borrow_mut(|state| {
            state.open = Some(Context {
                id: resp.id(),
                command: command.to_owned(),
                group: "",
                buttons: Vec::new(),
                overflow: false,
            });
        });
    }
}

pub(crate) struct Toolbar<const N: usize> {
    group: &'static str,
    commands: [&'static str; N],
    enabled: [bool; N],
    labels: Option<[&'static str; N]>,
    overflow: bool,
}

impl<const N: usize> Toolbar<N> {
    pub(crate) fn new(_ui: &mut Ui<'_>, group: &'static str, commands: [&'static str; N]) -> Self {
        let env = MenuWhenEnv::for_context_menu();
        Self {
            group,
            commands,
            enabled: commands.map(|id| env.command_enabled(CommandId(id))),
            labels: None,
            overflow: false,
        }
    }

    pub(crate) fn with_titles(mut self, labels: [&'static str; N]) -> Self {
        self.labels = Some(labels);
        self
    }

    pub(crate) fn with_overflow(mut self) -> Self {
        self.overflow = true;
        self
    }

    pub(crate) fn visible(&self, index: usize) -> bool {
        ACTIONS.with_borrow(|s| !s.hidden.contains(&(self.group, self.commands[index])))
    }

    pub(crate) fn with_context(mut self, env: &MenuWhenEnv) -> Self {
        self.enabled = self.commands.map(|id| env.command_enabled(CommandId(id)));
        self
    }

    pub(crate) fn enabled(&self, index: usize) -> bool {
        self.enabled[index]
    }

    pub(crate) fn attach(&self, ui: &mut Ui<'_>, resp: &Response, index: usize) -> bool {
        self.attach_enabled(ui, resp, index, true)
    }

    pub(crate) fn attach_enabled(
        &self,
        ui: &mut Ui<'_>,
        resp: &Response,
        index: usize,
        enabled: bool,
    ) -> bool {
        self.attach_target(ui, resp, self.commands[index]);
        button(
            ui,
            resp,
            self.group,
            enabled && self.enabled(index) && self.visible(index),
        )
    }

    pub(crate) fn attach_overflow(&self, ui: &mut Ui<'_>, resp: &Response) {
        self.attach_target(ui, resp, "");
        button(ui, resp, self.group, true);
    }

    fn attach_target(&self, ui: &mut Ui<'_>, resp: &Response, command: &str) {
        use crate::menus::{MenuId, global_menu_registry};
        if !resp.secondary_clicked() || !floating_menu::open_action(ui, resp) {
            return;
        }
        let buttons = self
            .commands
            .iter()
            .enumerate()
            .filter(|(_, id)| !id.is_empty())
            .map(|(i, &id)| {
                let title = self.labels.map_or_else(
                    || {
                        global_menu_registry()
                            .entries_for(MenuId::ViewTitle)
                            .find(|e| e.command_id == id)
                            .map_or(id, |e| e.title_key.as_str())
                    },
                    |titles| titles[i],
                );
                (id, title)
            })
            .collect();
        ACTIONS.with_borrow_mut(|state| {
            state.open = Some(Context {
                id: resp.id(),
                command: command.to_owned(),
                overflow: self.overflow,
                group: self.group,
                buttons,
            });
        });
    }
}

enum Choice {
    Configure,
    Toggle(&'static str),
    Reset,
}

impl Context {
    fn build(
        &self,
        menu: &mut super::VscMenuBuilder,
        hidden: &[(&str, &str)],
        routes: &mut Vec<(usize, Choice)>,
    ) {
        let visible = |cmd| !hidden.contains(&(self.group, cmd));
        // toolbar.ts:249 prevents hiding the last button without an overflow menu.
        let last =
            !self.overflow && self.buttons.iter().filter(|(cmd, _)| visible(cmd)).count() <= 1;
        if self.command.is_empty() {
            menu.item("Hide").disabled(true);
        } else {
            routes.push((menu.item("Configure Keybinding").id(), Choice::Configure));
            let Some(&(target, label)) = self.buttons.iter().find(|(cmd, _)| *cmd == self.command)
            else {
                return;
            };
            menu.separator();
            let hide = menu.item(format!("Hide '{label}'")).disabled(last);
            if !last {
                routes.push((hide.id(), Choice::Toggle(target)));
            }
        }
        menu.separator();
        for &(cmd, title) in &self.buttons {
            let checked = visible(cmd);
            let disabled = checked && last;
            let id = menu.item(title).checked(checked).disabled(disabled).id();
            if !disabled {
                routes.push((id, Choice::Toggle(cmd)));
            }
        }
        if hidden.iter().any(|(group, _)| *group == self.group) {
            menu.separator();
            routes.push((menu.item("Reset Menu").id(), Choice::Reset));
        }
    }
}

pub(crate) fn finish(ui: &mut Ui<'_>, app: &mut WorkbenchApp) {
    let mut state = ACTIONS.take();
    if let Some(ctx) = state.open.take() {
        let mut routes = Vec::new();
        let choice = floating_menu::render_action(ui, ctx.id, |menu| {
            ctx.build(menu, &state.hidden, &mut routes);
        })
        .and_then(|id| {
            routes
                .into_iter()
                .find_map(|(i, choice)| (id == i).then_some(choice))
        });
        if let Some(choice) = choice {
            match choice {
                Choice::Configure => {
                    app.open_keybindings_editor();
                    app.keybindings_editor.query = ctx.command;
                    app.keybindings_editor.mark_dirty();
                    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
                }
                Choice::Toggle(cmd) => {
                    let key = (ctx.group, cmd);
                    if let Some(idx) = state.hidden.iter().position(|k| *k == key) {
                        state.hidden.swap_remove(idx);
                    } else {
                        state.hidden.push(key);
                    }
                }
                Choice::Reset => state.hidden.retain(|(group, _)| *group != ctx.group),
            }
            ui.request_repaint();
        } else if floating_menu::is_context_menu_open(ctx.id) {
            state.open = Some(ctx);
        }
    }
    state.nav.overlay("notifications.title", app.notifications.center_open);
    state.nav.finish(ui, app.quick_input_open);
    ACTIONS.with_borrow_mut(|s| s.nav.focus = state.nav.focus);
    ui.local_mut("toolbar-actions", Actions::default, |s| *s = state);
}
