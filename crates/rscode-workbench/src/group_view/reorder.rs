//! multiEditorTabsControl.ts getTabDragOverLocation and computeDropTarget.
//! The payload carries an identity, so a tab closing mid-drag cannot move a neighbour.
use cpui::{Color, Place, Response, Side, Ui};

use super::GroupEvents;
use crate::editor_groups::EditorGroups;

#[derive(Clone, Copy)]
struct Source {
    group: u64,
    tab: u64,
}

pub(crate) struct TabDrop {
    source: Source,
    target: u64,
    slot: usize,
}

pub(super) fn tab(
    ui: &mut Ui<'_>,
    response: &Response,
    group: u64,
    tab: u64,
    index: usize,
    ink: Color,
    events: &mut GroupEvents,
) {
    ui.drag_source(response, || Source { group, tab });
    let mut target = ui.drop_target::<Source>(response);
    let Some((x, _)) = target.pointer_relative() else {
        return;
    };
    let after = x > 0.5;
    if let Some(source) = target.drop() {
        events.tab_drop = Some(TabDrop {
            source,
            target: group,
            slot: index + usize::from(after),
        });
    } else if target
        .payload()
        .is_some_and(|s| s.tab != tab || s.group != group)
    {
        // multieditortabscontrol.css:617, tab.dragAndDropBorder defaults to tab.activeForeground.
        let r = response.rect();
        let x = if after { r.right() - 2. } else { r.x };
        ui.overlay(Place::Edge(Side::Left))
            .offset(x, r.y)
            .children(|ui| {
                ui.container(cpui::Style::row().w(2).h(r.h).bg(ink));
            });
    }
}

pub(super) fn strip(
    ui: &mut Ui<'_>,
    response: &Response,
    target: u64,
    count: usize,
    events: &mut GroupEvents,
) {
    if let Some(source) = ui.drop_target::<Source>(response).drop() {
        events.tab_drop = Some(TabDrop {
            source,
            target,
            slot: count,
        });
    }
}

impl TabDrop {
    pub(crate) fn apply(
        self,
        groups: &mut EditorGroups,
        close_empty: bool,
    ) -> Option<(u64, usize)> {
        let from = self.source.group;
        let origin = groups
            .root
            .find_group(from)?
            .tabs
            .iter()
            .position(|t| t.id == self.source.tab)?;
        let mut slot = self.slot;
        let sticky_count = groups.root.find_group(self.target)?.sticky_count();
        let index = if from == self.target {
            slot = slot.saturating_sub(usize::from(origin < slot));
            origin
        } else {
            let ids = groups.leaf_ids();
            let position = |id| ids.iter().position(|&i| i == id).map(|p| p as isize);
            let distance = position(self.target)? - position(from)?;
            groups.focus_group(from);
            groups.active_group_mut()?.active_tab = origin;
            if !groups.move_active_tab_to_adjacent_group(distance, close_empty) {
                return None;
            }
            groups.active_group()?.active_tab
        };
        let group = groups.root.find_group_mut(self.target)?;
        let mut tab = group.tabs.remove(index);
        tab.pin();
        slot = slot.min(group.tabs.len());
        // editorGroupModel.moveEditor compares the destination to the original prefix.
        tab.is_sticky = slot < sticky_count;
        group.tabs.insert(slot, tab);
        group.active_tab = slot;
        Some((self.target, slot))
    }
}
