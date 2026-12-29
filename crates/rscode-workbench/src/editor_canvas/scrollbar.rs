//! Shared editor thumb geometry and edge delegation (edgeScrollbar.ts, scrollbarState.ts).
use super::{
    hidden_ranges_from_folds, minimap::OVERVIEW_RULER_WIDTH, overlays, total_display_rows,
};
use crate::{WorkbenchApp, shell_metrics::ShellMetrics, vsc_ui::SCROLLBAR_MIN_THUMB_HEIGHT};
use cpui::{Rect, Response, Ui};

pub(crate) fn at_edge(canvas: Rect, metrics: ShellMetrics, width: f32, x: f32, y: f32) -> bool {
    // Only the outer card gutter and its 1px border can extend the track.
    let gutter = if metrics.is_floating_cards() {
        crate::DEFAULT_CARD_SPACING
    } else {
        0.
    };
    metrics.is_modern()
        && canvas.w >= OVERVIEW_RULER_WIDTH
        && canvas.right() >= width - gutter - 1.
        && x >= canvas.right()
        && x < width
        && y >= canvas.y
        && y < canvas.bottom()
}

#[derive(Clone, Copy)]
pub(super) struct Vertical {
    rect: Rect,
    height: f32,
    travel: f32,
    zone: f32,
}

impl Vertical {
    pub(super) fn new(rect: Rect, rows: u32, line_height: f32, zone: f32) -> Option<Self> {
        if rows <= 1 || rect.h <= 0. || rect.w < OVERVIEW_RULER_WIDTH {
            return None;
        }
        let travel = (rows - 1) as f32 * line_height + zone;
        let height = (rect.h * rect.h / (rect.h + travel))
            .floor()
            .clamp(SCROLLBAR_MIN_THUMB_HEIGHT.min(rect.h), rect.h);
        Some(Self {
            rect,
            height,
            travel,
            zone,
        })
    }

    pub(super) fn thumb(self, scroll: f32) -> Rect {
        let y = ((self.rect.h - self.height) * ((scroll + self.zone) / self.travel).clamp(0., 1.))
            .round();
        Rect::new(
            self.rect.right() - OVERVIEW_RULER_WIDTH,
            self.rect.y + y,
            OVERVIEW_RULER_WIDTH,
            self.height,
        )
    }

    fn offset_for_thumb_top(self, top: f32) -> f32 {
        let ratio = (top - self.rect.y) / (self.rect.h - self.height);
        (ratio * self.travel - self.zone).clamp(0., self.travel - self.zone)
    }
}

impl WorkbenchApp {
    pub(crate) fn handle_vertical_scrollbar(
        &mut self,
        ui: &mut Ui<'_>,
        group: u64,
        tab: u64,
        response: &Response,
    ) -> bool {
        let pressed = ui.input().pressed;
        let held = ui.input().down;
        let released = ui.input().released;
        if !pressed && !held && !released {
            return false;
        }
        let rect = response.rect();
        let pointer = ui.pointer();
        let width = ui.window_size().0;
        let covered = overlays::snapshot(group).covered;
        let mut consumed_release = false;
        let scroll = ui.local_mut(
            ("vertical-drag", tab),
            || None,
            |drag: &mut Option<(Vertical, f32, f32)>| {
                if released && !pressed {
                    consumed_release = drag.take().is_some();
                    return None;
                }
                if pressed || covered {
                    *drag = None;
                }
                if covered {
                    return None;
                }
                let (x, y) = pointer?;
                if !pressed {
                    let (bar, start, scroll) = (*drag)?;
                    let delta = (y - start) * bar.travel / (bar.rect.h - bar.height);
                    return Some((scroll + delta).clamp(0., bar.travel - bar.zone));
                }
                let track = response.hovered()
                    && rect.contains(x, y)
                    && x >= rect.right() - OVERVIEW_RULER_WIDTH;
                if !track && !at_edge(rect, self.shell_metrics, width, x, y) {
                    return None;
                }
                let active = self
                    .editor_groups
                    .root
                    .find_group(group)?
                    .active_tab_ref()?;
                let entry = self
                    .buffers
                    .get(self.path_to_buffer.get(&active.rel_path)?)?;
                let opts = &self.editor_settings_for_lang(entry.language).render;
                if opts.word_wrap != super::WordWrapMode::Off {
                    return None;
                }
                let view = self.tab_views.get(&tab)?;
                let hidden = hidden_ranges_from_folds(&entry.syntax.folds, &view.folded_lines);
                let rows = total_display_rows(entry.buffer.line_count(), &hidden);
                let zone = if self.find_widget.open && group == self.editor_groups.active_group_id {
                    crate::find_widget::view_zone_height()
                } else {
                    0.
                };
                let bar = Vertical::new(rect, rows, opts.line_height, zone)?;
                if bar.height >= rect.h {
                    return None;
                }
                let thumb = bar.thumb(view.scroll_y);
                let on_thumb = y >= thumb.y && y < thumb.bottom();
                let scroll = if on_thumb {
                    view.scroll_y
                } else {
                    bar.offset_for_thumb_top(y - thumb.h * 0.5)
                };
                *drag = Some((bar, y, scroll));
                Some(scroll)
            },
        );
        let Some(scroll) = scroll else {
            return consumed_release;
        };
        if pressed {
            ui.focus(response);
            self.editor_groups.focus_group(group);
            self.terminal_focused = false;
            self.sync_active_metadata();
        }
        if let Some(view) = self.tab_views.get_mut(&tab) {
            view.scroll_y = scroll;
        }
        true
    }
}

#[test]
fn edge_delegation_excludes_other_groups_and_the_header() {
    let metrics = ShellMetrics::default();
    let canvas = Rect::new(352., 90., 667., 600.);
    assert!(at_edge(canvas, metrics, 1024., 1020., 400.));
    assert!(!at_edge(canvas, metrics, 1024., 1020., 89.));
    assert!(!at_edge(canvas, metrics, 1024., 1020., 690.));
    assert!(!at_edge(canvas, metrics, 1024., 1024., 400.));
    assert!(!at_edge(canvas, metrics, 1280., 1279., 400.));
    let bar = Vertical::new(canvas, 300, 18., 0.).unwrap();
    assert_eq!(bar.offset_for_thumb_top(bar.thumb(0.).y), 0.);
    assert_eq!(
        bar.offset_for_thumb_top(bar.thumb(bar.travel).y),
        bar.travel
    );
}
