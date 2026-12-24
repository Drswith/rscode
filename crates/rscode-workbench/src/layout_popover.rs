//! Floating pure-CPU Title Bar `Customize Layout` popover (`DRS-319`, `ADR-0004` Decision D).
//!
//! Zero disk I/O and zero CST parsing inside `App::ui()`: every persistent setting toggle
//! updates live workbench state immediately and dispatches its lossless JSONC CST mutation
//! off-thread through `SettingsIoWorker`.

use cpui::{Color, CursorIcon, Key, Place, Rect, Style, Ui};
use rscode_workspace::CommandId;
use serde_json::Value;

use crate::layout::{ActivityBarLocation, PanelAlignment, SideBarLocation};
use crate::settings_editor::SettingsScopeTab;
use crate::shell_metrics::{ShellMetrics, ShellMode};
use crate::{WorkbenchApp, render_codicon, to_cpui_color, transparent};

/// Action emitted when clicking a row or button inside the `Customize Layout` popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutPopoverAction {
    /// Toggle Primary Side Bar visibility.
    TogglePrimarySideBar,
    /// Toggle Secondary/Auxiliary Side Bar visibility.
    ToggleSecondarySideBar,
    /// Toggle Panel visibility.
    TogglePanel,
    /// Toggle Status Bar visibility (`workbench.statusBar.visible`).
    ToggleStatusBar,
    /// Toggle Activity Bar visibility (`workbench.activityBar.location` `default` / `hidden`).
    ToggleActivityBar,
    /// Set `workbench.sideBar.location = "left"`.
    SideBarLeft,
    /// Set `workbench.sideBar.location = "right"`.
    SideBarRight,
    /// Set `workbench.panel.alignment = "center"`.
    PanelAlignCenter,
    /// Set `workbench.panel.alignment = "justify"`.
    PanelAlignJustify,
    /// Set `workbench.panel.alignment = "left"`.
    PanelAlignLeft,
    /// Set `workbench.panel.alignment = "right"`.
    PanelAlignRight,
    /// Set `window.density.layout = "default"`.
    DensityDefault,
    /// Set `window.density.layout = "compact"`.
    DensityCompact,
    /// Toggle Zen Mode focus state.
    ToggleZenMode,
    /// Toggle Centered Layout focus state.
    ToggleCenteredLayout,
    /// Execute `workbench.action.resetViewLocations`.
    ResetViewLocations,
}

const MAX_HIT_RECTS: usize = 16;

/// Copyable zero-allocation state for the floating `Customize Layout` popover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutPopoverState {
    /// Whether the popover is currently open.
    pub open: bool,
    /// Anchor button rect captured from the Title Bar `Customize Layout` button.
    pub anchor_rect: Option<Rect>,
    /// Last rendered popover bounds (used for hit-testing & tests).
    pub last_rect: Option<Rect>,
    /// Fixed-size zero-alloc table of rendered control hit rects.
    hit_rects: [Option<(LayoutPopoverAction, Rect)>; MAX_HIT_RECTS],
    hit_count: usize,
}

impl Default for LayoutPopoverState {
    fn default() -> Self {
        Self {
            open: false,
            anchor_rect: None,
            last_rect: None,
            hit_rects: [None; MAX_HIT_RECTS],
            hit_count: 0,
        }
    }
}

impl LayoutPopoverState {
    /// Closes the popover and clears cached hit rects.
    pub fn close(&mut self) {
        self.open = false;
        self.last_rect = None;
        self.hit_count = 0;
    }

    /// Returns the last rendered `Rect` of a popover control button.
    #[must_use]
    pub fn item_rect(&self, action: LayoutPopoverAction) -> Option<Rect> {
        self.hit_rects[..self.hit_count]
            .iter()
            .flatten()
            .find(|(a, _)| *a == action)
            .map(|(_, r)| *r)
    }

    fn clear_hits(&mut self) {
        self.hit_count = 0;
    }

    fn push_hit(&mut self, action: LayoutPopoverAction, rect: Rect) {
        if self.hit_count < MAX_HIT_RECTS {
            self.hit_rects[self.hit_count] = Some((action, rect));
            self.hit_count += 1;
        }
    }
}

impl WorkbenchApp {
    /// Returns the last rendered bounds of the `Customize Layout` popover (if open).
    #[must_use]
    pub fn layout_popover_rect(&self) -> Option<Rect> {
        self.layout_popover.last_rect
    }

    /// Applies a [`LayoutPopoverAction`], updating live workbench state immediately and
    /// persisting setting-backed keys off-thread via `SettingsIoWorker` (zero UI-thread I/O).
    pub fn apply_layout_popover_action(&mut self, action: LayoutPopoverAction) {
        match action {
            LayoutPopoverAction::TogglePrimarySideBar => {
                self.side_bar_visible = !self.side_bar_visible;
            }
            LayoutPopoverAction::ToggleSecondarySideBar => {
                self.auxiliary_bar_visible = !self.auxiliary_bar_visible;
            }
            LayoutPopoverAction::TogglePanel => {
                self.panel_visible = !self.panel_visible;
            }
            LayoutPopoverAction::ToggleStatusBar => {
                let next = !self.status_bar_visible;
                self.status_bar_visible = next;
                self.enqueue_setting_mutation(
                    SettingsScopeTab::User,
                    None,
                    "workbench.statusBar.visible".to_owned(),
                    Some(Value::Bool(next)),
                );
            }
            LayoutPopoverAction::ToggleActivityBar => {
                let next = if matches!(self.activity_bar_location, ActivityBarLocation::Hidden) {
                    ActivityBarLocation::Default
                } else {
                    ActivityBarLocation::Hidden
                };
                self.activity_bar_location = next;
                self.enqueue_setting_mutation(
                    SettingsScopeTab::User,
                    None,
                    "workbench.activityBar.location".to_owned(),
                    Some(Value::String(next.as_str().to_owned())),
                );
            }
            LayoutPopoverAction::SideBarLeft => self.set_side_bar_location(SideBarLocation::Left),
            LayoutPopoverAction::SideBarRight => self.set_side_bar_location(SideBarLocation::Right),
            LayoutPopoverAction::PanelAlignCenter => {
                self.set_panel_alignment(PanelAlignment::Center);
            }
            LayoutPopoverAction::PanelAlignJustify => {
                self.set_panel_alignment(PanelAlignment::Justify);
            }
            LayoutPopoverAction::PanelAlignLeft => self.set_panel_alignment(PanelAlignment::Left),
            LayoutPopoverAction::PanelAlignRight => {
                self.set_panel_alignment(PanelAlignment::Right);
            }
            LayoutPopoverAction::DensityDefault => self.set_window_density("default"),
            LayoutPopoverAction::DensityCompact => self.set_window_density("compact"),
            LayoutPopoverAction::ToggleZenMode => {
                self.execute_command(CommandId::TOGGLE_ZEN_MODE);
            }
            LayoutPopoverAction::ToggleCenteredLayout => {
                self.execute_command(CommandId::CENTERED_LAYOUT);
            }
            LayoutPopoverAction::ResetViewLocations => {
                self.execute_command(CommandId::RESET_VIEW_LOCATIONS);
            }
        }
    }

    fn set_side_bar_location(&mut self, loc: SideBarLocation) {
        self.side_bar_location = loc;
        self.enqueue_setting_mutation(
            SettingsScopeTab::User,
            None,
            "workbench.sideBar.location".to_owned(),
            Some(Value::String(loc.as_str().to_owned())),
        );
    }

    fn set_panel_alignment(&mut self, align: PanelAlignment) {
        self.panel_alignment = align;
        self.enqueue_setting_mutation(
            SettingsScopeTab::User,
            None,
            "workbench.panel.alignment".to_owned(),
            Some(Value::String(align.as_str().to_owned())),
        );
    }

    fn set_window_density(&mut self, density: &'static str) {
        if self.shell_metrics.is_modern() {
            self.shell_metrics = if density == "compact" {
                ShellMetrics::modern_compact()
            } else {
                ShellMetrics::modern_default()
            };
        }
        self.enqueue_setting_mutation(
            SettingsScopeTab::User,
            None,
            "window.density.layout".to_owned(),
            Some(Value::String(density.to_owned())),
        );
    }

    /// Renders the floating `Customize Layout` popover anchored dynamically to the Title Bar button.
    pub(crate) fn render_layout_popover(&mut self, ui: &mut Ui<'_>) {
        if !self.layout_popover.open {
            return;
        }
        if ui.take_key(Key::Escape) {
            self.layout_popover.close();
            return;
        }

        let viewport = self.last_layout.overlay_bounds();
        let pop_w = 276.0_f32.min(viewport.w.max(200.0));
        let pop_h = 376.0_f32.min(viewport.h.max(200.0));
        let (x, y) = if let Some(anchor) = self.layout_popover.anchor_rect {
            let ax = (anchor.x + anchor.w - pop_w)
                .clamp(viewport.x, (viewport.x + viewport.w - pop_w).max(viewport.x));
            let ay = (anchor.y + anchor.h + 4.0)
                .clamp(viewport.y, (viewport.y + viewport.h - pop_h).max(viewport.y));
            (ax, ay)
        } else {
            let cx = viewport.x + (viewport.w - pop_w) * 0.5;
            (cx.max(viewport.x), viewport.y + 8.0)
        };
        let pop_rect = Rect::new(x, y, pop_w, pop_h);
        self.layout_popover.last_rect = Some(pop_rect);
        self.layout_popover.clear_hits();

        let bg = to_cpui_color(self.colors.quick_input_bg);
        let fg = to_cpui_color(self.colors.quick_input_fg);
        let muted = to_cpui_color(self.colors.tab_inactive_fg);
        let border = to_cpui_color(self.colors.card_border);
        let hover_bg = to_cpui_color(self.colors.list_hover_bg);
        let active_bg = to_cpui_color(self.colors.list_active_selection_bg);
        let accent = to_cpui_color(self.colors.activity_bar_active_border);
        let icons = if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        };
        let font_kinds = self.font_kinds;

        let sb_vis = self.side_bar_visible;
        let aux_vis = self.auxiliary_bar_visible;
        let panel_vis = self.panel_visible;
        let status_vis = self.status_bar_visible;
        let ab_vis = !matches!(self.activity_bar_location, ActivityBarLocation::Hidden);
        let sb_loc = self.side_bar_location;
        let panel_align = self.panel_alignment;
        let is_compact = matches!(self.shell_metrics.mode, ShellMode::ModernCompact);
        let zen = self.zen_mode;
        let centered = self.centered_layout;

        let mut pending_action: Option<LayoutPopoverAction> = None;
        let mut close_clicked = false;
        let mut recorded_hits: [Option<(LayoutPopoverAction, Rect)>; MAX_HIT_RECTS] =
            [None; MAX_HIT_RECTS];
        let mut hit_len = 0_usize;
        let mut record = |act: LayoutPopoverAction, rect: Rect| {
            if hit_len < MAX_HIT_RECTS {
                recorded_hits[hit_len] = Some((act, rect));
                hit_len += 1;
            }
        };

        let pal = PillPalette { fg, active_bg, hover_bg, border };
        ui.overlay(Place::At(x, y))
            .shadow(14, 6, Color::hex(0x000000).alpha(0.38))
            .size(pop_w, pop_h)
            .bg(bg)
            .border(1, border)
            .rounded(8)
            .overflow_hidden()
            .children(|ui| {
                ui.container(Style::column().fill().p(10).gap(6)).children(|ui| {
                    // Header
                    ui.container(
                        Style::row()
                            .w_fill()
                            .h(22)
                            .items_center()
                            .justify_between(),
                    )
                    .children(|ui| {
                        ui.text("Customize Layout")
                            .text_size(12)
                            .font_semibold()
                            .text_color(fg);
                        let (_, close_r) = ui
                            .container(Style::row().size(20, 20).rounded(4).center())
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                render_codicon(ui, icons, font_kinds, "close", "×", 13.0, muted);
                            });
                        if close_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if close_r.clicked() {
                            close_clicked = true;
                        }
                    });

                    // Visibility section
                    section_label(ui, "Visibility", muted);
                    for (label, icon, checked, act) in [
                        (
                            "Primary Side Bar",
                            "layout-sidebar-left",
                            sb_vis,
                            LayoutPopoverAction::TogglePrimarySideBar,
                        ),
                        (
                            "Secondary Side Bar",
                            "layout-sidebar-right",
                            aux_vis,
                            LayoutPopoverAction::ToggleSecondarySideBar,
                        ),
                        (
                            "Panel",
                            "layout-panel",
                            panel_vis,
                            LayoutPopoverAction::TogglePanel,
                        ),
                        (
                            "Status Bar",
                            "layout-statusbar",
                            status_vis,
                            LayoutPopoverAction::ToggleStatusBar,
                        ),
                        (
                            "Activity Bar",
                            "layout-activitybar-left",
                            ab_vis,
                            LayoutPopoverAction::ToggleActivityBar,
                        ),
                    ] {
                        let (_, r) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(22)
                                    .px(6)
                                    .rounded(4)
                                    .items_center()
                                    .justify_between(),
                            )
                            .hover(|s| s.bg(hover_bg))
                            .children_with_response(|ui| {
                                ui.row().gap(6).items_center().children(|ui| {
                                    render_codicon(ui, icons, font_kinds, icon, "□", 13.0, fg);
                                    ui.text(label).text_size(12).text_color(fg);
                                });
                                if checked {
                                    render_codicon(ui, icons, font_kinds, "check", "✓", 12.0, accent);
                                }
                            });
                        record(act, r.rect());
                        if r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if r.clicked() {
                            pending_action = Some(act);
                        }
                    }

                    divider(ui, border);
                    let inner_w = (pop_w - 20.0).max(160.0);
                    section_label(ui, "Primary Side Bar Position", muted);
                    ui.row().w_fill().gap(4).children(|ui| {
                        let w2 = ((inner_w - 4.0) * 0.5).floor();
                        for (label, selected, act) in [
                            (
                                "Left",
                                matches!(sb_loc, SideBarLocation::Left),
                                LayoutPopoverAction::SideBarLeft,
                            ),
                            (
                                "Right",
                                matches!(sb_loc, SideBarLocation::Right),
                                LayoutPopoverAction::SideBarRight,
                            ),
                        ] {
                            let r = pill_btn(ui, label, w2, selected, pal);
                            record(act, r.rect());
                            if r.clicked() {
                                pending_action = Some(act);
                            }
                        }
                    });

                    section_label(ui, "Panel Alignment", muted);
                    ui.row().w_fill().gap(4).children(|ui| {
                        let w4 = ((inner_w - 12.0) * 0.25).floor();
                        for (label, selected, act) in [
                            ("Center", matches!(panel_align, PanelAlignment::Center), LayoutPopoverAction::PanelAlignCenter),
                            ("Justify", matches!(panel_align, PanelAlignment::Justify), LayoutPopoverAction::PanelAlignJustify),
                            ("Left", matches!(panel_align, PanelAlignment::Left), LayoutPopoverAction::PanelAlignLeft),
                            ("Right", matches!(panel_align, PanelAlignment::Right), LayoutPopoverAction::PanelAlignRight),
                        ] {
                            let r = pill_btn(ui, label, w4, selected, pal);
                            record(act, r.rect());
                            if r.clicked() {
                                pending_action = Some(act);
                            }
                        }
                    });

                    section_label(ui, "Window Layout Density", muted);
                    ui.row().w_fill().gap(4).children(|ui| {
                        let w2 = ((inner_w - 4.0) * 0.5).floor();
                        for (label, selected, act) in [
                            ("Default", !is_compact, LayoutPopoverAction::DensityDefault),
                            ("Compact", is_compact, LayoutPopoverAction::DensityCompact),
                        ] {
                            let r = pill_btn(ui, label, w2, selected, pal);
                            record(act, r.rect());
                            if r.clicked() {
                                pending_action = Some(act);
                            }
                        }
                    });

                    divider(ui, border);
                    section_label(ui, "Modes", muted);
                    ui.row().w_fill().gap(4).children(|ui| {
                        let w2 = ((inner_w - 4.0) * 0.5).floor();
                        for (label, selected, act) in [
                            ("Zen Mode", zen, LayoutPopoverAction::ToggleZenMode),
                            ("Centered Layout", centered, LayoutPopoverAction::ToggleCenteredLayout),
                        ] {
                            let r = pill_btn(ui, label, w2, selected, pal);
                            record(act, r.rect());
                            if r.clicked() {
                                pending_action = Some(act);
                            }
                        }
                    });

                    let (_, reset_r) = ui
                        .container(
                            Style::row()
                                .w_fill()
                                .h(24)
                                .px(6)
                                .rounded(4)
                                .center()
                                .border(1, border),
                        )
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            ui.text("Reset View Locations")
                                .text_size(11)
                                .text_color(fg);
                        });
                    record(LayoutPopoverAction::ResetViewLocations, reset_r.rect());
                    if reset_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if reset_r.clicked() {
                        pending_action = Some(LayoutPopoverAction::ResetViewLocations);
                    }
                });
            });

        for slot in recorded_hits.into_iter().take(hit_len).flatten() {
            self.layout_popover.push_hit(slot.0, slot.1);
        }
        if close_clicked {
            self.layout_popover.close();
        } else if let Some(act) = pending_action {
            self.apply_layout_popover_action(act);
        }
    }
}

fn section_label(ui: &mut Ui<'_>, text: &'static str, color: Color) {
    ui.text(text).text_size(10).font_semibold().text_color(color);
}

fn divider(ui: &mut Ui<'_>, color: Color) {
    ui.container(Style::row().w_fill().h(1).bg(color))
        .children(|_| {});
}

#[derive(Clone, Copy)]
struct PillPalette {
    fg: Color,
    active_bg: Color,
    hover_bg: Color,
    border: Color,
}

fn pill_btn(
    ui: &mut Ui<'_>,
    label: &'static str,
    width: f32,
    selected: bool,
    pal: PillPalette,
) -> cpui::Response {
    let (_, r) = ui
        .container(
            Style::row()
                .w(width)
                .h(22)
                .px(4)
                .rounded(4)
                .bg(if selected { pal.active_bg } else { transparent() })
                .border(1, pal.border)
                .center(),
        )
        .hover(|s| s.bg(pal.hover_bg))
        .children_with_response(|ui| {
            ui.text(label).text_size(11).text_color(pal.fg);
        });
    if r.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    r
}
