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

use cpui::{Rect, Side, Style, Ui};
use rscode_workspace::CommandId;

use crate::view_containers::ViewContainerId;
use crate::vsc_ui::{PANEL_HEADER_CLASSIC_HEIGHT, PANEL_HEADER_MODERN_HEIGHT, VscIconButton};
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

// style.css:12,59,200-215 and workbench.contribution.ts:764-774. At macOS 1x,
// cpui grayscale Medium for light ink and Regular for dark ink minimize squared
// coverage error against smoothed CoreText SF 13 Regular over pixel-aligned ASCII.
pub(crate) fn sidebar_font(ui: &Ui<'_>, ink: cpui::Color) -> cpui::Font {
    let font = crate::vsc_ui::system_font::system_font();
    if cfg!(target_os = "macos")
        && ui.scale_factor() == 1.0
        && font.kind != cpui::FontKind::Ui
        && 0.2126 * ink.r + 0.7152 * ink.g + 0.0722 * ink.b >= 0.5
    {
        font.weight(cpui::FontWeight::MEDIUM)
    } else {
        font
    }
}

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
            panel_height: if self.terminal_panel_maximized {
                f32::INFINITY
            } else {
                self.panel_height
            },
            panel_width: self.panel_width,
        }
    }

    /// Computes exact non-overlapping zone rectangles for `bounds`.
    #[must_use]
    pub fn compute_layout_rects(&self, bounds: Rect) -> WorkbenchRects {
        compute_workbench_rects(bounds, self.layout_config(), self.shell_metrics)
    }

    // layout.ts:4176 caches a hidden panel's grid size before the window is resized.
    // WorkbenchRects::default() is synthetic, so measure the first real viewport here.
    fn measure_initial_panel(&mut self, height: f32) {
        let Some(initial) = self.initial_panel_viewport else { return };
        if self.panel_height != sash::DEFAULT_PANEL_HEIGHT || self.panel_location != PanelLocation::Bottom {
            self.initial_panel_viewport = None;
        } else if initial > 0. && height != initial {
            // paneCompositePart.ts:684, layoutService.ts:349. Borders are inside the card.
            let margins = self.shell_metrics.spacing + slicing::outer_gutter(self.shell_metrics);
            self.panel_height = (initial / 3. - margins).clamp(MIN_PANEL_HEIGHT, MAX_PANEL_HEIGHT);
            self.initial_panel_viewport = None;
        } else if self.panel_visible {
            self.initial_panel_viewport = None;
        } else if initial == 0. {
            self.initial_panel_viewport = Some(height);
        }
    }

    /// Renders all six workbench zones (plus optional Secondary/Auxiliary Side Bar & Centered gutters).
    pub(crate) fn render_six_zones(&mut self, ui: &mut Ui<'_>, win_w: f32, win_h: f32) {
        if win_w >= 100. && win_h >= 100. {
            self.measure_initial_panel(win_h);
        }
        self.view_containers
            .sync_from_legacy_fields(self.activity_view, self.panel_tab);
        let config = self.layout_config();
        let metrics = self.shell_metrics;
        let bounds = Rect::new(0.0, 0.0, win_w, win_h);
        let empty_aux = config.auxiliary_bar_visible && !self.secondary_has_view();
        let mut maximized = empty_aux && ui.local("empty-aux-maximized", || false);
        let layout = if maximized && !config.zen_mode {
            maximized_secondary(bounds, config, metrics)
        } else {
            compute_workbench_rects(bounds, config, metrics)
        };
        self.last_layout = layout;
        // gridview.ts:935 skips unchanged leaves. paneCompositePart.ts:686
        // recomputes floating insets only when its grid slot is laid out.
        // A horizontal maximize does not resize a full-height sidebar. Changes to
        // the column order, however, can transfer its outer gutter at equal width.
        let key = (
            layout.primary_outer_rect,
            layout.gap,
            config.side_bar_location,
            config.activity_bar_location,
            config.panel_location,
            config.panel_alignment,
            layout.secondary_side_bar_rect.is_some(),
            layout.panel_rect.is_some(),
        );
        let primary_card = ui.local_mut("primary-card-layout", || None, |cache| {
            if let Some((last, card)) = *cache && last == key {
                return card;
            }
            let card = layout.primary_card_rect();
            *cache = Some((key, card));
            card
        });

        let root_bg = if metrics.is_floating_cards() {
            to_cpui_color(self.colors.shell_bg)
        } else {
            to_cpui_color(self.colors.editor_bg)
        };

        let side_bar_bg = to_cpui_color(self.colors.side_bar_bg);
        let editor_bg = to_cpui_color(self.colors.editor_bg);
        let panel_bg = to_cpui_color(self.colors.panel_bg);
        let card_border = to_cpui_color(self.colors.card_border);
        let sash_style = SashStyle {
            spacing: layout.gap,
            grip_color: to_cpui_color(self.colors.sash_grip_fg),
            accent_color: to_cpui_color(self.colors.widget_surface.sash_hover_border),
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
                        .children(|ui| {
                            crate::vsc_ui::tooltip::with_hover_group(
                                crate::vsc_ui::HoverGroup::TitleBar,
                                || self.render_title_bar(ui),
                            );
                        });
                }

                let compound_ab_sb = metrics.is_floating_cards()
                    && matches!(config.activity_bar_location, ActivityBarLocation::Default)
                    && config.side_bar_visible
                    && !config.zen_mode
                    && layout.activity_bar_rect.is_some()
                    && primary_card.is_some();

                if compound_ab_sb
                    && let (Some(ab), Some(pr)) = (layout.activity_bar_rect, primary_card)
                {
                    let cx = ab.x.min(pr.x);
                    let cw = (ab.x + ab.w).max(pr.x + pr.w) - cx;
                    let cy = ab.y;
                    let ch = ab.h;
                    let outer_style = metrics.apply_card_style(
                        Style::row().absolute().left(cx).top(cy).w(cw).h(ch),
                        side_bar_bg,
                        card_border,
                    );
                    let surface_bg = to_cpui_color(self.colors.widget_surface.surface_background);
                    // paneCompositePart.ts getFloatingInset reserves the bottom card stroke.
                    let sidebar_body = Style::column().fill().overflow_hidden().pb(crate::vsc_ui::STROKE_THICKNESS);
                    let ab_on_left = ab.x <= pr.x;
                    ui.container(outer_style).children(|ui| {
                        if ab_on_left {
                            ui.container(Style::row().w(ab.w - 1.0).h_fill().bg(to_cpui_color(self.colors.activity_bar_bg)))
                                .children(|ui| {
                                    crate::vsc_ui::tooltip::with_hover_group(
                                        crate::vsc_ui::HoverGroup::ActivityBar,
                                        || self.render_activity_bar(ui),
                                    );
                                });
                            ui.container(Style::row().w(1.0).h_fill().bg(card_border))
                                .children(|_| {});
                            ui.container(Style::stack().w(pr.w - 1.0).h_fill().overflow_hidden())
                                .children(|ui| {
                                    ui.container(sidebar_body)
                                        .children(|ui| {
                                            crate::vsc_ui::tooltip::with_hover_group(
                                                crate::vsc_ui::HoverGroup::SidebarHeader,
                                                || self.render_side_bar(ui),
                                            );
                                        });
                                    ui.container(Style::row().absolute().left(0.0).top(0.0).w(1.0).h_fill().bg(surface_bg))
                                        .children(|_| {});
                                    ui.container(Style::row().absolute().right(0.0).top(0.0).w(1.0).h_fill().bg(surface_bg))
                                        .children(|_| {});
                                });
                        } else {
                            ui.container(Style::stack().w(pr.w - 1.0).h_fill().overflow_hidden())
                                .children(|ui| {
                                    ui.container(sidebar_body)
                                        .children(|ui| {
                                            crate::vsc_ui::tooltip::with_hover_group(
                                                crate::vsc_ui::HoverGroup::SidebarHeader,
                                                || self.render_side_bar(ui),
                                            );
                                        });
                                    ui.container(Style::row().absolute().left(0.0).top(0.0).w(1.0).h_fill().bg(surface_bg))
                                        .children(|_| {});
                                    ui.container(Style::row().absolute().right(0.0).top(0.0).w(1.0).h_fill().bg(surface_bg))
                                        .children(|_| {});
                                });
                            ui.container(Style::row().w(1.0).h_fill().bg(card_border))
                                .children(|_| {});
                            ui.container(Style::row().w(ab.w - 1.0).h_fill().bg(to_cpui_color(self.colors.activity_bar_bg)))
                                .children(|ui| {
                                    crate::vsc_ui::tooltip::with_hover_group(
                                        crate::vsc_ui::HoverGroup::ActivityBar,
                                        || self.render_activity_bar(ui),
                                    );
                                });
                        }
                    });
                } else {
                    if matches!(config.activity_bar_location, ActivityBarLocation::Default)
                        && let Some(r) = layout.activity_bar_rect
                    {
                        let ab_style = metrics.apply_card_style(
                            Style::row().absolute().left(r.x).top(r.y).w(r.w).h(r.h),
                            to_cpui_color(self.colors.activity_bar_bg),
                            card_border,
                        );
                        ui.container(ab_style)
                            .children(|ui| {
                                crate::vsc_ui::tooltip::with_hover_group(
                                    crate::vsc_ui::HoverGroup::ActivityBar,
                                    || self.render_activity_bar(ui),
                                );
                            });
                    }

                    if let Some(pr) = primary_card {
                        let style = metrics.apply_card_style(
                            Style::column().absolute().left(pr.x).top(pr.y).w(pr.w).h(pr.h),
                            side_bar_bg,
                            card_border,
                        );
                        ui.container(style).children(|ui| match config.activity_bar_location {
                            ActivityBarLocation::Top if !config.zen_mode => {
                                crate::vsc_ui::tooltip::with_hover_group(
                                    crate::vsc_ui::HoverGroup::ActivityBar,
                                    || self.render_activity_bar_horizontal(ui, false),
                                );
                                ui.container(Style::column().fill().overflow_hidden())
                                    .children(|ui| {
                                        crate::vsc_ui::tooltip::with_hover_group(
                                            crate::vsc_ui::HoverGroup::SidebarHeader,
                                            || self.render_side_bar(ui),
                                        );
                                    });
                            }
                            ActivityBarLocation::Bottom if !config.zen_mode => {
                                ui.container(Style::column().fill().overflow_hidden())
                                    .children(|ui| {
                                        crate::vsc_ui::tooltip::with_hover_group(
                                            crate::vsc_ui::HoverGroup::SidebarHeader,
                                            || self.render_side_bar(ui),
                                        );
                                    });
                                crate::vsc_ui::tooltip::with_hover_group(
                                    crate::vsc_ui::HoverGroup::ActivityBar,
                                    || self.render_activity_bar_horizontal(ui, true),
                                );
                            }
                            _ => crate::vsc_ui::tooltip::with_hover_group(
                                crate::vsc_ui::HoverGroup::SidebarHeader,
                                || self.render_side_bar(ui),
                            ),
                        });
                    }
                }

                if let Some(sr) = layout.secondary_side_bar_rect {
                    let style = metrics.apply_card_style(
                        Style::column().absolute().left(sr.x).top(sr.y).w(sr.w).h(sr.h),
                        side_bar_bg,
                        card_border,
                    );
                    ui.container(style)
                        .children(|ui| {
                            crate::vsc_ui::tooltip::with_hover_group(
                                crate::vsc_ui::HoverGroup::SidebarHeader,
                                || {
                                    if empty_aux {
                                        self.render_empty_secondary(ui, &mut maximized);
                                    } else {
                                        self.render_auxiliary_bar(ui);
                                    }
                                },
                            );
                        });
                }

                let er = layout.editor_rect;
                let ec = layout.editor_content_rect;
                if er.w > 1.0 && er.h > 1.0 {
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
                        crate::vsc_ui::tooltip::with_hover_group(
                            crate::vsc_ui::HoverGroup::EditorTabs,
                            || {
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
                            },
                        );
                    });
                }

                if let Some(pr) = layout.panel_rect {
                    let style = metrics.apply_card_style(
                        Style::column().absolute().left(pr.x).top(pr.y).w(pr.w).h(pr.h),
                        panel_bg,
                        card_border,
                    );
                    ui.container(style).children(|ui| {
                        crate::vsc_ui::tooltip::with_hover_group(
                            crate::vsc_ui::HoverGroup::PanelTabs,
                            || self.render_panel(ui),
                        );
                    });
                }

                if let Some(slot) = layout.primary_sash {
                    // sidebarPart.ts:177-182 already paints the Classic edge inside the sidebar.
                    let mut primary = sash_style;
                    if !metrics.is_modern() {
                        primary.border_color = crate::transparent();
                    }
                    sash::render_sash_slot(
                        ui,
                        slot,
                        &mut self.side_bar_width,
                        &mut self.sash_drag,
                        primary,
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
                if let (Some(mut slot), Some(panel)) = (layout.panel_sash, layout.panel_rect) {
                    // splitview.ts:onSashStart snapshots the displayed size. A short window
                    // may have clamped it below the user's preference without changing it.
                    let (target, mut visible) = if config.panel_location.is_horizontal() {
                        let available = panel.h + layout.editor_rect.h - MIN_EDITOR_HEIGHT;
                        slot.max = slot.max.min(available.max(slot.min));
                        (&mut self.panel_height, panel.h)
                    } else {
                        (&mut self.panel_width, config.panel_width)
                    };
                    match sash::render_sash_slot(ui, slot, &mut visible, &mut self.sash_drag, panel_sash_style) {
                        sash::SashOutcome::Dragged => *target = visible,
                        sash::SashOutcome::Reset => *target = slot.default_size,
                        sash::SashOutcome::None => {}
                    }
                }

                if let Some(r) = layout.status_bar_rect {
                    ui.container(Style::column().absolute().left(r.x).top(r.y).w(r.w).h(r.h))
                        .children(|ui| {
                            crate::vsc_ui::tooltip::with_hover_group(
                                crate::vsc_ui::HoverGroup::StatusBar,
                                || self.render_status_bar(ui),
                            );
                        });
                }

                if self.view_drag.active {
                    crate::view_host::render_view_drag_drop_overlay(
                        ui,
                        &self.view_drag,
                        &layout,
                        self.is_dark_theme,
                        to_cpui_color(self.colors.focus_border),
                    );
                }
            });
        ui.local_mut("empty-aux-maximized", || false, |state| {
            *state = maximized && self.auxiliary_bar_visible;
        });
    }

    fn secondary_has_view(&self) -> bool {
        // paneCompositePart.ts:280. The built-in preview contributes content only for Markdown.
        match self.view_containers.secondary.as_slice() {
            [] => false,
            [ViewContainerId::Preview] => self
                .editor_groups
                .active_group()
                .and_then(|g| g.active_tab_ref())
                .and_then(|tab| self.preview.markdown_doc(&tab.rel_path))
                .is_some(),
            _ => true,
        }
    }

    fn render_empty_secondary(&mut self, ui: &mut Ui<'_>, maximized: &mut bool) {
        let modern = self.shell_metrics.is_modern();
        let icons = if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        };
        let mut hide = false;
        let rail = if modern {
            self.colors.connected_tabs_bg
        } else {
            self.colors.side_bar_bg
        };
        let height = if modern {
            PANEL_HEADER_MODERN_HEIGHT + 1.0
        } else {
            PANEL_HEADER_CLASSIC_HEIGHT
        };
        let (_, header) = ui.container(
            Style::row()
                .w_fill()
                .h(height)
                .pr(if modern { 5 } else { 12 })
                .gap(4)
                .bg(to_cpui_color(rail))
                .items_center(),
        )
        .children_with_response(|ui| {
            ui.container(Style::row().w_fill());
            // auxiliaryBarActions.ts:270-294 orders maximize before close.
            let tip = if *maximized {
                "Restore Secondary Side Bar"
            } else {
                "Maximize Secondary Side Bar"
            };
            for (icon, label, command) in [
                ("screen-full", tip, None),
                ("close", "Hide Secondary Side Bar", Some(CommandId::TOGGLE_AUXILIARY_BAR)),
            ] {
                let button = VscIconButton::show(ui, to_cpui_color(self.colors.list_hover_bg), |ui, _| {
                    let fg = to_cpui_color(self.colors.icon_fg);
                    crate::render_codicon(ui, icons, self.font_kinds, icon, "", 16.0, fg);
                });
                crate::tooltip::workbench_tooltip(
                    ui, &button, label, command, Side::Bottom, &self.keymap, self.when_context(),
                );
                let cmd = command.map_or("workbench.action.toggleMaximizedAuxiliaryBar", |c| c.0);
                crate::vsc_ui::action::context(ui, &button, cmd);
                if crate::vsc_ui::action::button(ui, &button, "auxiliary.title", true) {
                    if command.is_some() {
                        hide = true;
                    } else {
                        *maximized = !*maximized;
                    }
                    ui.request_repaint();
                }
            }
        });
        self.sidebar_context(ui, &header, None);
        if hide {
            self.auxiliary_bar_visible = false;
        }
        // paneCompositePart.css:402-412 centers wrapped lines inside a 12px margin.
        ui.container(Style::column().fill().p(12).center()).children(|ui| {
            let font = crate::vsc_ui::system_font::system_font();
            ui.text("Drag a view here to display.")
                .font(font.kind)
                .letter_spacing(font.letter_spacing)
                .text_size(font.size)
                .text_align(cpui::Align::Center)
                .text_color(to_cpui_color(self.colors.side_bar_fg));
        });
    }
}

// layout.ts setAuxiliaryBarMaximized hides sibling grid leaves without losing their sizes.
fn maximized_secondary(
    bounds: Rect,
    mut config: LayoutConfig,
    metrics: crate::ShellMetrics,
) -> WorkbenchRects {
    config.panel_visible = false;
    config.side_bar_visible = false;
    config.auxiliary_bar_visible = false;
    config.centered_layout = false;
    let mut layout = compute_workbench_rects(bounds, config, metrics);
    layout.secondary_side_bar_rect = Some(layout.editor_rect);
    layout.editor_rect = Rect::default();
    layout.editor_content_rect = Rect::default();
    layout
}

#[test]
fn empty_secondary_maximizes_and_restores_from_its_title_bar() {
    use cpui_test::{Harness, Role, Setup};

    let mut app = WorkbenchApp::new(Vec::new());
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    app.execute_command(CommandId::TOGGLE_AUXILIARY_BAR);
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    let center = |h: &Harness<WorkbenchApp>| {
        h.all(Role::Label).iter().find(|e| e.name() == Some("Drag a view here to display."))
            .expect("empty secondary sidebar").center().0
    };
    let normal = center(&h);
    assert!(normal > 980.0);
    h.click_at((1234.0, 52.0));
    h.settle();
    assert!(center(&h) < 700.0);
    h.click_at((1234.0, 52.0));
    h.settle();
    assert_eq!(center(&h), normal);
}
