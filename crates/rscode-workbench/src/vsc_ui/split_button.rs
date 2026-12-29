//! Skinless VS Code `1.151.1` split action button (`26px` height, `1px` separator,
//! `22px` `codicon-chevron-down` trigger) (`ADR-0012`).
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `src/vs/base/browser/ui/button/button.css` (`.monaco-button-dropdown`)
//! - `src/vs/platform/theme/common/colors/inputColors.ts` (`button.separator`)

use cpui::{CursorIcon, FontKind, Rect, Response, Style, Ui};

use super::button::VscButton;
use super::{CORNER_RADIUS_SMALL, STROKE_THICKNESS, VscPalette, active_codicon_font, codicon_glyph};

/// Output returned by [`VscSplitButton::show`].
#[derive(Clone, Debug)]
pub struct VscSplitButtonOutput {
    /// Interaction response of the primary left action button.
    pub primary_resp: Response,
    /// Interaction response of the right `22px` chevron dropdown button.
    pub chevron_resp: Response,
    /// Outer composite button bounding rect (`26.0px` height).
    pub outer_rect: Rect,
    /// `true` when the primary action was clicked inside bounds without drag-out cancel.
    pub primary_clicked: bool,
    /// `true` when the chevron dropdown trigger was clicked inside bounds without drag-out cancel.
    pub chevron_clicked: bool,
}

/// Locked VS Code `1.151.1` split button (e.g. Source Control `[✓ Commit | ▾]`).
pub struct VscSplitButton;

impl VscSplitButton {
    /// Exact outer height (`26.0px`, matching `.monaco-text-button` in `button.css:6-19`
    /// and live Electron `1.151.1` `08_02_scm_commit_autogrow_and_split_button`).
    pub const HEIGHT: f32 = 26.0;
    /// Exact width of the right dropdown chevron trigger (`22.0px`).
    pub const CHEVRON_WIDTH: f32 = 22.0;
    /// Exact width of the inner vertical separator (`1.0px`).
    pub const SEPARATOR_WIDTH: f32 = 1.0;

    /// Renders a full-width primary split button with independent hover states on the
    /// primary label button and the `22px` dropdown chevron trigger.
    pub fn show(
        ui: &mut Ui<'_>,
        label: &str,
        codicon_name: Option<&str>,
        enabled: bool,
    ) -> VscSplitButtonOutput {
        Self::show_with_dropdown(ui, label, codicon_name, enabled, Self::CHEVRON_WIDTH)
    }

    pub(crate) fn show_with_dropdown(
        ui: &mut Ui<'_>,
        label: &str,
        codicon_name: Option<&str>,
        enabled: bool,
        dropdown_width: f32,
    ) -> VscSplitButtonOutput {
        let pal = VscPalette::current();
        let codicon_font = active_codicon_font();
        let icon_ch = codicon_name.and_then(codicon_glyph);
        let icon_fg = super::diagonal_ink(pal.btn_fg);
        let chevron_ch = codicon_glyph("chevron-down");

        // button.css paints the translucent stroke over the button fill.
        let stroke = pal.btn_border;
        let border = pal.btn_bg.mix(stroke.alpha(1.0), stroke.a);
        let hover_border = pal.btn_hover_bg.mix(stroke.alpha(1.0), stroke.a);
        let mut outer_style = Style::row()
            .w_fill()
            .h(Self::HEIGHT)
            .rounded(CORNER_RADIUS_SMALL)
            .overflow_hidden()
            .items_center();
        if !enabled {
            outer_style = outer_style.opacity(0.45);
        }

        let mut primary_resp = None;
        let mut chevron_resp = None;

        let (_, outer_resp) = ui.container(outer_style).children_with_response(|ui| {
            // Left primary action segment (`rounded_l` 4px, 0px right edge).
            let primary_style = Style::row()
                .w_fill()
                .h(Self::HEIGHT)
                .px(8.0)
                .overflow_hidden()
                .rounded_l(CORNER_RADIUS_SMALL)
                .bg(pal.btn_bg)
                .border(STROKE_THICKNESS, border)
                .center();
            let (_, p_resp) = ui
                .container(primary_style)
                .disabled(!enabled)
                .hover(|s| if enabled { s.bg(pal.btn_hover_bg).border(STROKE_THICKNESS, hover_border) } else { s })
                .active(|s| if enabled { s.bg(pal.btn_hover_bg).border(STROKE_THICKNESS, hover_border) } else { s })
                .children_with_response(|ui| {
                    if let Some(ch) = icon_ch
                        && codicon_font != FontKind::Ui
                    {
                        // button.css: .monaco-text-button .codicon has 0.2em inline margins.
                        ui.row().px(16.0 * 0.2).children(|ui| {
                            ui.text(ch).font(codicon_font).text_size(16.0).text_color(icon_fg);
                        });
                    }
                    ui.text(label).text_size(12.0).font_medium().truncate().text_color(pal.btn_fg);
                });
            if enabled && p_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            primary_resp = Some(p_resp);

            // Middle 1px separator padded 4px vertically (`button.css:101-110`).
            ui.container(
                Style::row()
                    .w(Self::SEPARATOR_WIDTH)
                    .h(Self::HEIGHT)
                    .py(4.0)
                    .bg(pal.btn_bg),
            )
            .children(|ui| {
                ui.container(
                    Style::row()
                        .w(Self::SEPARATOR_WIDTH)
                        .h_fill()
                        .bg(pal.btn_separator),
                );
            });

            // Right 22px chevron dropdown trigger (`rounded_r` 4px, 0px left edge).
            let chevron_style = Style::row()
                .w(dropdown_width)
                .h(Self::HEIGHT)
                .rounded_r(CORNER_RADIUS_SMALL)
                .bg(pal.btn_bg)
                .border(STROKE_THICKNESS, border)
                .center();
            let (_, c_resp) = ui
                .container(chevron_style)
                .disabled(!enabled)
                .hover(|s| if enabled { s.bg(pal.btn_hover_bg).border(STROKE_THICKNESS, hover_border) } else { s })
                .active(|s| if enabled { s.bg(pal.btn_hover_bg).border(STROKE_THICKNESS, hover_border) } else { s })
                .children_with_response(|ui| {
                    if let Some(ch) = chevron_ch
                        && codicon_font != FontKind::Ui
                    {
                        ui.text(ch)
                            .font(codicon_font)
                            .text_size(16.0)
                            .text_color(icon_fg);
                    } else {
                        ui.text("▾").text_size(11.0).text_color(pal.btn_fg);
                    }
                });
            if enabled && c_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            chevron_resp = Some(c_resp);
        });

        let primary_resp = primary_resp.expect("VscSplitButton primary response");
        let chevron_resp = chevron_resp.expect("VscSplitButton chevron response");
        let primary_clicked = VscButton::clicked_inside(ui, &primary_resp, enabled);
        let chevron_clicked = VscButton::clicked_inside(ui, &chevron_resp, enabled);

        VscSplitButtonOutput {
            primary_resp,
            chevron_resp,
            outer_rect: outer_resp.rect(),
            primary_clicked,
            chevron_clicked,
        }
    }
}

#[test]
fn commit_separator_and_cross_segment_release_dispatch_neither_action() {
    #[derive(Default)]
    struct Commit {
        clicks: [usize; 2],
        chevron: Rect,
        enabled: bool,
    }
    impl cpui::App for Commit {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.container(Style::row().w(273)).children(|ui| {
                let out = VscSplitButton::show_with_dropdown(ui, "Commit", Some("check"), self.enabled, 25.);
                self.chevron = out.chevron_resp.rect();
                self.clicks[0] += usize::from(out.primary_clicked);
                self.clicks[1] += usize::from(out.chevron_clicked);
            });
        }
    }

    let mut h = cpui_test::Harness::new(Commit { enabled: true, ..Default::default() });
    h.settle();
    let r = h.app.chevron;
    assert_eq!(r.w, 25.);
    let point = |dx| (r.x + dx, r.y + r.h / 2.);
    h.click_at(point(-1.));
    h.press_at(point(-2.));
    h.release_at(point(0.));
    assert_eq!(h.app.clicks, [0, 0]);
    h.click_at(point(-2.));
    h.click_at(point(0.));
    assert_eq!(h.app.clicks, [1, 1]);
    h.app.enabled = false;
    h.settle();
    h.click_at(point(-2.));
    h.click_at(point(0.));
    assert_eq!(h.app.clicks, [1, 1]);
}
