//! Pure-CPU, zero-allocation `WorkbenchSash` for Modern UI card spacing gaps.
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/base/browser/ui/sash/sash.css` (`--vscode-sash-size: 4px`, `--vscode-sash-hover-size: 4px`)
//! - `src/vs/workbench/contrib/modernUI/browser/media/sashHandles.css`
//!
//! Features:
//! - Editor split handles use the CSS sash width. Outer workbench gaps retain their compact hit area.
//! - Resting 3-dot grip rendered in `sash_grip_fg` (`40%` alpha) when spacing permits.
//! - After `300ms` hover (`workbench.sash.hoverDelay`) or while dragging, hides the 3 resting dots
//!   and draws a `100%` full-length `4px` `sash.hoverBorder` line (single one-shot repaint timer, zero spin).
//! - Double-click resets the controlled pane size back to its canonical default (`300` / `300`).

use std::time::Duration;

use cpui::{Color, CursorIcon, Style, Ui};

/// Default Primary Side Bar width restored on sash double-click (`ref-core-settings.json`).
pub const DEFAULT_SIDE_BAR_WIDTH: f32 = 300.0;
/// Default Bottom Panel height restored on sash double-click (`ref-core-settings.json`).
pub const DEFAULT_PANEL_HEIGHT: f32 = 300.0;
/// Minimum interactive hit zone thickness even when visual gap is `0px`.
pub const MIN_SASH_HIT_SIZE: f32 = 8.0;
/// Hover activation delay matching VS Code `workbench.sash.hoverDelay` (`300ms`).
pub const SASH_HOVER_DELAY: Duration = Duration::from_millis(300);

// sash.css:50–61. Like Rect::contains, exclude the far edge so it belongs to the pane.
pub(crate) fn split_hit_range(edge: f32) -> std::ops::Range<f32> {
    let half = crate::vsc_ui::SASH_SIZE * 0.5;
    edge - half..edge + half
}

pub(crate) fn hover_ready(ui: &mut Ui<'_>, since: Duration) -> bool {
    let elapsed = ui.elapsed().saturating_sub(since);
    if elapsed >= SASH_HOVER_DELAY {
        true
    } else {
        ui.request_repaint_after(SASH_HOVER_DELAY - elapsed);
        false
    }
}

/// Identifies which workbench sash is being dragged or hovered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SashId {
    /// Vertical divider between Primary Side Bar and its adjacent zone.
    SideBar,
    /// Vertical divider between Secondary/Auxiliary Side Bar and its adjacent zone.
    AuxiliaryBar,
    /// Divider between Editor Group area and Panel (horizontal or vertical).
    Panel,
    /// Internal split divider between editor groups (`group_view`).
    EditorSplit(u64),
}

/// Drag orientation for a `WorkbenchSash` overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SashAxis {
    /// Vertical line dragged horizontally (adjusts width).
    Vertical,
    /// Horizontal line dragged vertically (adjusts height).
    Horizontal,
}

/// Copyable drag and hover-delay state stored on `WorkbenchApp` (zero heap allocations).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SashDragState {
    /// Currently active sash drag, if any.
    pub active: Option<SashId>,
    /// Pointer coordinate along the drag axis when the press began.
    pub start_pointer: f32,
    /// Controlled pane size when the press began.
    pub start_size: f32,
    /// Sash currently hovered by the pointer, if any.
    pub hovered_id: Option<SashId>,
    /// `ui.elapsed()` timestamp when `hovered_id` was entered.
    pub hover_started_at: Option<Duration>,
}

/// Result emitted by rendering a sash for one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SashOutcome {
    /// No size mutation occurred this frame.
    None,
    /// Pane size changed via pointer drag.
    Dragged,
    /// Pane size reset to default via double-click.
    Reset,
}

/// Visual styling bundle for [`render_sash_overlay`] and [`render_sash_slot`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SashStyle {
    /// Visual card gap (`panels.spacing`).
    pub spacing: f32,
    /// Resting 3-dot grip color (`modernUI.sashGripForeground`, 40% alpha).
    pub grip_color: Color,
    /// Highlight color drawn while hovered (`>= 300ms`) or dragging (`sash.hoverBorder`).
    pub accent_color: Color,
    /// Subtle hairline border color used when `spacing == 0` (`Modern compact`).
    pub border_color: Color,
}

/// Returns `true` when `id` has been hovered for at least [`SASH_HOVER_DELAY`] (`300ms`).
#[must_use]
pub fn is_sash_hover_active(drag: &SashDragState, id: SashId, now: Duration) -> bool {
    drag.hovered_id == Some(id)
        && drag
            .hover_started_at
            .is_some_and(|start| now.saturating_sub(start) >= SASH_HOVER_DELAY)
}

/// Pure drag-delta computation clamped to `[min, max]`.
#[must_use]
pub fn compute_sash_drag(
    start_size: f32,
    start_pointer: f32,
    current_pointer: f32,
    invert: bool,
    min: f32,
    max: f32,
) -> f32 {
    let delta = current_pointer - start_pointer;
    let signed = if invert { -delta } else { delta };
    (start_size + signed).clamp(min, max)
}

fn update_hover_timer(
    ui: &mut Ui<'_>,
    drag: &mut SashDragState,
    id: SashId,
    hovered: bool,
    is_dragging: bool,
) -> bool {
    if is_dragging {
        return true;
    }
    if hovered {
        if drag.hovered_id != Some(id) {
            drag.hovered_id = Some(id);
            drag.hover_started_at = Some(ui.elapsed());
        }
        let since = *drag.hover_started_at.get_or_insert(ui.elapsed());
        hover_ready(ui, since)
    } else {
        if drag.hovered_id == Some(id) {
            drag.hovered_id = None;
            drag.hover_started_at = None;
        }
        false
    }
}

/// Renders an absolutely-positioned interactive sash overlay centered on `seam_pos`
/// inside the enclosing `Style::stack()` container.
#[allow(clippy::too_many_arguments)]
pub fn render_sash_overlay(
    ui: &mut Ui<'_>,
    id: SashId,
    axis: SashAxis,
    seam_pos: f32,
    size: &mut f32,
    default_size: f32,
    min: f32,
    max: f32,
    invert: bool,
    drag: &mut SashDragState,
    style: SashStyle,
) -> SashOutcome {
    let hit_thickness = sash_hit_width(id, style.spacing);
    let offset = (seam_pos - (hit_thickness - style.spacing) * 0.5).max(0.0);
    let is_dragging = drag.active == Some(id);
    let show_resting_dots = style.spacing >= 3.0;
    let is_zero_gap = style.spacing < 0.5;
    let show_full_line = is_dragging || is_sash_hover_active(drag, id, ui.elapsed());

    let hit_style = match axis {
        SashAxis::Vertical => Style::column()
            .absolute()
            .left(offset)
            .top(0)
            .bottom(0)
            .w(hit_thickness)
            .center(),
        SashAxis::Horizontal => Style::row()
            .absolute()
            .top(offset)
            .left(0)
            .right(0)
            .h(hit_thickness)
            .center(),
    };

    let (_, resp) = ui.container(hit_style).children_with_response(|ui| {
        if show_full_line {
            render_accent_bar(ui, axis, style.accent_color);
        } else if is_zero_gap {
            let line = match axis {
                SashAxis::Vertical => Style::column().w(1).h_fill().bg(style.border_color),
                SashAxis::Horizontal => Style::row().h(1).w_fill().bg(style.border_color),
            };
            ui.container(line).children(|_| {});
        } else if show_resting_dots {
            render_three_dots(ui, axis, style.grip_color);
        }
    });

    let hovered = resp.hovered();
    let _ = update_hover_timer(ui, drag, id, hovered, is_dragging);
    if hovered || is_dragging {
        ui.set_cursor(match axis {
            SashAxis::Vertical => CursorIcon::ResizeColumn,
            SashAxis::Horizontal => CursorIcon::ResizeRow,
        });
    }

    if resp.double_clicked() {
        drag.active = None;
        *size = default_size.clamp(min, max);
        return SashOutcome::Reset;
    }

    let pointer_held = ui.input().down && !ui.input().released;
    if resp.pressed() || (drag.active == Some(id) && pointer_held) {
        if let Some((px, py)) = ui.pointer() {
            let current = match axis {
                SashAxis::Vertical => px,
                SashAxis::Horizontal => py,
            };
            if drag.active != Some(id) {
                drag.active = Some(id);
                drag.start_pointer = current;
                drag.start_size = *size;
                return SashOutcome::None;
            }
            let next = compute_sash_drag(drag.start_size, drag.start_pointer, current, invert, min, max);
            if (next - *size).abs() > f32::EPSILON {
                *size = next;
                return SashOutcome::Dragged;
            }
        }
    } else if drag.active == Some(id) {
        drag.active = None;
    }

    SashOutcome::None
}

impl crate::layout::WorkbenchRects {
    pub(crate) fn protect_sash_buttons(&mut self, location: crate::ActivityBarLocation, modern: bool) {
        use crate::ActivityBarLocation::{Bottom, Top};
        let activity = self.activity_bar_rect.filter(|_| matches!(location, Top | Bottom));
        for slot in [&mut self.primary_sash, &mut self.auxiliary_sash, &mut self.panel_sash]
            .into_iter().flatten()
        {
            // Classic buttons leave 4px clear, enough for a centered target but not a bottom sash.
            slot.toolbar = match slot.axis {
                SashAxis::Horizontal => activity.filter(|bar| {
                    let adjacent = if slot.invert { bar.bottom() == slot.y } else { modern && bar.y == slot.y };
                    adjacent && bar.x < slot.x + slot.length && bar.right() > slot.x
                }),
                SashAxis::Vertical if modern => {
                    let adjacent = |r: &cpui::Rect| {
                        r.x == slot.x && r.y < slot.y + slot.length && r.bottom() > slot.y
                    };
                    activity.filter(adjacent).or_else(|| self.panel_rect.filter(adjacent).map(|mut panel| {
                        // The panel tab strip starts inside its left stroke.
                        panel.x += crate::vsc_ui::STROKE_THICKNESS;
                        panel.w -= crate::vsc_ui::STROKE_THICKNESS;
                        panel
                    }))
                }
                _ => None,
            };
        }
    }
}

impl crate::layout::SashSlot {
    /// Pointer target, including the overhang on both sides of a compact seam.
    pub fn hit_rect(self) -> cpui::Rect {
        let thickness = sash_hit_width(self.id, self.gap);
        let pad = (thickness - self.gap) * 0.5;
        match self.axis {
            SashAxis::Vertical => {
                let mut hit = cpui::Rect::new((self.x - pad).max(0.), self.y, thickness, self.length);
                if let Some(bar) = self.toolbar {
                    if bar.x > self.x {
                        hit.w = bar.x - hit.x;
                    } else if bar.y <= hit.y {
                        hit.h = (hit.bottom() - bar.bottom()).max(0.);
                        hit.y = bar.bottom();
                    } else {
                        hit.h = bar.y - hit.y;
                    }
                }
                hit
            }
            SashAxis::Horizontal => {
                // Bottom tabs start one rule below the seam. Top activity buttons can be flush.
                let above = if self.invert && self.gap == 0. {
                    thickness - crate::vsc_ui::STROKE_THICKNESS
                } else if self.toolbar.is_some() {
                    thickness
                } else {
                    pad
                };
                let mut hit = cpui::Rect::new(self.x, (self.y - above).max(0.), self.length, thickness);
                // With buttons on both sides, keep the full drag depth beside the activity row.
                if self.invert && let Some(bar) = self.toolbar {
                    if bar.x <= self.x {
                        hit.w = hit.right() - bar.right();
                        hit.x = bar.right();
                    } else {
                        hit.w = bar.x - hit.x;
                    }
                }
                hit
            }
        }
    }
}

/// Renders an absolutely-positioned sash overlay using exact window-relative coordinates
/// from [`crate::layout::SashSlot`], supporting all 6 layout axes and 4 panel alignments.
pub fn render_sash_slot(
    ui: &mut Ui<'_>,
    slot: crate::layout::SashSlot,
    size: &mut f32,
    drag: &mut SashDragState,
    style: SashStyle,
) -> SashOutcome {
    let hit = slot.hit_rect();
    let is_dragging = drag.active == Some(slot.id);
    let show_resting_dots = slot.gap >= 3.0;
    let is_zero_gap = slot.gap < 0.5;
    let show_full_line = is_dragging || is_sash_hover_active(drag, slot.id, ui.elapsed());

    let hit_style = match slot.axis {
        SashAxis::Vertical => Style::column(),
        SashAxis::Horizontal => Style::row(),
    }.absolute().left(hit.x).top(hit.y).size(hit.w, hit.h).center();

    // Keep the painted rule on the seam even when the pointer target is asymmetric.
    let (_, resp) = ui.container(hit_style).children_with_response(|ui| {
        if is_zero_gap {
            let (size, color) = if show_full_line {
                (crate::vsc_ui::SASH_SIZE, style.accent_color)
            } else {
                (1., style.border_color)
            };
            let line = match slot.axis {
                SashAxis::Vertical => Style::column().left(slot.x - hit.x - size * 0.5).top(0).size(size, slot.length),
                SashAxis::Horizontal => Style::row().left(slot.x - hit.x).top(slot.y - hit.y - size * 0.5).size(slot.length, size),
            };
            ui.container(line.absolute().bg(color)).children(|_| {});
        } else if show_full_line {
            render_accent_bar(ui, slot.axis, style.accent_color);
        } else if show_resting_dots {
            render_three_dots(ui, slot.axis, style.grip_color);
        }
    });

    let hovered = resp.hovered();
    let _ = update_hover_timer(ui, drag, slot.id, hovered, is_dragging);
    if hovered || is_dragging {
        ui.set_cursor(match slot.axis {
            SashAxis::Vertical => CursorIcon::ResizeColumn,
            SashAxis::Horizontal => CursorIcon::ResizeRow,
        });
    }

    if resp.double_clicked() {
        drag.active = None;
        *size = slot.default_size.clamp(slot.min, slot.max);
        return SashOutcome::Reset;
    }

    let pointer_held = ui.input().down && !ui.input().released;
    if resp.pressed() || (drag.active == Some(slot.id) && pointer_held) {
        if let Some((px, py)) = ui.pointer() {
            let current = match slot.axis {
                SashAxis::Vertical => px,
                SashAxis::Horizontal => py,
            };
            if drag.active != Some(slot.id) {
                drag.active = Some(slot.id);
                drag.start_pointer = current;
                drag.start_size = *size;
                return SashOutcome::None;
            }
            let next = compute_sash_drag(
                drag.start_size,
                drag.start_pointer,
                current,
                slot.invert,
                slot.min,
                slot.max,
            );
            if (next - *size).abs() > f32::EPSILON {
                *size = next;
                return SashOutcome::Dragged;
            }
        }
    } else if drag.active == Some(slot.id) {
        drag.active = None;
    }

    SashOutcome::None
}

fn render_three_dots(ui: &mut Ui<'_>, axis: SashAxis, color: Color) {
    let group_style = match axis {
        SashAxis::Vertical => Style::column().gap(3).center(),
        SashAxis::Horizontal => Style::row().gap(3).center(),
    };
    ui.container(group_style).children(|ui| {
        for _ in 0..3 {
            ui.container(Style::row().size(2, 2).rounded(1).bg(color))
                .children(|_| {});
        }
    });
}

fn render_accent_bar(ui: &mut Ui<'_>, axis: SashAxis, color: Color) {
    // `--vscode-sash-hover-size: 4px` (`sash.css:8`, live Electron `07_03` goldens).
    let bar = match axis {
        SashAxis::Vertical => Style::column().w(4).h_fill().bg(color),
        SashAxis::Horizontal => Style::row().h(4).w_fill().bg(color),
    };
    ui.container(bar).children(|_| {});
}

// sash.css:50–61. Keep the enlarged compact target only when there is no gutter.
fn sash_hit_width(id: SashId, gap: f32) -> f32 {
    gap.max(match id {
        SashId::EditorSplit(_) => crate::vsc_ui::SASH_SIZE,
        _ if gap > 0.0 => crate::vsc_ui::SASH_SIZE,
        _ => MIN_SASH_HIT_SIZE,
    })
}

#[test]
fn editor_sash_does_not_capture_its_neighboring_toolbar_buttons() {
    assert_eq!(sash_hit_width(SashId::EditorSplit(1), 0.), 4.);
    assert_eq!(sash_hit_width(SashId::SideBar, 0.), 8.);
    assert_eq!(sash_hit_width(SashId::SideBar, 4.), 4.);
    assert_eq!(sash_hit_width(SashId::Panel, 12.), 12.);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_math_clamps_and_inverts_for_bottom_panel() {
        assert_eq!(compute_sash_drag(260.0, 310.0, 360.0, false, 170.0, 520.0), 310.0);
        assert_eq!(compute_sash_drag(260.0, 310.0, 50.0, false, 170.0, 520.0), 170.0);
        assert_eq!(compute_sash_drag(260.0, 310.0, 900.0, false, 170.0, 520.0), 520.0);
        assert_eq!(compute_sash_drag(240.0, 500.0, 440.0, true, 100.0, 480.0), 300.0);
        assert_eq!(compute_sash_drag(240.0, 500.0, 700.0, true, 100.0, 480.0), 100.0);
    }

    #[test]
    fn hover_delay_activates_only_after_300ms() {
        let mut drag = SashDragState {
            hovered_id: Some(SashId::SideBar),
            hover_started_at: Some(Duration::from_millis(100)),
            ..SashDragState::default()
        };
        assert!(!is_sash_hover_active(&drag, SashId::SideBar, Duration::from_millis(399)));
        assert!(is_sash_hover_active(&drag, SashId::SideBar, Duration::from_millis(400)));
        drag.hovered_id = Some(SashId::Panel);
        assert!(!is_sash_hover_active(&drag, SashId::SideBar, Duration::from_millis(500)));
    }
}
