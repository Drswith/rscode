use super::{ViewContainerId, ViewRelocationAction, ViewSlot};
use crate::{PanelTab, WorkbenchApp};

impl WorkbenchApp {
    /// Relocates `id` to `target`, opens `target`, and syncs legacy `activity_view`/`panel_tab`.
    pub fn move_view_to_slot(&mut self, id: ViewContainerId, target: ViewSlot) {
        self.view_containers.move_to_slot(id.clone(), target);
        match target {
            ViewSlot::PrimarySideBar => {
                self.side_bar_visible = true;
                if let Some(av) = id.to_activity_view() {
                    self.activity_view = av;
                }
            }
            ViewSlot::SecondarySideBar => {
                self.auxiliary_bar_visible = true;
            }
            ViewSlot::Panel => {
                self.panel_visible = true;
                if let Some(pt) = id.to_panel_tab() {
                    self.panel_tab = pt;
                    self.terminal_focused = pt == PanelTab::Terminal;
                    if pt == PanelTab::Terminal {
                        self.ensure_terminal_for_panel();
                        self.focus_terminal_pending = true;
                    }
                }
            }
        }
        self.sync_legacy_view_fields_from_registry();
    }

    /// Restores every view container to its default slot and ordering.
    pub fn reset_view_locations(&mut self) {
        self.view_containers.reset_defaults();
        self.sync_legacy_view_fields_from_registry();
    }

    /// Activates `id` and ensures whichever slot currently owns it is visible.
    pub(crate) fn reveal_view_slot(&mut self, id: &ViewContainerId) {
        self.view_containers.set_active(id);
        match self.view_containers.slot_of(id) {
            ViewSlot::PrimarySideBar => self.side_bar_visible = true,
            ViewSlot::SecondarySideBar => self.auxiliary_bar_visible = true,
            ViewSlot::Panel => self.panel_visible = true,
        }
    }

    /// Keeps legacy `activity_view` and `panel_tab` synchronized with `view_containers`.
    pub(crate) fn sync_legacy_view_fields_from_registry(&mut self) {
        if let Some(av) = self
            .view_containers
            .active_view(ViewSlot::PrimarySideBar)
            .and_then(ViewContainerId::to_activity_view)
        {
            self.activity_view = av;
        }
        if let Some(pt) = self
            .view_containers
            .active_view(ViewSlot::Panel)
            .and_then(ViewContainerId::to_panel_tab)
        {
            self.panel_tab = pt;
        }
        self.view_containers
            .mark_legacy_synced(self.activity_view, self.panel_tab);
    }

    /// Applies a [`ViewRelocationAction`] emitted by any header/tab/Activity Bar context menu.
    pub(crate) fn apply_view_relocation_action(
        &mut self,
        id: &ViewContainerId,
        action: ViewRelocationAction,
    ) {
        match action {
            ViewRelocationAction::None => {}
            ViewRelocationAction::MoveTo(target) => self.move_view_to_slot(id.clone(), target),
            ViewRelocationAction::ResetLocations => self.reset_view_locations(),
        }
    }
}
