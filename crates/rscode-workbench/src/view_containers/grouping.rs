//! A slot contains ordered views. Only the roots own a tab or an activity icon.
use super::{ViewContainerId as View, ViewContainerRegistry, ViewSlot};

pub(super) fn explorer_children() -> Vec<(View, View)> {
    vec![
        (View::Outline, View::Explorer),
        (View::Timeline, View::Explorer),
    ]
}

impl ViewContainerRegistry {
    /// Returns the owning tab, or the view itself when it is a standalone entry.
    #[must_use]
    pub fn container_of<'a>(&'a self, view: &'a View) -> &'a View {
        self.children
            .iter()
            .find(|(child, _)| child == view)
            .map_or(view, |(_, parent)| parent)
    }

    pub(crate) fn is_container(&self, view: &View) -> bool {
        self.container_of(view) == view
    }

    pub(crate) fn has_children(&self, view: &View) -> bool {
        self.children.iter().any(|(_, parent)| parent == view)
    }

    // Explorer renders its own Outline and Timeline. They have no independent split position.
    pub(crate) fn split_pane(&self, root: &View, id: &View) -> bool {
        root != id
            && self.container_of(id) == root
            && !matches!((root, id), (View::Explorer, View::Outline | View::Timeline))
    }

    pub(crate) fn activity_icon(&self, view: &View) -> bool {
        self.is_container(view) && !matches!(view, View::ExtensionTree(_))
    }

    pub(super) fn normalize_groups(&mut self) {
        // Older sessions store detached Explorer panes only in the destination slot.
        for (child, parent) in std::mem::take(&mut self.children) {
            let slot = self.views_in(self.slot_of(&parent));
            if child != parent
                && slot.contains(&parent)
                && slot.contains(&child)
                && self.is_container(&child)
                && self.is_container(&parent)
                && !self.has_children(&child)
            {
                self.children.push((child, parent));
            }
        }
    }

    // Ports has no backend. Keep its disabled slot between the built-ins and generated entries.
    pub(crate) fn panel_entries(&self) -> impl Iterator<Item = Option<(usize, &View)>> + Clone {
        let tabs = self
            .panel
            .iter()
            .enumerate()
            .filter(|(_, id)| self.is_container(id));
        let count = tabs
            .clone()
            .take_while(|(_, id)| id.to_panel_tab().is_some())
            .count();
        let ports = !self.panel_bar.ports_hidden && !self.ports_in_secondary;
        tabs.clone()
            .take(count)
            .map(Some)
            .chain(ports.then_some(None))
            .chain(tabs.skip(count).map(Some))
    }

    fn slot_mut(&mut self, slot: ViewSlot) -> &mut Vec<View> {
        match slot {
            ViewSlot::PrimarySideBar => &mut self.primary,
            ViewSlot::SecondarySideBar => &mut self.secondary,
            ViewSlot::Panel => &mut self.panel,
        }
    }

    /// Move a complete container, or detach a child as its own entry.
    pub fn move_to_slot(&mut self, view: View, target: ViewSlot) {
        self.move_to_slot_at(view, target, None);
    }

    /// The insertion edge is measured before removing the source from its bar.
    pub(crate) fn move_to_slot_at(&mut self, view: View, target: ViewSlot, edge: Option<usize>) {
        let from = self.slot_of(&view);
        self.collapsed.remove(&view);
        self.children.retain(|(child, _)| child != &view);
        // Children may precede their owner. Carry their displayed order across slots.
        let mut group: Vec<_> = self
            .views_in(from)
            .iter()
            .filter(|id| {
                *id == &view
                    || if target == from {
                        self.split_pane(&view, id)
                    } else {
                        self.container_of(id) == &view
                    }
            })
            .cloned()
            .collect();
        if !group.contains(&view) {
            group.push(view.clone());
        }
        let edge = edge.map(|i| {
            self.views_in(target)
                .iter()
                .take(i)
                .filter(|id| !group.contains(id))
                .count()
        });
        self.slot_mut(from).retain(|id| !group.contains(id));
        if from != target {
            if let Some(first) = self.active_view(from).cloned() {
                self.set_active(&first);
            } else if from == ViewSlot::SecondarySideBar {
                self.active_secondary = None;
            }
        }
        // Explicit drop order takes precedence over canonical panel tab order.
        if let Some(index) = edge {
            self.slot_mut(target).splice(index..index, group);
        } else if target == ViewSlot::Panel
            && let Some(tab) = view.to_panel_tab()
        {
            let index = self
                .panel
                .iter()
                .position(|id| {
                    self.is_container(id)
                        && id.to_panel_tab().is_none_or(|t| t as usize > tab as usize)
                })
                .unwrap_or(self.panel.len());
            self.panel.splice(index..index, group);
        } else {
            self.slot_mut(target).extend(group);
        }
        self.set_active(&view);
    }

    pub(super) fn detach(&mut self, view: &View) {
        // Moving only the root pane must leave the other panes together at the old position.
        if let Some((next, _)) = self.children.iter().find(|(_, parent)| parent == view) {
            let next = next.clone();
            self.children.retain(|(id, _)| id != &next);
            for (_, parent) in &mut self.children {
                if parent == view {
                    *parent = next.clone();
                }
            }
            if self.active_view(self.slot_of(view)) == Some(view) {
                self.set_active(&next);
            }
        }
    }
}
