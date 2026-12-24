//! 6-axis orthogonal workbench shell renderer extracted from `lib.rs` (`DRS-318`).
//!
//! Computes exact non-overlapping zone rectangles via [`slicing::compute_workbench_rects`]
//! and drives zero-allocation placement, `WorkbenchSash` dividers, horizontal/vertical
//! Activity Bar docking, Secondary/Auxiliary Side Bar slot (`DRS-319` hook), `Centered Layout`
//! symmetric gutters, and dynamic frame-rect overlay anchoring.

mod activity_bar;
mod editor_area;
pub mod slicing;
pub mod types;

use cpui::{Rect, Style, Ui};

use crate::sash::{self, SashStyle};
use crate::{WorkbenchApp, to_cpui_color};

pub use slicing::{anchor_overlay_near_caret, clamp_overlay_to_viewport, compute_workbench_rects};
pub use types::{
    ACTIVITY_BAR_ROW_HEIGHT, ActivityBarLocation, CENTERED_EDITOR_MAX_WIDTH,
    DEFAULT_AUXILIARY_BAR_WIDTH, DEFAULT_PANEL_WIDTH, LayoutConfig, MAX_PANEL_HEIGHT,
    MAX_PANEL_WIDTH, MAX_SIDE_BAR_WIDTH, MIN_EDITOR_HEIGHT, MIN_EDITOR_WIDTH, MIN_PANEL_HEIGHT,
    MIN_PANEL_WIDTH, MIN_SIDE_BAR_WIDTH, PanelAlignment, PanelLocation, STATUS_BAR_HEIGHT,
    SashSlot, SideBarLocation, TITLE_BAR_HEIGHT, WorkbenchRects,
};

impl WorkbenchApp {
    /// Returns a copyable snapshot of the active 6-axis [`LayoutConfig`].
    #[must_use]
    pub fn layout_config(&self) -> LayoutConfig {
        LayoutConfig {
            activity_bar_location: self.activity_bar_location,
            side_bar_location: self.side_bar_location,
            panel_location: self.panel_location,
            panel_alignment: self.panel_alignment,
            side_bar_visible: self.side_bar_visible,
            auxiliary_bar_visible: self.auxiliary_bar_visible,
            panel_visible: self.panel_visible,
            status_bar_visible: self.status_bar_visible,
            command_center_visible: self.window_command_center,
            zen_mode: self.zen_mode,
            centered_layout: self.centered_layout,
            side_bar_width: self.side_bar_width,
            auxiliary_bar_width: self.auxiliary_bar_width,
            panel_height: self.panel_height,
            panel_width: self.panel_width,
        }
    }

    /// Computes exact non-overlapping zone rectangles for `bounds`.
    #[must_use]
    pub fn compute_layout_rects(&self, bounds: Rect) -> WorkbenchRects {
        compute_workbench_rects(bounds, self.layout_config(), self.shell_metrics)
    }

    /// Renders all six workbench zones (plus optional Secondary/Auxiliary Side Bar & Centered gutters).
    pub(crate) fn render_six_zones(&mut self, ui: &mut Ui<'_>, win_w: f32, win_h: f32) {
        let config = self.layout_config();
        let metrics = self.shell_metrics;
        let layout = compute_workbench_rects(Rect::new(0.0, 0.0, win_w, win_h), config, metrics);
        self.last_layout = layout;

        let is_modern = metrics.is_modern();
        let root_bg = if metrics.is_floating_cards() {
            to_cpui_color(self.colors.shell_bg)
        } else {
            to_cpui_color(self.colors.editor_bg)
        };

        // Preserve byte-identical Classic default layout tree (`ui.resizable` 1px borders).
        if !is_modern && config.is_default_classic_axes() {
            self.render_classic_default_shell(ui, &layout, root_bg);
            return;
        }

        let side_bar_bg = to_cpui_color(self.colors.side_bar_bg);
        let editor_bg = to_cpui_color(self.colors.editor_bg);
        let panel_bg = to_cpui_color(self.colors.panel_bg);
        let card_border = to_cpui_color(self.colors.card_border);
        let sash_style = SashStyle {
            spacing: layout.gap,
            grip_color: to_cpui_color(self.colors.sash_grip_fg),
            accent_color: to_cpui_color(self.colors.focus_border),
            border_color: to_cpui_color(self.colors.side_bar_border),
        };
        let panel_sash_style = SashStyle {
            border_color: to_cpui_color(self.colors.panel_border),
            ..sash_style
        };

        ui.container(Style::stack().fill().bg(root_bg))
            .children(|ui| {
                if let Some(r) = layout.title_bar_rect {
                    ui.container(Style::column().absolute().left(r.x).top(r.y).w(r.w).h(r.h))
                        .children(|ui| self.render_title_bar(ui));
                }

                if matches!(config.activity_bar_location, ActivityBarLocation::Default)
                    && let Some(r) = layout.activity_bar_rect
                {
                    ui.container(Style::row().absolute().left(r.x).top(r.y).w(r.w).h(r.h))
                        .children(|ui| self.render_activity_bar(ui));
                }

                if let Some(pr) = layout.primary_outer_rect {
                    let style = metrics.apply_card_style(
                        Style::column().absolute().left(pr.x).top(pr.y).w(pr.w).h(pr.h),
                        side_bar_bg,
                        card_border,
                    );
                    ui.container(style).children(|ui| match config.activity_bar_location {
                        ActivityBarLocation::Top if !config.zen_mode => {
                            self.render_activity_bar_horizontal(ui, false);
                            ui.container(Style::column().fill().overflow_hidden())
                                .children(|ui| self.render_side_bar(ui));
                        }
                        ActivityBarLocation::Bottom if !config.zen_mode => {
                            ui.container(Style::column().fill().overflow_hidden())
                                .children(|ui| self.render_side_bar(ui));
                            self.render_activity_bar_horizontal(ui, true);
                        }
                        _ => self.render_side_bar(ui),
                    });
                }

                if let Some(sr) = layout.secondary_side_bar_rect {
                    let style = metrics.apply_card_style(
                        Style::column().absolute().left(sr.x).top(sr.y).w(sr.w).h(sr.h),
                        side_bar_bg,
                        card_border,
                    );
                    ui.container(style)
                        .children(|ui| self.render_auxiliary_bar_slot(ui));
                }

                let er = layout.editor_rect;
                let ec = layout.editor_content_rect;
                let editor_card_style = if !config.zen_mode {
                    metrics.apply_card_style(
                        Style::column().absolute().left(er.x).top(er.y).w(er.w).h(er.h),
                        editor_bg,
                        card_border,
                    )
                } else {
                    Style::column()
                        .absolute()
                        .left(er.x)
                        .top(er.y)
                        .w(er.w)
                        .h(er.h)
                        .bg(editor_bg)
                        .overflow_hidden()
                };
                ui.container(editor_card_style).children(|ui| {
                    if layout.centered_gutter_left.is_some() {
                        let pad_x = (ec.x - er.x).max(0.0);
                        ui.container(Style::row().fill().px(pad_x).bg(editor_bg))
                            .children(|ui| {
                                ui.container(Style::column().w(ec.w).h_fill().overflow_hidden())
                                    .children(|ui| {
                                        self.render_editor_groups_only(ui, ec.w, ec.h, &layout);
                                    });
                            });
                    } else {
                        self.render_editor_groups_only(ui, ec.w, ec.h, &layout);
                    }
                });

                if let Some(pr) = layout.panel_rect {
                    let style = metrics.apply_card_style(
                        Style::column().absolute().left(pr.x).top(pr.y).w(pr.w).h(pr.h),
                        panel_bg,
                        card_border,
                    );
                    ui.container(style).children(|ui| self.render_panel(ui));
                }

                if let Some(slot) = layout.primary_sash {
                    sash::render_sash_slot(
                        ui,
                        slot,
                        &mut self.side_bar_width,
                        &mut self.sash_drag,
                        sash_style,
                    );
                }
                if let Some(slot) = layout.auxiliary_sash {
                    sash::render_sash_slot(
                        ui,
                        slot,
                        &mut self.auxiliary_bar_width,
                        &mut self.sash_drag,
                        sash_style,
                    );
                }
                if let Some(slot) = layout.panel_sash {
                    let target = if config.panel_location.is_horizontal() {
                        &mut self.panel_height
                    } else {
                        &mut self.panel_width
                    };
                    sash::render_sash_slot(
                        ui,
                        slot,
                        target,
                        &mut self.sash_drag,
                        panel_sash_style,
                    );
                }

                if let Some(r) = layout.status_bar_rect {
                    ui.container(Style::column().absolute().left(r.x).top(r.y).w(r.w).h(r.h))
                        .children(|ui| self.render_status_bar(ui));
                }
            });
    }

    fn render_classic_default_shell(
        &mut self,
        ui: &mut Ui<'_>,
        layout: &WorkbenchRects,
        root_bg: cpui::Color,
    ) {
        let editor_w = layout.editor_content_rect.w;
        let group_area_h = layout.editor_content_rect.h;
        ui.container(Style::column().fill().bg(root_bg))
            .children(|ui| {
                if !self.zen_mode {
                    self.render_title_bar(ui);
                }
                ui.container(Style::row().fill()).children(|ui| {
                    if !self.zen_mode {
                        self.render_activity_bar(ui);
                    }
                    if self.side_bar_visible && !self.zen_mode {
                        let mut width = self.side_bar_width;
                        ui.resizable(&mut width)
                            .min(170)
                            .max(520)
                            .first(|ui| self.render_side_bar(ui))
                            .second(|ui| {
                                self.render_classic_editor_and_panel(ui, editor_w, group_area_h, layout);
                            });
                        self.side_bar_width = width;
                    } else {
                        self.render_classic_editor_and_panel(ui, editor_w, group_area_h, layout);
                    }
                });
                if !self.zen_mode && self.status_bar_visible {
                    self.render_status_bar(ui);
                }
            });
    }

    fn render_classic_editor_and_panel(
        &mut self,
        ui: &mut Ui<'_>,
        editor_w: f32,
        group_area_h: f32,
        layout: &WorkbenchRects,
    ) {
        if self.panel_visible && !self.zen_mode {
            let mut height = self.panel_height;
            ui.resizable(&mut height)
                .vertical()
                .size_second()
                .min(100)
                .max(480)
                .first(|ui| self.render_editor_groups_only(ui, editor_w, group_area_h, layout))
                .second(|ui| self.render_panel(ui));
            self.panel_height = height;
        } else {
            self.render_editor_groups_only(ui, editor_w, group_area_h, layout);
        }
    }

    /// Clean placeholder slot rendered inside `secondary_side_bar_rect` (`DRS-319` hook).
    fn render_auxiliary_bar_slot(&mut self, ui: &mut Ui<'_>) {
        let is_modern = self.shell_metrics.is_modern();
        let fg = to_cpui_color(self.colors.side_bar_fg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let label = self
            .shell_metrics
            .header_label("SECONDARY SIDE BAR", "Secondary Side Bar");
        ui.container(Style::column().fill().overflow_hidden())
            .children(|ui| {
                ui.container(Style::row().w_fill().h(35).px(12).items_center())
                    .children(|ui| {
                        let hdr = ui.text(label).text_size(if is_modern { 12 } else { 11 });
                        if is_modern {
                            hdr.font_medium().text_color(fg);
                        } else {
                            hdr.font_semibold().text_color(muted);
                        }
                    });
                ui.container(Style::column().fill().p(12)).children(|ui| {
                    ui.text("Secondary Side Bar ready for view containers.")
                        .text_sm()
                        .text_color(muted);
                });
            });
    }
}
