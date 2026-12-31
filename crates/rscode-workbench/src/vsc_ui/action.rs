//! WorkbenchToolBar (platform/actions/browser/toolbar.ts) binds context actions
//! to the command under the pointer, independently of the action's primary click.
mod navigation;
pub use navigation::inspect_toolbar_bounds;
pub(crate) use navigation::{
    blur, button, focus_group, focused_group, keyboard_activated, keyboard_focus, navigate,
    navigate_in, vertical_button,
};
use std::cell::RefCell;

use cpui::{Response, Side, Ui};
use rscode_workspace::{KeychordMachine, WhenContext};

use super::{VscHoverTooltip, floating_menu};
use crate::{CommandId, WorkbenchApp, menus::MenuWhenEnv};

#[derive(Default)]
struct Actions {
    nav: navigation::Navigation,
    toggled: Vec<(&'static str, &'static str)>,
    open: Option<Context>,
}

struct Context {
    id: cpui::Id,
    command: String,
    group: &'static str,
    buttons: Vec<(&'static str, &'static str, bool)>,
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
    default_hidden: [bool; N],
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
            default_hidden: [false; N],
            overflow: false,
        }
    }

    pub(crate) fn with_titles(mut self, labels: [&'static str; N]) -> Self {
        self.labels = Some(labels);
        self
    }

    pub(crate) fn with_hidden_by_default(mut self, hidden: [bool; N]) -> Self {
        self.default_hidden = hidden;
        self
    }

    pub(crate) fn with_overflow(mut self) -> Self {
        self.overflow = true;
        self
    }

    pub(crate) fn visible(&self, index: usize) -> bool {
        !self.commands[index].is_empty() && ACTIONS.with_borrow(|s| {
            self.default_hidden[index] == s.toggled.contains(&(self.group, self.commands[index]))
        })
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

    pub(crate) fn with_enabled(mut self, enabled: [bool; N]) -> Self {
        for (item, allowed) in self.enabled.iter_mut().zip(enabled) {
            *item &= allowed;
        }
        self
    }

    fn hidden_items(
        &self,
        menu: &mut super::VscMenuBuilder,
        bindings: Option<(&KeychordMachine, WhenContext)>,
    ) -> [Option<usize>; N] {
        std::array::from_fn(|i| {
            let label = self.labels?[i];
            if self.commands[i].is_empty() || self.visible(i) {
                return None;
            }
            let enabled = self.enabled(i);
            let id = match bindings {
                Some((keymap, ctx)) => crate::menus::vsc_menu_item_for_cmd(
                    menu, label, Some(CommandId(self.commands[i])), keymap, ctx, enabled,
                ),
                None => menu.item(label).disabled(!enabled).id(),
            };
            enabled.then_some(id)
        })
    }

    pub(crate) fn hidden_menu(&self, ui: &mut Ui<'_>, more: &Response) -> Option<&'static str> {
        self.attach_overflow(ui, more);
        let mut routes = [None; N];
        let chosen = floating_menu::vsc_dropdown_menu_on_press(ui, more, |menu| {
            routes = self.hidden_items(menu, None);
        })?;
        routes.iter().position(|id| *id == Some(chosen)).map(|i| self.commands[i])
    }

    // toolbar.ts:181–218. Hidden primary actions precede the ordinary secondary menu.
    // Return a toolbar index or a secondary menu id, never both.
    pub(crate) fn overflow_menu(
        &self,
        ui: &mut Ui<'_>,
        more: &Response,
        keymap: &KeychordMachine,
        ctx: WhenContext,
        secondary: impl FnOnce(&mut super::VscMenuBuilder),
    ) -> (Option<usize>, Option<usize>) {
        self.attach_overflow(ui, more);
        let mut routes = [None; N];
        let chosen = floating_menu::vsc_dropdown_menu(ui, more, |menu| {
            routes = self.hidden_items(menu, Some((keymap, ctx)));
            menu.separator();
            secondary(menu);
        });
        let hidden = chosen.and_then(|id| routes.iter().position(|route| *route == Some(id)));
        (hidden, chosen.filter(|_| hidden.is_none()))
    }

    // WorkbenchToolBar.getItemAction walks up from nested inputs and selects.
    pub(crate) fn attach_child(&self, ui: &mut Ui<'_>, resp: &Response, command: &'static str) {
        if ui.input().secondary
            && ui
                .pointer()
                .is_some_and(|(x, y)| resp.rect().contains(x, y))
        {
            self.open_target(ui, resp, command);
        }
    }

    fn attach_target(&self, ui: &mut Ui<'_>, resp: &Response, command: &str) {
        if resp.secondary_clicked() {
            self.open_target(ui, resp, command);
        }
    }

    fn open_target(&self, ui: &mut Ui<'_>, resp: &Response, command: &str) {
        if !floating_menu::open_action(ui, resp) {
            return;
        }
        use crate::menus::{MenuId, global_menu_registry};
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
                (id, title, self.default_hidden[i])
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
        toggled: &[(&str, &str)],
        routes: &mut Vec<(usize, Choice)>,
    ) {
        let visible = |cmd, hidden| toggled.contains(&(self.group, cmd)) == hidden;
        let last = !self.overflow
            && self
                .buttons
                .iter()
                .filter(|&&(cmd, _, hidden)| visible(cmd, hidden))
                .count()
                <= 1;
        let target = self.buttons.iter().find(|(cmd, _, _)| *cmd == self.command);
        // toolbar.ts:233–285 keeps Configure and Hide together above one separator.
        if !self.command.is_empty() && !self.command.starts_with("submenuitem.") {
            let enabled = self.buttons.is_empty() || target.is_some();
            let configure = menu.item("Configure Keybinding").disabled(!enabled);
            if enabled {
                routes.push((configure.id(), Choice::Configure));
            }
        }
        if self.buttons.is_empty() {
            return;
        }
        if let Some(&(cmd, label, _)) = target {
            let hide = menu.item(format!("Hide '{label}'")).disabled(last);
            if !last {
                routes.push((hide.id(), Choice::Toggle(cmd)));
            }
        } else {
            menu.item("Hide").disabled(true);
        }
        menu.separator();
        for &(cmd, title, hidden) in &self.buttons {
            let checked = visible(cmd, hidden);
            let disabled = checked && last;
            let id = menu.item(title).checked(checked).disabled(disabled).id();
            if !disabled {
                routes.push((id, Choice::Toggle(cmd)));
            }
        }
        if toggled.iter().any(|(group, _)| *group == self.group) {
            menu.separator();
            routes.push((menu.item("Reset Menu").id(), Choice::Reset));
        }
    }
}

pub(crate) fn configure_keybinding(app: &mut WorkbenchApp, command: String) {
    app.open_keybindings_editor();
    app.keybindings_editor.query = command;
    app.keybindings_editor.mark_dirty();
    crate::focus_zone::claim_zone(crate::focus_zone::FocusZone::Keybindings);
}

pub(crate) fn finish(ui: &mut Ui<'_>, app: &mut WorkbenchApp) {
    let mut state = ACTIONS.take();
    if let Some(ctx) = state.open.take() {
        let mut routes = Vec::new();
        let choice = floating_menu::render_action(ui, ctx.id, |menu| {
            ctx.build(menu, &state.toggled, &mut routes);
        })
        .and_then(|id| {
            routes
                .into_iter()
                .find_map(|(i, choice)| (id == i).then_some(choice))
        });
        if let Some(choice) = choice {
            match choice {
                Choice::Configure => configure_keybinding(app, ctx.command),
                Choice::Toggle(cmd) => {
                    let key = (ctx.group, cmd);
                    if let Some(idx) = state.toggled.iter().position(|k| *k == key) {
                        state.toggled.swap_remove(idx);
                    } else {
                        state.toggled.push(key);
                    }
                }
                Choice::Reset => state.toggled.retain(|(group, _)| *group != ctx.group),
            }
            ui.request_repaint();
        } else if floating_menu::is_context_menu_open(ctx.id) {
            state.open = Some(ctx);
        }
    }
    state
        .nav
        .overlay("notifications.title", app.notifications.center_open);
    state.nav.finish(ui, app.quick_input_open);
    ACTIONS.with_borrow_mut(|s| s.nav.focus = state.nav.focus);
    ui.local_mut("toolbar-actions", Actions::default, |s| *s = state);
}
