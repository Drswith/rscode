use super::{ExtensionHostEvent, ExtensionUiState, PureCpuExtensionUiOp, WorkbenchApp};

impl ExtensionUiState {
    pub(super) fn disable_command_links(&mut self, owner: Option<&str>) {
        for item in &mut self.status_bar_items {
            if owner.is_none_or(|id| id == item.plugin_id) {
                item.command = None;
            }
        }
        for view in &mut self.tree_views {
            if owner.is_none_or(|id| id == view.plugin_id) {
                for row in &mut view.rows {
                    row.command = None;
                }
            }
        }
    }
}

impl WorkbenchApp {
    /// Keep contributions visible even when the emitting instance cannot handle clicks.
    pub(super) fn observe_extension_command(
        &mut self,
        event: &mut ExtensionHostEvent,
        handler: bool,
    ) {
        match event {
            ExtensionHostEvent::UiOp { op, .. } if !handler => {
                match op {
                    PureCpuExtensionUiOp::UpsertStatusBarItem { command, .. } => *command = None,
                    PureCpuExtensionUiOp::PublishTreeViewRows { rows, .. } => {
                        for row in rows {
                            row.command = None;
                        }
                    }
                    _ => {}
                }
                return;
            }
            ExtensionHostEvent::UiOp {
                op: PureCpuExtensionUiOp::RegisterCommand { id, .. },
                ..
            } if self
                .commands
                .resolve_id(id)
                .and_then(|id| self.commands.get(id))
                .is_some_and(|desc| desc.category != "Extension") =>
            {
                return;
            }
            ExtensionHostEvent::PluginLoaded { plugin_id }
            | ExtensionHostEvent::PluginUnloaded { plugin_id }
            | ExtensionHostEvent::PluginQuarantined { plugin_id, .. }
            | ExtensionHostEvent::InvocationFailed { plugin_id, .. } => {
                self.ext_ui.disable_command_links(Some(plugin_id));
            }
            _ => {}
        }
        self.extensions.observe_menu_command_event(event);
    }
}

impl crate::extensions::ExtensionsState {
    /// A load can replace a module under the same ID, invalidating its previous commands.
    pub(crate) fn observe_menu_command_event(&mut self, event: &ExtensionHostEvent) {
        match event {
            ExtensionHostEvent::UiOp {
                plugin_id,
                op: PureCpuExtensionUiOp::RegisterCommand { id, .. },
            } => {
                if self.menu_command_owners.get(id) != Some(plugin_id) {
                    self.menu_command_owners
                        .insert(id.clone(), plugin_id.clone());
                    self.menu_command_revision += 1;
                }
            }
            ExtensionHostEvent::PluginLoaded { plugin_id }
            | ExtensionHostEvent::PluginUnloaded { plugin_id }
            | ExtensionHostEvent::PluginQuarantined { plugin_id, .. }
            | ExtensionHostEvent::InvocationFailed { plugin_id, .. } => {
                let previous = self.menu_command_owners.len();
                self.menu_command_owners
                    .retain(|_, owner| owner != plugin_id);
                if self.menu_command_owners.len() != previous {
                    self.menu_command_revision += 1;
                }
            }
            _ => {}
        }
    }
}
