use super::{ViewContainerId, ViewRelocationAction, ViewSlot};
use crate::{ExplorerPaneId, WorkbenchApp};

impl WorkbenchApp {
    /// Relocates `id` to `target`, opens `target`, and syncs legacy `activity_view`/`panel_tab`.
    pub fn move_view_to_slot(&mut self, id: ViewContainerId, target: ViewSlot) {
        self.view_containers.move_to_slot(id.clone(), target);
        self.finish_view_move(id);
    }

    /// Move a single pane, keeping any siblings in the original slot.
    pub fn detach_view_to_slot(&mut self, id: ViewContainerId, target: ViewSlot) {
        self.view_containers.detach(&id);
        self.move_view_to_slot(id, target);
    }

    /// Move a single pane into an existing container, including within the same slot.
    pub fn dock_view_in(&mut self, id: ViewContainerId, parent: ViewContainerId) {
        self.dock_view_at(id, parent, None);
    }

    pub(crate) fn dock_view_at(
        &mut self,
        id: ViewContainerId,
        parent: ViewContainerId,
        drop_after: Option<bool>,
    ) {
        let target = self.view_containers.slot_of(&parent);
        if !self.view_containers.views_in(target).contains(&parent)
            || !self.view_containers.is_container(&parent)
            || self.view_containers.container_of(&id) == &parent
        {
            return;
        }
        self.view_containers.detach(&id);
        let views = &mut self.view_containers;
        let members = views.views_in(target);
        let edge = match drop_after {
            Some(false) => members.iter().position(|v| views.container_of(v) == &parent),
            // Move View appends to the left of the panel owner, after earlier additions.
            None if target == ViewSlot::Panel && self.panel_location.is_horizontal() => {
                members.iter().position(|v| v == &parent)
            }
            _ => None,
        }
        .unwrap_or(members.len());
        views.move_to_slot_at(id.clone(), target, Some(edge));
        views.children.push((id.clone(), parent));
        self.finish_view_move(id);
    }

    pub(crate) fn finish_view_move(&mut self, id: ViewContainerId) {
        self.reveal_view_slot(&id);
        self.terminal_focused = id == ViewContainerId::Terminal;
        if self.terminal_focused {
            self.ensure_terminal_for_panel();
            self.focus_panel_terminal();
            self.focus_terminal_pending = true;
        }
        if id == ViewContainerId::Search {
            self.search_view.focus_query_pending = true;
        }
        self.sync_legacy_view_fields_from_registry();
    }

    /// Restores every view container to its default slot and ordering.
    pub fn reset_view_locations(&mut self) {
        self.view_containers.reset_defaults();
        if self.resolved_settings().workbench_enable_frozen_views() {
            self.view_containers.enable_frozen_views();
            let tree_ids = self.ext_ui.tree_views.iter().map(|view| view.view_id.clone()).collect::<Vec<_>>();
            self.view_containers.sync_extension_trees(&tree_ids);
        }
        self.sync_legacy_view_fields_from_registry();
    }

    fn explorer_pane(&self, id: &ViewContainerId) -> Option<ExplorerPaneId> {
        if self.view_containers.container_of(id) != &ViewContainerId::Explorer {
            return None;
        }
        match id {
            ViewContainerId::Outline => Some(ExplorerPaneId::Outline),
            ViewContainerId::Timeline => Some(ExplorerPaneId::Timeline),
            _ => None,
        }
    }

    /// Activates `id` and ensures whichever slot currently owns it is visible.
    pub(crate) fn reveal_view_slot(&mut self, id: &ViewContainerId) {
        if let Some(pane) = self.explorer_pane(id) {
            self.explorer_panes.set_visible(pane, true);
            self.explorer_panes.set_expanded(pane, true);
        }
        self.view_containers.collapsed.remove(id);
        self.view_containers.set_active(id);
        match self.view_containers.slot_of(id) {
            ViewSlot::PrimarySideBar => self.side_bar_visible = true,
            ViewSlot::SecondarySideBar => self.auxiliary_bar_visible = true,
            ViewSlot::Panel => self.panel_visible = true,
        }
    }

    pub(crate) fn hide_frozen_views(&mut self) {
        self.view_containers.restore_unfrozen_children();
        if self.view_containers.active_primary.is_frozen() {
            self.view_containers.set_active(&ViewContainerId::Explorer);
            self.activity_view = crate::ActivityView::Explorer;
        }
        if self.view_containers.active_secondary.as_ref().is_some_and(|id| id.is_frozen()) {
            self.view_containers.active_secondary = None;
            self.auxiliary_bar_visible = false;
        }
        if self.view_containers.active_panel.is_frozen() {
            self.view_containers.set_active(&ViewContainerId::Terminal);
            self.panel_tab = crate::PanelTab::Terminal;
            self.terminal_focused = true;
        }
    }

    // Restored selections can predate the setting, including the panel's inline console.
    pub(crate) fn visible_active_view(&self, slot: ViewSlot) -> Option<&ViewContainerId> {
        let views = &self.view_containers;
        views.active_view(slot).filter(|id| self.view_container_visible(id)).or_else(|| {
            views.views_in(slot).iter().find(|id| views.is_container(id) && self.view_container_visible(id))
        })
    }

    pub(crate) fn view_visible(&self, id: &ViewContainerId) -> bool {
        let views = &self.view_containers;
        let slot = views.slot_of(id);
        let visible = match slot {
            ViewSlot::PrimarySideBar => self.side_bar_visible,
            ViewSlot::SecondarySideBar => self.auxiliary_bar_visible,
            ViewSlot::Panel => self.panel_visible,
        };
        if !visible || !self.view_container_visible(id) || views.collapsed.contains(id) {
            return false;
        }
        if let Some(pane) = self.explorer_pane(id)
            && !(self.explorer_panes.is_visible(pane) && self.explorer_panes.is_expanded(pane))
        {
            return false;
        }
        // Commands can query WhenContext before the next frame syncs legacy selections.
        let pending = [
            (views.last_synced_panel != Some(self.panel_tab))
                .then(|| ViewContainerId::from_panel_tab(self.panel_tab)),
            (views.last_synced_activity != Some(self.activity_view))
                .then(|| ViewContainerId::from_activity_view(self.activity_view)),
        ];
        let active = pending.iter().flatten().find(|view| views.slot_of(view) == slot)
            .map(|view| views.container_of(view))
            .or_else(|| self.visible_active_view(slot));
        active == Some(views.container_of(id))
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
