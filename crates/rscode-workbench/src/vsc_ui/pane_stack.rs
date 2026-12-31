//! Reusable VS Code `1.151.1` vertical accordion container (`paneview.css`, `ADR-0005` Decision F).
//!
//! Geometry matches `specs/vscode-1.151.1-ref/ref-dom-boxes.json`:
//! - `22px` collapsible pane headers (`PANE_HEADER_HEIGHT`, `--pane-header-size`)
//! - Left `▸`/`▾` chevron, `11px` title, optional hover/right-side action icons
//! - Horizontal `4px` drag sash between consecutive expanded panes (`sash.hoverBorder` after `300ms`)
//! - Zero heap allocations on settled frames (fixed stack arrays, zero per-frame `Vec`s)

use std::time::Duration;

use cpui::{Color, CursorIcon, Rect, Response, Style, Ui};

use crate::sash::SASH_HOVER_DELAY;
use crate::vsc_ui::{PANE_HEADER_HEIGHT, PANE_HEADER_MODERN_HEIGHT};

/// Maximum number of stacked panes tracked without heap allocation.
pub const MAX_PANE_STACK_ITEMS: usize = 8;

/// Minimum hit zone height for horizontal pane-stack divider sashes.
const MIN_PANE_SASH_HIT_H: f32 = 6.0;

/// Descriptor for one visible pane inside [`VscPaneStack`].
#[derive(Clone, Copy, Debug)]
pub struct PaneDescriptor<'a> {
    /// Stable string key (e.g. `"folders"`, `"outline"`, `"timeline"`).
    pub key: &'static str,
    /// Display title rendered inside the `22px` header.
    pub title: &'a str,
    /// Whether this pane's body is expanded.
    pub expanded: bool,
    /// Relative height weight. Zero requests only the minimum beside weighted panes.
    pub ratio: f32,
    /// Minimum body height when expanded (logical pixels).
    pub min_body_h: f32,
}

/// Colors applied by [`VscPaneStack`] derived from `WorkbenchColors`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaneStackColors {
    /// `--vscode-sideBarSectionHeader-background`
    pub header_bg: Color,
    /// `--vscode-sideBarSectionHeader-foreground`
    pub header_fg: Color,
    /// `--vscode-sideBarSectionHeader-border`
    pub header_border: Color,
    /// Subtle hover fill on pane headers
    pub header_hover_bg: Color,
    /// Muted chevron foreground
    pub chevron_fg: Color,
    /// `--vscode-sash-hoverBorder`
    pub sash_hover_border: Color,
    /// Whether hairline top border should be drawn in classic mode
    pub show_header_border: bool,
}

/// Copyable runtime state for [`VscPaneStack`] (zero heap allocations).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VscPaneStackState {
    /// Last observed total container height (used to convert drag px deltas to ratios).
    pub last_total_height: f32,
    /// Last rendered pane count.
    pub last_count: usize,
    /// Last rendered `22px` header rects indexed by visible pane ordinal.
    pub header_rects: [Rect; MAX_PANE_STACK_ITEMS],
    /// Last rendered body rects indexed by visible pane ordinal.
    pub body_rects: [Rect; MAX_PANE_STACK_ITEMS],
    /// Last rendered horizontal sash rects indexed by upper visible pane ordinal.
    pub sash_rects: [Option<Rect>; MAX_PANE_STACK_ITEMS],
    /// Active drag state `(upper_ordinal, lower_ordinal)`.
    pub drag_pair: Option<(usize, usize)>,
    /// Pointer Y coordinate when drag started.
    pub drag_start_y: f32,
    /// Upper pane body height when drag started.
    pub drag_start_upper_h: f32,
    /// Lower pane body height when drag started.
    pub drag_start_lower_h: f32,
    /// Sash ordinal currently hovered (for `300ms` `sash.hoverBorder` delay).
    pub hovered_sash: Option<usize>,
    /// `ui.elapsed()` timestamp when `hovered_sash` was entered.
    pub hover_started_at: Option<Duration>,
    /// Header ordinal currently hovered by the pointer.
    pub hovered_header: Option<usize>,
}

impl Default for VscPaneStackState {
    fn default() -> Self {
        Self {
            last_total_height: 0.0,
            last_count: 0,
            header_rects: [Rect::default(); MAX_PANE_STACK_ITEMS],
            body_rects: [Rect::default(); MAX_PANE_STACK_ITEMS],
            sash_rects: [None; MAX_PANE_STACK_ITEMS],
            drag_pair: None,
            drag_start_y: 0.0,
            drag_start_upper_h: 0.0,
            drag_start_lower_h: 0.0,
            hovered_sash: None,
            hover_started_at: None,
            hovered_header: None,
        }
    }
}

/// Event emitted by rendering one frame of [`VscPaneStack`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneStackEvent {
    /// No user interaction mutated pane layout.
    None,
    /// User clicked the header of visible pane ordinal `idx` to toggle expand/collapse.
    ToggleExpanded(usize),
    /// User dragged the divider between visible pane ordinals `upper` and `lower`,
    /// yielding their new proportional ratios `(upper_ratio, lower_ratio)`.
    ResizedPair {
        /// Visible ordinal of the upper expanded pane.
        upper: usize,
        /// Visible ordinal of the lower expanded pane.
        lower: usize,
        /// New positive weight for `upper`.
        upper_ratio: f32,
        /// New positive weight for `lower`.
        lower_ratio: f32,
    },
}

/// Pure, zero-allocation proportional height allocator for a vertical pane stack.
///
/// Writes exact pixel body heights into `out_body_h[..panes.len()]`:
/// - Every visible pane reserves `header_h` (`22px`).
/// - Collapsed panes receive `0.0` body height.
/// - Remaining height is shared proportionally across expanded panes according to `ratio`,
///   respecting `min_body_h` whenever space allows.
/// - When only one pane is expanded, it automatically absorbs **100%** of remaining height.
pub fn compute_pane_heights(
    total_h: f32,
    header_h: f32,
    panes: &[PaneDescriptor<'_>],
    out_body_h: &mut [f32],
) {
    let n = panes.len().min(out_body_h.len());
    for h in &mut out_body_h[..n] {
        *h = 0.0;
    }
    if n == 0 {
        return;
    }
    let avail = (total_h - (n as f32) * header_h).max(0.0);
    if avail <= 0.0 {
        return;
    }

    // If no pane can absorb the spare height by weight, divide it equally.
    let floor = if panes[..n].iter().any(|p| p.expanded && p.ratio > 0.) {
        0.
    } else {
        1.
    };
    let mut expanded_count = 0_usize;
    let mut weight_sum = 0.0_f32;
    let mut min_sum = 0.0_f32;
    for pane in &panes[..n] {
        if pane.expanded {
            expanded_count += 1;
            weight_sum += pane.ratio.max(floor);
            min_sum += pane.min_body_h.max(0.0);
        }
    }
    if expanded_count == 0 {
        return;
    }
    if expanded_count == 1 {
        for (i, pane) in panes[..n].iter().enumerate() {
            if pane.expanded {
                out_body_h[i] = avail;
                break;
            }
        }
        return;
    }

    if min_sum >= avail {
        let scale = avail / min_sum.max(1.0);
        for (i, pane) in panes[..n].iter().enumerate() {
            if pane.expanded {
                out_body_h[i] = (pane.min_body_h.max(0.0) * scale).max(0.0);
            }
        }
        return;
    }

    // Proportional distribution with iterative minimum clamping (bounded to MAX_PANE_STACK_ITEMS).
    let mut locked = [false; MAX_PANE_STACK_ITEMS];
    let mut remaining_avail = avail;
    let mut remaining_weight = weight_sum;
    for _ in 0..n.min(MAX_PANE_STACK_ITEMS) {
        let mut clamped_any = false;
        for (i, pane) in panes[..n].iter().enumerate() {
            if !pane.expanded || (i < MAX_PANE_STACK_ITEMS && locked[i]) {
                continue;
            }
            let w = pane.ratio.max(floor);
            let share = remaining_avail * (w / remaining_weight.max(0.001));
            let min_h = pane.min_body_h.max(0.0);
            if share < min_h {
                out_body_h[i] = min_h;
                if i < MAX_PANE_STACK_ITEMS {
                    locked[i] = true;
                }
                remaining_avail = (remaining_avail - min_h).max(0.0);
                remaining_weight = (remaining_weight - w).max(0.0);
                clamped_any = true;
            }
        }
        if !clamped_any {
            break;
        }
    }
    for (i, pane) in panes[..n].iter().enumerate() {
        if pane.expanded && !(i < MAX_PANE_STACK_ITEMS && locked[i]) {
            let w = pane.ratio.max(floor);
            out_body_h[i] = remaining_avail * (w / remaining_weight.max(0.001));
        }
    }
}

#[test]
fn zero_weight_panes_take_their_minimum_unless_all_weights_are_zero() {
    let pane = PaneDescriptor { key: "", title: "", expanded: true, ratio: 0., min_body_h: 120. };
    let mut heights = [0.; 2];
    let flex = PaneDescriptor { ratio: 0.05, ..pane };
    compute_pane_heights(1056., 28., &[flex, pane], &mut heights);
    assert_eq!(heights, [880., 120.]);
    compute_pane_heights(1056., 28., &[pane, pane], &mut heights);
    assert_eq!(heights, [500., 500.]);
}

/// Computes new `(upper_ratio, lower_ratio)` from a sash pixel drag while conserving their sum.
#[must_use]
pub fn compute_pair_drag_ratios(
    upper_start_h: f32,
    lower_start_h: f32,
    delta_y: f32,
    upper_min_h: f32,
    lower_min_h: f32,
    ratio_sum: f32,
) -> (f32, f32) {
    let total_h = (upper_start_h + lower_start_h).max(1.0);
    let min_u = upper_min_h.min(total_h * 0.5);
    let min_l = lower_min_h.min(total_h * 0.5);
    let max_u = (total_h - min_l).max(min_u);
    let next_u = (upper_start_h + delta_y).clamp(min_u, max_u);
    let next_l = (total_h - next_u).max(0.0);
    let sum = ratio_sum.max(0.02);
    let u_ratio = (sum * (next_u / total_h)).max(0.01);
    let l_ratio = (sum * (next_l / total_h)).max(0.01);
    (u_ratio, l_ratio)
}

/// Locked VS Code `paneview.css` vertical accordion stack primitive.
pub struct VscPaneStack;

impl VscPaneStack {
    /// Renders a vertical stack of collapsible panes with `22px` headers and horizontal sashes.
    ///
    /// - `render_header_actions(ui, idx, hovered)` renders optional right-aligned header buttons.
    /// - `on_header_response(ui, idx, &resp)` hooks tooltips, context menus, or relocation drags.
    /// - `render_body(ui, idx, body_h)` renders the expanded body contents for pane ordinal `idx`.
    #[allow(clippy::too_many_arguments)]
    pub fn show<C>(
        ui: &mut Ui<'_>,
        ctx: &mut C,
        state: &mut VscPaneStackState,
        panes: &[PaneDescriptor<'_>],
        colors: PaneStackColors,
        mut render_chevron: impl FnMut(&mut C, &mut Ui<'_>, usize, bool, Color),
        mut render_header_actions: impl FnMut(&mut C, &mut Ui<'_>, usize, bool),
        mut on_header_response: impl FnMut(&mut C, &mut Ui<'_>, usize, &Response),
        mut render_body: impl FnMut(&mut C, &mut Ui<'_>, usize, f32),
    ) -> PaneStackEvent {
        let count = panes.len().min(MAX_PANE_STACK_ITEMS);
        state.last_count = count;
        state.sash_rects = [None; MAX_PANE_STACK_ITEMS];

        let mut body_heights = [0.0_f32; MAX_PANE_STACK_ITEMS];
        let header_h = if crate::vsc_ui::VscPalette::current().modern_ui {
            PANE_HEADER_MODERN_HEIGHT
        } else {
            PANE_HEADER_HEIGHT
        };
        let avail_total = if state.last_total_height > 1.0 {
            state.last_total_height
        } else {
            (count as f32) * header_h + 240.0
        };
        compute_pane_heights(avail_total, header_h, &panes[..count], &mut body_heights);

        let mut event = PaneStackEvent::None;
        let mut next_hovered_header: Option<usize> = None;
        let mut active_sash_hovered: Option<usize> = None;
        let now = ui.elapsed();
        let pointer_y = ui.pointer().map(|(_, y)| y);

        // Precompute next expanded ordinal for each expanded pane to place sashes cleanly.
        let mut next_expanded = [None; MAX_PANE_STACK_ITEMS];
        let mut last_exp: Option<usize> = None;
        for i in (0..count).rev() {
            if panes[i].expanded {
                next_expanded[i] = last_exp;
                last_exp = Some(i);
            }
        }

        let (_, outer_resp) = ui
            .container(Style::stack().fill().overflow_hidden())
            .children_with_response(|ui| {
                ui.container(Style::column().fill().overflow_hidden())
                    .children(|ui| {
                        for (idx, pane) in panes[..count].iter().enumerate() {
                            let show_top_border = idx > 0 && colors.show_header_border;
                            let is_hdr_hovered = state.hovered_header == Some(idx);

                            let (_, hdr_resp) = ui.key(idx as u64 + 10_000, |ui| {
                                ui.container(
                                    Style::column().w_fill().h(header_h).bg(colors.header_bg),
                                )
                                .hover(|s| s.bg(colors.header_hover_bg))
                                .children_with_response(|ui| {
                                    if show_top_border {
                                        if crate::vsc_ui::VscPalette::current().modern_ui {
                                            ui.container(Style::column().w_fill().h(1).px(8))
                                                .children(|ui| {
                                                    ui.container(
                                                        Style::row()
                                                            .w_fill()
                                                            .h(1)
                                                            .bg(colors.header_border),
                                                    )
                                                    .children(|_| {});
                                                });
                                        } else {
                                            ui.container(
                                                Style::row()
                                                    .w_fill()
                                                    .h(1)
                                                    .bg(colors.header_border),
                                            )
                                            .children(|_| {});
                                        }
                                    }
                                    let inner_h = if show_top_border {
                                        header_h - 1.0
                                    } else {
                                        header_h
                                    };
                                    let hdr_pl = if crate::vsc_ui::VscPalette::current().modern_ui {
                                        8
                                    } else {
                                        2
                                    };
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h(inner_h)
                                            .pl(hdr_pl)
                                            .pr(8)
                                            .gap(4)
                                            .items_center()
                                            .justify_between(),
                                    )
                                    .children(|ui| {
                                        ui.row()
                                            .h(inner_h)
                                            .gap(4)
                                            .items_center()
                                            .children(|ui| {
                                                render_chevron(ctx, ui, idx, pane.expanded, colors.chevron_fg);
                                                ui.text(pane.title)
                                                    .text_size(11)
                                                    .font_semibold()
                                                    .text_color(colors.header_fg);
                                            });
                                        // Classic's 1px separator shares the 22px action row.
                                        let action_h = inner_h.max(PANE_HEADER_HEIGHT);
                                        ui.row()
                                            .h(action_h)
                                            .mt(inner_h - action_h)
                                            .gap(2)
                                            .items_center()
                                            .children(|ui| {
                                                render_header_actions(ctx, ui, idx, is_hdr_hovered);
                                            });
                                    });
                                })
                            });

                            let hdr_rect = hdr_resp.rect();
                            state.header_rects[idx] = hdr_rect;
                            if hdr_resp.hovered() {
                                next_hovered_header = Some(idx);
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if hdr_resp.clicked() && state.drag_pair.is_none() {
                                event = PaneStackEvent::ToggleExpanded(idx);
                            }
                            on_header_response(ctx, ui, idx, &hdr_resp);

                            if pane.expanded {
                                let body_h = body_heights[idx];
                                let (_, body_resp) = ui
                                    .container(
                                        Style::column()
                                            .w_fill()
                                            .h(body_h)
                                            .overflow_hidden(),
                                    )
                                    .children_with_response(|ui| {
                                        render_body(ctx, ui, idx, body_h);
                                    });
                                state.body_rects[idx] = body_resp.rect();
                            } else {
                                state.body_rects[idx] = Rect::new(hdr_rect.x, hdr_rect.y + hdr_rect.h, hdr_rect.w, 0.0);
                            }
                        }
                    });

                // Render interactive horizontal sashes between consecutive expanded panes.
                if count == 0 {
                    return;
                }
                let outer_top = state.header_rects[0].y;
                for (upper, &lower_opt) in next_expanded[..count].iter().enumerate() {
                    let Some(lower) = lower_opt else {
                        continue;
                    };
                    let lower_hdr = state.header_rects[lower];
                    if lower_hdr.w <= 1.0 {
                        continue;
                    }
                    let seam_y = (lower_hdr.y - outer_top - MIN_PANE_SASH_HIT_H * 0.5).max(0.0);
                    let is_dragging = state.drag_pair == Some((upper, lower));
                    let hover_ready = is_dragging
                        || (state.hovered_sash == Some(upper)
                            && state
                                .hover_started_at
                                .is_some_and(|t| now.saturating_sub(t) >= SASH_HOVER_DELAY));

                    let (_, sash_resp) = ui
                        .key(upper as u64 + 20_000, |ui| {
                            ui.container(
                                Style::row()
                                    .absolute()
                                    .left(0)
                                    .right(0)
                                    .top(seam_y)
                                    .h(MIN_PANE_SASH_HIT_H)
                                    .items_center(),
                            )
                            .children_with_response(|ui| {
                                if hover_ready {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h(2)
                                            .bg(colors.sash_hover_border),
                                    )
                                    .children(|_| {});
                                }
                            })
                        });
                    state.sash_rects[upper] = Some(sash_resp.rect());

                    if sash_resp.hovered() || is_dragging {
                        active_sash_hovered = Some(upper);
                        ui.set_cursor(CursorIcon::ResizeRow);
                    }

                    if sash_resp.pressed() {
                        if let Some(py) = pointer_y {
                            if state.drag_pair != Some((upper, lower)) {
                                state.drag_pair = Some((upper, lower));
                                state.drag_start_y = py;
                                state.drag_start_upper_h = body_heights[upper];
                                state.drag_start_lower_h = body_heights[lower];
                            } else {
                                let delta_y = py - state.drag_start_y;
                                let pair_h = body_heights[upper] + body_heights[lower];
                                if delta_y.abs() > 0.5 && pair_h > panes[upper].min_body_h + panes[lower].min_body_h {
                                    // A pane at its minimum can have zero weight. Use its
                                    // flexible neighbour's scale so other panes stay put.
                                    let scale = |i: usize| panes[i].ratio / body_heights[i].max(1.);
                                    let pair_scale = scale(upper).max(scale(lower));
                                    // All-zero stacks start with equal unit weights.
                                    let ratio_sum = if pair_scale > 0. { pair_scale * pair_h } else { 2. };
                                    let (ur, lr) = compute_pair_drag_ratios(
                                        state.drag_start_upper_h,
                                        state.drag_start_lower_h,
                                        delta_y,
                                        panes[upper].min_body_h,
                                        panes[lower].min_body_h,
                                        ratio_sum,
                                    );
                                    event = PaneStackEvent::ResizedPair {
                                        upper,
                                        lower,
                                        upper_ratio: ur,
                                        lower_ratio: lr,
                                    };
                                }
                            }
                        }
                    } else if is_dragging {
                        state.drag_pair = None;
                    }
                }
            });

        // Update hover timer with a single one-shot repaint when waiting for 300ms delay.
        if let Some(sash_idx) = active_sash_hovered {
            if state.drag_pair.is_none() {
                if state.hovered_sash != Some(sash_idx) {
                    state.hovered_sash = Some(sash_idx);
                    state.hover_started_at = Some(now);
                    ui.request_repaint_after(SASH_HOVER_DELAY);
                } else if let Some(start) = state.hover_started_at {
                    let elapsed = now.saturating_sub(start);
                    if elapsed < SASH_HOVER_DELAY {
                        ui.request_repaint_after(SASH_HOVER_DELAY - elapsed);
                    }
                }
            }
        } else if state.hovered_sash.is_some() {
            state.hovered_sash = None;
            state.hover_started_at = None;
        }

        state.hovered_header = next_hovered_header;

        let prev_total = state.last_total_height;
        let outer_h = outer_resp.rect().h;
        if outer_h > 1.0 && (outer_h - prev_total).abs() > 0.5 {
            state.last_total_height = outer_h;
            if prev_total > 1.0 {
                ui.request_repaint();
            }
        }

        event
    }
}
