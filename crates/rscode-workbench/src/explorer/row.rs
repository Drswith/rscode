//! Shared workbench list hit routing. cpui's children_with_response() captures
//! clicks even on purely decorative slots. VS Code listView.ts delegates those
//! to the list row, while actionbar.ts consumes events on its own buttons.
use crate::menus::{MenuId, MenuWhenEnv, builders::append_commands};
use crate::vsc_ui::floating_menu::{is_context_menu_open, vsc_context_menu};
use cpui::{Response, Ui};

#[derive(Default)]
pub(crate) struct RowInteraction {
    delegate: Option<Response>,
    pub(crate) on_action: bool,
}

impl RowInteraction {
    // scm.css:372-389 and searchview.css show inline actions only on the
    // focused or hovered row. Remember the container, not the last child.
    pub(crate) fn reveal(ui: &mut Ui<'_>, key: u64, focused: bool) -> bool {
        focused || ui.local_mut(("row-actions", key), || false, |v| *v)
    }

    pub(crate) fn track(&self, ui: &mut Ui<'_>, key: u64, row: &Response) {
        let show = row.hovered() || self.on_action || is_context_menu_open(row.id());
        if ui.local_mut(
            ("row-actions", key),
            || false,
            |v| std::mem::replace(v, show),
        ) != show
        {
            ui.request_repaint();
        }
    }

    /// A layout probe for an icon or twistie is not a separate action. Keep its
    /// menu owner alive even as the mouse crosses from that slot to the menu.
    pub(crate) fn decoration(&mut self, r: Response) -> cpui::Rect {
        if r.clicked()
            || r.double_clicked()
            || r.secondary_clicked()
            || is_context_menu_open(r.id())
        {
            self.delegate = Some(r);
        }
        r.rect()
    }

    pub(crate) fn target(&self, row: Response) -> Response {
        self.delegate.unwrap_or(row)
    }

    /// actionbar.css reserves a 16px codicon plus 2px padding on each side.
    /// Drive the hit boxes and toolbar context menu from the same ordered actions.
    pub(crate) fn toolbar<const N: usize>(
        &mut self,
        ui: &mut Ui<'_>,
        group: &'static str,
        actions: [(&'static str, &'static str, &'static str, &'static str); N],
        icons: &rscode_theme::VsCodeIconTheme,
        fonts: crate::WorkbenchFontKinds,
        color: cpui::Color,
    ) -> Option<&'static str> {
        let bar = crate::vsc_ui::action::Toolbar::new(ui, group, actions.map(|a| a.0))
            .with_titles(actions.map(|a| a.1));
        let mut clicked = None;
        for (i, (command, title, icon, fallback)) in actions.into_iter().enumerate() {
            if !bar.visible(i) {
                continue;
            }
            let (_, button) = ui
                .container(cpui::Style::row().size(20, 20).rounded(3).center())
                .hover(|s| s.bg(crate::vsc_ui::VscPalette::current().toolbar_hover_bg))
                .children_with_response(|ui| {
                    crate::render_codicon(ui, icons, fonts, icon, fallback, 16., color);
                });
            if button.hovered() {
                ui.set_cursor(cpui::CursorIcon::Pointer);
            }
            self.action(ui, &button, title);
            if bar.attach(ui, &button, i) {
                clicked = Some(command);
            }
        }
        clicked
    }

    pub(crate) fn action(&mut self, ui: &mut Ui<'_>, r: &Response, tip: &str) -> bool {
        self.on_action |= r.hovered() || is_context_menu_open(r.id());
        crate::vsc_ui::action::bind(ui, r, "", tip);
        r.clicked()
    }
}

/// Only expose commands wired for this row. Labels and ordering come from the
/// pinned workbench registry, including context-specific command contributions.
pub(crate) fn row_menu(
    ui: &mut Ui<'_>,
    r: &Response,
    menu: MenuId,
    applicable: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    let view = match menu {
        MenuId::DebugWatchContext => "workbench.debug.watchesView",
        MenuId::DebugBreakpointsContext => "workbench.debug.breakPointsView",
        MenuId::ScmHistoryItemChangeContext => "workbench.scm.history",
        _ => return None,
    };
    row_menu_with_env(
        ui,
        r,
        menu,
        MenuWhenEnv::for_context_menu().with_view(view),
        applicable,
    )
}

pub(crate) fn row_menu_with_env(
    ui: &mut Ui<'_>,
    r: &Response,
    menu: MenuId,
    env: MenuWhenEnv,
    applicable: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    let mut routes = Vec::new();
    let selected = vsc_context_menu(ui, r, |builder| {
        append_commands(
            builder,
            menu,
            &env,
            |id| applicable(id).then_some((id, true)),
            &mut routes,
        );
    })?;
    routes
        .into_iter()
        .find_map(|(item, id)| (selected == item).then_some(id))
}
