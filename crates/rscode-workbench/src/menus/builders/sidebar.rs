//! sidebarPart.ts and auxiliaryBarPart.ts add shared layout commands after
//! the current container's view actions. Title buttons take precedence.
use crate::{
    SideBarLocation, WorkbenchApp,
    explorer::ExplorerPaneId,
    menus::{ChromeContextAction, MenuId, SubmenuId, global_menu_registry},
    view_containers::{self, ViewContainerId, ViewSlot},
    vsc_ui::vsc_context_menu_with_extra_trigger,
};
use cpui::{Response, Ui};
use rscode_workspace::CommandId;

impl WorkbenchApp {
    pub(crate) fn sidebar_context(
        &mut self,
        ui: &mut Ui<'_>,
        header: &Response,
        view: Option<&ViewContainerId>,
    ) {
        let inside = ui.input().secondary
            && ui
                .pointer()
                .is_some_and(|(x, y)| header.rect().contains(x, y));
        let mut routes = Vec::new();
        let mut panes = Vec::new();
        let mut sections = Vec::new();
        let mut reloc = Vec::new();
        let chosen = vsc_context_menu_with_extra_trigger(ui, header, inside, |menu| {
            if view == Some(&ViewContainerId::Explorer) {
                for pane in ExplorerPaneId::ALL {
                    let id = menu
                        .item(pane.menu_label())
                        .checked(self.explorer_panes.is_visible(pane))
                        .id();
                    panes.push((id, pane));
                }
                menu.separator();
            }
            if view == Some(&ViewContainerId::Extensions) && self.extensions.search_query.trim().is_empty() {
                self.extensions.section_menu(menu, None, &mut sections);
                menu.separator();
            }
            if let Some(entry) = global_menu_registry()
                .entries_for(MenuId::ActivityBarContext)
                .find(|e| e.submenu_id == Some(SubmenuId::ActivityBarPositionMenu))
            {
                super::chrome::position_menu(menu, &entry.title_key, &mut routes);
            }
            let primary = view.is_some();
            let label = match (primary, self.side_bar_location == SideBarLocation::Right) {
                (true, true) => "Move Primary Side Bar Left",
                (true, false) => "Move Primary Side Bar Right",
                (false, true) => "Move Secondary Side Bar Right",
                (false, false) => "Move Secondary Side Bar Left",
            };
            routes.push((menu.item(label).id(), ChromeContextAction::MoveSideBar));
            if primary {
                routes.push((
                    menu.item("Hide Primary Side Bar").id(),
                    ChromeContextAction::ToggleSideBar,
                ));
                menu.separator();
                view_containers::relocation_entries(menu, ViewSlot::PrimarySideBar, &mut reloc);
            } else {
                routes.push((
                    menu.item("Hide Secondary Side Bar").id(),
                    ChromeContextAction::FocusView(CommandId::TOGGLE_AUXILIARY_BAR),
                ));
            }
        });
        let Some(id) = chosen else { return };
        if let Some((_, cmd)) = routes.into_iter().find(|(i, _)| *i == id) {
            self.apply_chrome_context_action(cmd);
        } else if let Some((_, pane)) = panes.into_iter().find(|(i, _)| *i == id) {
            self.explorer_panes.toggle_visible(pane);
        } else if let Some((_, section)) = sections.into_iter().find(|(i, _)| *i == id) {
            self.extensions.toggle_section(section);
        } else if let Some(view) = view
            && let Some((_, act)) = reloc.into_iter().find(|(i, _)| *i == id)
        {
            self.apply_view_relocation_action(view, act);
        }
    }
}
