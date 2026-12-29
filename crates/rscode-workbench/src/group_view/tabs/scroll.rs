//! multiEditorTabsControl.ts:2556–2724. Only the ordinary tabs move under fixed pins.
use cpui::{Rect, Response, Style, Ui};

use crate::editor_groups::{EditorGroup, EditorTab};
use crate::shell_metrics::{EditorTabStyle, ShellMetrics};
use crate::vsc_ui::{VscPalette, scroll_area::compute_thumb_geometry};

pub(super) const SHRINK: f32 = 80.;
pub(super) const FIT: f32 = 120.;
const MAX_FIT: f32 = 400.;

// multieditortabscontrol.css:216–220. The 1px separator is a separate node.
pub(super) fn classic_slot(
    style: Style,
    minimum: f32,
    metrics: ShellMetrics,
    sticky: bool,
) -> Style {
    if sticky && metrics.shrink_pinned_tabs {
        style.w(SHRINK - 1.)
    } else if metrics.fit_tabs {
        style.min_w((minimum - 1.).max(0.)).max_w(MAX_FIT - 1.)
    } else {
        style.min_w(SHRINK - 1.)
    }
}

// connectedEditorTabs.css:634–636 reserves both shoulders before clipping the title.
fn modern_slot(ui: &Ui<'_>, tab: &EditorTab, metrics: ShellMetrics, width: f32) -> Option<f32> {
    if !metrics.is_modern() {
        return None;
    }
    if tab.is_sticky && metrics.shrink_pinned_tabs {
        return Some(SHRINK);
    }
    let connected = metrics.tab_style == EditorTabStyle::Connected;
    let shoulders = if connected {
        2. * (super::SHOULDER_RADIUS + crate::vsc_ui::STROKE_THICKNESS)
    } else {
        0.
    };
    let available = (width - shoulders).max(0.);
    let limit = if metrics.fit_tabs {
        available.min(MAX_FIT)
    } else {
        available
    };
    let chrome = 2. * 8. + 6. + 20. + super::CLOSE_SLOT_SIZE;
    (crate::vsc_ui::floating_menu::text_width(ui, &tab.title) + chrome > limit).then_some(limit)
}

#[derive(Default, Clone, Copy)]
struct Scroll {
    width: f32,
    offset: f32,
    extent: f32,
    active: Option<(u64, f32, f32)>,
}

pub(super) fn render(
    ui: &mut Ui<'_>,
    group: &EditorGroup,
    metrics: ShellMetrics,
    height: i32,
    mut tab: impl FnMut(&mut Ui<'_>, usize, &EditorTab, Option<f32>) -> Rect,
    tail: impl FnOnce(&mut Ui<'_>),
) -> Response {
    let key = ("tab-scroll", group.id);
    let old = ui.local_mut(key, Scroll::default, |s| *s);
    let pill = metrics.is_modern() && metrics.tab_style == EditorTabStyle::Pill;
    let count = group.sticky_count();
    let fixed_prefix = |width: f32| {
        if metrics.shrink_pinned_tabs && width - count as f32 * SHRINK >= FIT {
            count
        } else {
            0
        }
    };
    let pinned = fixed_prefix(old.width);
    let mut state = Scroll::default();
    let mut start = 0.;
    let strip = Style::row()
        .w_fill()
        .h(height)
        .items_center()
        .overflow_hidden();
    let (viewport, response) = ui.container(strip).children_with_response(|ui| {
        for (idx, item) in group.tabs[..pinned].iter().enumerate() {
            tab(ui, idx, item, Some(SHRINK));
        }
        let (_, viewport) = ui.container(strip).children_with_response(|ui| {
            let width = ui.available_width();
            let row = Style::row()
                .h(height)
                .w_fill()
                .items_center()
                .offset(-old.offset, 0);
            ui.container(if pill { row.pl(6).gap(4) } else { row })
                .children(|ui| {
                    for (idx, item) in group.tabs.iter().enumerate().skip(pinned) {
                        let slot = modern_slot(ui, item, metrics, width);
                        let r = tab(ui, idx, item, slot);
                        if idx == pinned {
                            start = r.x;
                        }
                        state.extent = r.right() - start;
                        if idx == group.active_tab {
                            state.active = Some((item.id, r.x - start, state.extent));
                        }
                    }
                    tail(ui);
                });
        });
        let available = viewport.rect().w;
        if ui
            .pointer()
            .is_some_and(|(x, y)| viewport.rect().contains(x, y))
            && let Some((x, width)) =
                compute_thumb_geometry(old.width, old.extent + old.width - available, old.offset)
        {
            ui.container(
                Style::row()
                    .absolute()
                    .top(0)
                    .left(x)
                    .w(width)
                    .h(3)
                    .bg(VscPalette::current().scrollbar_bg),
            );
        }
        viewport
    });
    let available = viewport.rect().w;
    state.width = response.rect().w;
    let mut offset = old.offset;
    if (state.active != old.active || state.extent != old.extent || state.width != old.width)
        && let Some((_, left, right)) = state.active
    {
        offset = offset.max(right - available).min(left);
    }
    if response.hovered() {
        let input = ui.input();
        offset += if input.scroll_x != 0. {
            input.scroll_x
        } else {
            input.scroll
        };
    }
    state.offset = offset.clamp(0., (state.extent - available).max(0.));
    if old.offset != state.offset || pinned != fixed_prefix(state.width) {
        ui.request_repaint();
    }
    ui.local_mut(key, Scroll::default, |s| *s = state);
    // cpui assigns blank clicks and drops to the innermost interactive container.
    viewport
}
