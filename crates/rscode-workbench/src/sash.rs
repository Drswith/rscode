//! Pure-CPU, zero-allocation `WorkbenchSash` for Modern UI card spacing gaps.
//!
//! Features:
//! - Hit target stays comfortable (`>= 8px`) even when `panels.spacing == 0` (`Modern compact`).
//! - Resting 3-dot grip rendered in `sash_grip_fg` (`40%` alpha) when spacing permits.
//! - Hover and active drag highlight with the theme accent color.
//! - Double-click resets the controlled pane size back to its canonical default (`260` / `240`).

use cpui::{Color, CursorIcon, Style, Ui};

/// Default Primary Side Bar width restored on sash double-click.
pub const DEFAULT_SIDE_BAR_WIDTH: f32 = 260.0;
/// Default Bottom Panel height restored on sash double-click.
pub const DEFAULT_PANEL_HEIGHT: f32 = 240.0;
/// Minimum interactive hit zone thickness even when visual gap is `0px`.
pub const MIN_SASH_HIT_SIZE: f32 = 8.0;

/// Identifies which workbench sash is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SashId {
    /// Vertical divider between Primary Side Bar and its adjacent zone.
    SideBar,
    /// Vertical divider between Secondary/Auxiliary Side Bar and its adjacent zone.
    AuxiliaryBar,
    /// Divider between Editor Group area and Panel (horizontal or vertical).
    Panel,
}

/// Drag orientation for a `WorkbenchSash` overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SashAxis {
    /// Vertical line dragged horizontally (adjusts width).
    Vertical,
    /// Horizontal line dragged vertically (adjusts height).
    Horizontal,
}

/// Copyable drag state stored on `WorkbenchApp` (zero heap allocations).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SashDragState {
    /// Currently active sash drag, if any.
    pub active: Option<SashId>,
    /// Pointer coordinate along the drag axis when the press began.
    pub start_pointer: f32,
    /// Controlled pane size when the press began.
    pub start_size: f32,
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

/// Visual styling bundle for [`render_sash_overlay`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SashStyle {
    /// Visual card gap (`panels.spacing`).
    pub spacing: f32,
    /// Resting 3-dot grip color (`modernUI.sashGripForeground`, 40% alpha).
    pub grip_color: Color,
    /// Highlight color drawn while hovered or dragging.
    pub accent_color: Color,
    /// Subtle hairline border color used when `spacing == 0` (`Modern compact`).
    pub border_color: Color,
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

/// Renders an absolutely-positioned interactive sash overlay centered on `seam_pos`
/// inside the enclosing `Style::stack()` container.
///
/// The visual gap is owned by the caller's layout (`spacing` px wide/tall), while this overlay
/// guarantees at least [`MIN_SASH_HIT_SIZE`] px of draggable surface even at `spacing == 0`.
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
    let hit_thickness = style.spacing.max(MIN_SASH_HIT_SIZE);
    let offset = (seam_pos - (hit_thickness - style.spacing) * 0.5).max(0.0);
    let is_dragging = drag.active == Some(id);
    let show_resting_dots = style.spacing >= 3.0;
    let is_zero_gap = style.spacing < 0.5;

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
        if is_zero_gap && !is_dragging {
            let line = match axis {
                SashAxis::Vertical => Style::column().w(1).h_fill().bg(style.border_color),
                SashAxis::Horizontal => Style::row().h(1).w_fill().bg(style.border_color),
            };
            ui.container(line).children(|_| {});
        } else if is_dragging {
            render_accent_bar(ui, axis, style.accent_color);
        } else if show_resting_dots {
            render_three_dots(ui, axis, style.grip_color);
        }
    });

    let hovered = resp.hovered();
    if hovered && !is_dragging {
        // Draw crisp hover accent pill directly centered over the seam.
        let hover_style = match axis {
            SashAxis::Vertical => Style::column()
                .absolute()
                .left((seam_pos + style.spacing * 0.5 - 1.0).max(0.0))
                .top(0)
                .bottom(0)
                .w(2)
                .center(),
            SashAxis::Horizontal => Style::row()
                .absolute()
                .top((seam_pos + style.spacing * 0.5 - 1.0).max(0.0))
                .left(0)
                .right(0)
                .h(2)
                .center(),
        };
        ui.container(hover_style).children(|ui| {
            let pill = match axis {
                SashAxis::Vertical => Style::column().w(2).h(36).rounded(1).bg(style.accent_color),
                SashAxis::Horizontal => Style::row().h(2).w(36).rounded(1).bg(style.accent_color),
            };
            ui.container(pill).children(|_| {});
        });
    }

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

    if resp.pressed() {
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

/// Renders an absolutely-positioned sash overlay using exact window-relative coordinates
/// from [`crate::layout::SashSlot`], supporting all 6 layout axes and 4 panel alignments.
pub fn render_sash_slot(
    ui: &mut Ui<'_>,
    slot: crate::layout::SashSlot,
    size: &mut f32,
    drag: &mut SashDragState,
    style: SashStyle,
) -> SashOutcome {
    let hit_thickness = slot.gap.max(MIN_SASH_HIT_SIZE);
    let pad = (hit_thickness - slot.gap) * 0.5;
    let is_dragging = drag.active == Some(slot.id);
    let show_resting_dots = slot.gap >= 3.0;
    let is_zero_gap = slot.gap < 0.5;

    let hit_style = match slot.axis {
        SashAxis::Vertical => Style::column()
            .absolute()
            .left((slot.x - pad).max(0.0))
            .top(slot.y)
            .w(hit_thickness)
            .h(slot.length)
            .center(),
        SashAxis::Horizontal => Style::row()
            .absolute()
            .left(slot.x)
            .top((slot.y - pad).max(0.0))
            .w(slot.length)
            .h(hit_thickness)
            .center(),
    };

    let (_, resp) = ui.container(hit_style).children_with_response(|ui| {
        if is_zero_gap && !is_dragging {
            let line = match slot.axis {
                SashAxis::Vertical => Style::column().w(1).h_fill().bg(style.border_color),
                SashAxis::Horizontal => Style::row().h(1).w_fill().bg(style.border_color),
            };
            ui.container(line).children(|_| {});
        } else if is_dragging {
            render_accent_bar(ui, slot.axis, style.accent_color);
        } else if show_resting_dots {
            render_three_dots(ui, slot.axis, style.grip_color);
        }
    });

    let hovered = resp.hovered();
    if hovered && !is_dragging {
        let hover_style = match slot.axis {
            SashAxis::Vertical => Style::column()
                .absolute()
                .left((slot.x + slot.gap * 0.5 - 1.0).max(0.0))
                .top(slot.y)
                .w(2)
                .h(slot.length)
                .center(),
            SashAxis::Horizontal => Style::row()
                .absolute()
                .left(slot.x)
                .top((slot.y + slot.gap * 0.5 - 1.0).max(0.0))
                .w(slot.length)
                .h(2)
                .center(),
        };
        ui.container(hover_style).children(|ui| {
            let pill = match slot.axis {
                SashAxis::Vertical => Style::column().w(2).h(36).rounded(1).bg(style.accent_color),
                SashAxis::Horizontal => Style::row().h(2).w(36).rounded(1).bg(style.accent_color),
            };
            ui.container(pill).children(|_| {});
        });
    }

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

    if resp.pressed() {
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
    let bar = match axis {
        SashAxis::Vertical => Style::column().w(2).h_fill().bg(color),
        SashAxis::Horizontal => Style::row().h(2).w_fill().bg(color),
    };
    ui.container(bar).children(|_| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_math_clamps_and_inverts_for_bottom_panel() {
        // Side bar drag right grows width.
        assert_eq!(compute_sash_drag(260.0, 310.0, 360.0, false, 170.0, 520.0), 310.0);
        // Clamps to min/max.
        assert_eq!(compute_sash_drag(260.0, 310.0, 50.0, false, 170.0, 520.0), 170.0);
        assert_eq!(compute_sash_drag(260.0, 310.0, 900.0, false, 170.0, 520.0), 520.0);
        // Bottom panel drag up (smaller y) grows height.
        assert_eq!(compute_sash_drag(240.0, 500.0, 440.0, true, 100.0, 480.0), 300.0);
        assert_eq!(compute_sash_drag(240.0, 500.0, 700.0, true, 100.0, 480.0), 100.0);
    }
}
