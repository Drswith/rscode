//! Composite bar drags carry the owning view, even when an icon changes position.
use std::cell::Cell;

use cpui::{Id, Place, Response, Side, Style, Ui};

use crate::{ViewContainerId as View, ViewDragState, ViewSlot, WorkbenchApp};

struct Activity {
    source: Id,
    view: View,
    last: Cell<Option<(Id, bool)>>,
}

pub(crate) struct Insertion {
    view: View,
    index: usize,
}

pub(crate) fn activity(
    ui: &mut Ui<'_>,
    response: &Response,
    view: &View,
    index: usize,
    pitch: Option<f32>,
    drag: &ViewDragState,
    dropped: &mut Option<Insertion>,
) {
    // Headers and secondary tabs still use the workbench drag capture. Claim the actual
    // activity item before the source falls back to appending to a whole slot.
    if drag.active
        && let Some((x, y)) = ui.pointer()
    {
        let r = response.rect();
        if r.contains(x, y) && drag.dragging.as_ref() != Some(view) {
            let after = if pitch.is_some() {
                y > r.y + r.h / 2.
            } else {
                x > r.x + r.w / 2.
            };
            if ui.input().released && !ui.input().cancel {
                *dropped = drag.dragging.clone().map(|view| Insertion {
                    view,
                    index: index + usize::from(after),
                });
            } else {
                marker(ui, r, pitch, after);
            }
        }
        return;
    }
    ui.drag_source(response, || Activity {
        source: response.id(),
        view: view.clone(),
        last: Cell::default(),
    });
    target(ui, response, index, pitch, dropped);
}

pub(crate) fn target(
    ui: &mut Ui<'_>,
    response: &Response,
    index: usize,
    pitch: Option<f32>,
    dropped: &mut Option<Insertion>,
) {
    let mut target = ui.drop_target::<Activity>(response);
    let Some((x, y)) = target.pointer_relative() else {
        return;
    };
    let pos = if pitch.is_some() { y } else { x };
    let Some(source) = target.payload() else {
        return;
    };
    if source.source == response.id() {
        return;
    }
    // compositeBarActions.ts:612 keeps the previous edge in the middle fifth.
    let after = match source.last.get() {
        Some((id, after)) if id == response.id() && pos > 0.4 && pos <= 0.6 => after,
        _ => pos > 0.5,
    };
    source.last.set(Some((response.id(), after)));
    if let Some(source) = target.drop() {
        *dropped = Some(Insertion {
            view: source.view,
            index: index + usize::from(after),
        });
    } else {
        marker(ui, response.rect(), pitch, after);
    }
}

fn marker(ui: &mut Ui<'_>, r: cpui::Rect, pitch: Option<f32>, after: bool) {
    let (x, y, w, h) = if let Some(pitch) = pitch {
        let top = r.y + (r.h - pitch) / 2.;
        (r.x, if after { top + pitch - 2. } else { top }, r.w, 2.)
    } else {
        (if after { r.right() - 2. } else { r.x }, r.y, 2., r.h)
    };
    let ink = crate::vsc_ui::VscPalette::current().focus_border;
    ui.overlay(Place::Edge(Side::Left))
        .offset(x, y)
        .children(|ui| {
            ui.container(Style::row().w(w).h(h).bg(ink));
        });
}

impl WorkbenchApp {
    pub(crate) fn render_activity_drag(&self, ui: &mut Ui<'_>) {
        let Some(source) = ui.drag_payload::<Activity>() else {
            return;
        };
        let Some((x, y)) = ui.pointer() else { return };
        let (name, fallback) = (source.view.codicon(), source.view.fallback_glyph());
        let icons = if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        };
        let fg = crate::to_cpui_color(self.colors.activity_bar_fg);
        ui.container(
            Style::row()
                .absolute()
                .left(x - 18.)
                .top(y - 18.)
                .size(36, 36)
                .center(),
        )
        .children(|ui| {
            crate::render_codicon(ui, icons, self.font_kinds, name, fallback, 24., fg);
        });
    }

    pub(crate) fn insert_activity(&mut self, drop: Insertion, slot: ViewSlot) {
        self.view_drag = ViewDragState::default();
        let Insertion { view, index } = drop;
        let views = &mut self.view_containers;
        let from = views.slot_of(&view);
        if !views.views_in(from).contains(&view)
            || (slot != ViewSlot::PrimarySideBar && from != ViewSlot::PrimarySideBar)
        {
            return;
        }
        views.move_to_slot_at(view.clone(), slot, Some(index));
        if slot == ViewSlot::PrimarySideBar {
            if let Some(i) = views.primary.iter().position(|id| id == &view) {
                self.activate_activity(i, false);
            }
        } else {
            self.finish_view_move(view);
        }
    }

    // A tab takes the drop first. Remaining space belongs to the title or the visible body.
    pub(crate) fn activity_drop_zone(&mut self, ui: &mut Ui<'_>, zone: &Response, slot: ViewSlot) {
        let Some((x, y)) = ui.pointer() else { return };
        let mut target = ui.drop_target::<Activity>(zone);
        let Some(source) = target.payload() else {
            return;
        };
        let views = &self.view_containers;
        if !views.primary.contains(&source.view) || !views.activity_icon(&source.view) {
            return;
        }
        let mut rect = zone.rect();
        let panel = slot == ViewSlot::Panel;
        let header = if panel {
            self.shell_metrics.panel_header_height()
                + if self.shell_metrics.is_modern() {
                    1.
                } else {
                    0.
                }
        } else {
            35.
        };
        rect.y += header;
        rect.h -= header;
        let body = rect.contains(x, y);
        let parent = views
            .active_view(slot)
            .filter(|id| panel || self.secondary_tab_visible(id))
            .filter(|_| body && !views.has_children(&source.view));
        let horizontal = panel && self.panel_location.is_horizontal();
        let after = if horizontal {
            x > rect.x + rect.w / 2.
        } else {
            y > rect.y + rect.h / 2.
        };
        if let Some(source) = target.drop() {
            if let Some(parent) = parent {
                self.dock_view_at(source.view, parent.clone(), Some(after));
            } else {
                self.move_view_to_slot(source.view, slot);
            }
        } else if body {
            if parent.is_some() {
                if horizontal {
                    rect.w *= 0.5;
                    if after {
                        rect.x += rect.w;
                    }
                } else {
                    rect.h *= 0.5;
                    if after {
                        rect.y += rect.h;
                    }
                }
            }
            let fill = crate::vsc_ui::VscPalette::current().side_bar_drop_bg;
            ui.container(
                Style::row()
                    .absolute()
                    .left(rect.x)
                    .top(rect.y)
                    .w(rect.w)
                    .h(rect.h)
                    .bg(fill),
            );
        }
    }
}
