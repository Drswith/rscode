//! sidebarPart.ts and auxiliaryBarPart.ts add shared layout commands after
//! the current container's view actions. Title buttons take precedence.
use crate::{
    SideBarLocation, WorkbenchApp,
    debug::DebugSessionStatus,
    nls::keys,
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
            // viewDescriptorService.ts keeps the last visible view checked and disabled.
            let single = match view {
                Some(ViewContainerId::Search) => Some(keys::VIEW_SEARCH),
                Some(ViewContainerId::RunAndDebug)
                    if self.debug.shows_welcome()
                        && self.debug.status == DebugSessionStatus::Idle
                        && self.debug.breakpoints.is_empty() => Some(keys::DEBUG_RUN),
                _ => None,
            };
            if let Some(key) = single {
                menu.item(self.nls_catalog.lookup_plain(key)).checked(true).disabled(true);
                menu.separator();
            } else if view == Some(&ViewContainerId::Explorer) {
                panes = self.explorer_panes.visibility_entries(
                    menu, &self.view_containers, self.explorer_has_folders(), None,
                );
                menu.separator();
            } else if view == Some(&ViewContainerId::Extensions) && self.extensions.search_query.trim().is_empty() {
                self.extensions.section_menu(menu, None, &mut sections);
                menu.separator();
            }
            if let Some(view) = view
                && let Some(reset) = view.reset_location_entry(menu, ViewSlot::PrimarySideBar)
            {
                reloc.push(reset);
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
                // Detached panes retain their per-view actions on the standalone title.
                if view.is_some_and(|id| !id.show_in_activity_bar()) {
                    menu.separator();
                    view_containers::relocation_entries(menu, ViewSlot::PrimarySideBar, &mut reloc);
                }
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
