//! Locked VS Code `1.151.1` editor tab and panel composite tab primitives (`ADR-0005` Decision A).

use cpui::{Color, CursorIcon, Response, Style, Ui};

use super::floating_menu::{clear_post_menu_close_hover_pointer, post_menu_close_hover_pointer};
use super::{
    EDITOR_TAB_CLASSIC_HEIGHT, EDITOR_TAB_CONNECTED_HEIGHT, EDITOR_TAB_CONNECTED_RADIUS,
    EDITOR_TAB_PILL_HEIGHT, EDITOR_TAB_PILL_RADIUS, PANEL_TAB_CLASSIC_HEIGHT,
    PANEL_TAB_MODERN_HEIGHT, PANEL_TAB_RADIUS, STROKE_THICKNESS,
};

/// Visual tab style locked to `specs/vscode-1.151.1-live-dom.json`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VscEditorTabStyle {
    /// Modern UI connected tab (`31px`, `4px` radius, `1px` border, zero `2px` top blue bar).
    #[default]
    Connected,
    /// Modern UI pill tab (`31px`, `6px` radius, zero `2px` top blue bar).
    Pill,
    /// Legacy Classic tab (`35px`, `0px` radius, optional `2px` top accent bar).
    Classic,
}

/// Visual color set for [`VscEditorTab`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VscTabColors {
    /// Background when active.
    pub active_bg: Color,
    /// Text color when active.
    pub active_fg: Color,
    /// Background when inactive.
    pub inactive_bg: Color,
    /// Text color when inactive.
    pub inactive_fg: Color,
    /// Hover background for inactive tabs.
    pub hover_bg: Color,
    /// Border stroke color (`1px`).
    pub border: Color,
    /// Top accent bar color (only drawn in `Classic` mode).
    pub accent: Color,
}

/// Locked VS Code editor tab primitive (`Connected`, `Pill`, or `Classic`).
pub struct VscEditorTab;

impl VscEditorTab {
    /// Expected logical height for the given tab style.
    #[must_use]
    pub const fn height(style: VscEditorTabStyle) -> f32 {
        match style {
            VscEditorTabStyle::Connected => EDITOR_TAB_CONNECTED_HEIGHT,
            VscEditorTabStyle::Pill => EDITOR_TAB_PILL_HEIGHT,
            VscEditorTabStyle::Classic => EDITOR_TAB_CLASSIC_HEIGHT,
        }
    }

    /// Expected corner radius for the given tab style.
    #[must_use]
    pub const fn radius(style: VscEditorTabStyle) -> f32 {
        match style {
            VscEditorTabStyle::Connected => EDITOR_TAB_CONNECTED_RADIUS,
            VscEditorTabStyle::Pill => EDITOR_TAB_PILL_RADIUS,
            VscEditorTabStyle::Classic => 0.0,
        }
    }

    /// Renders a single editor tab and returns its interaction [`Response`].
    pub fn show(
        ui: &mut Ui<'_>,
        label: &str,
        style: VscEditorTabStyle,
        active: bool,
        colors: VscTabColors,
    ) -> Response {
        let h = Self::height(style);
        let r = Self::radius(style);
        let bg = if active { colors.active_bg } else { colors.inactive_bg };
        let fg = if active { colors.active_fg } else { colors.inactive_fg };
        let mut s = Style::row()
            .h(h)
            .min_w(if matches!(style, VscEditorTabStyle::Classic) {
                72.0
            } else {
                64.0
            })
            .max_w(240.0)
            .pl(10.0)
            .pr(8.0)
            .gap(8.0)
            .items_center()
            .bg(bg);
        if r > 0.0 {
            if matches!(style, VscEditorTabStyle::Connected) {
                s = s.rounded_t(r);
            } else {
                s = s.rounded(r);
            }
        }
        if active && matches!(style, VscEditorTabStyle::Pill) {
            s = s.border(STROKE_THICKNESS, colors.border);
        }
        let is_connected_active = active && matches!(style, VscEditorTabStyle::Connected);
        let (_, resp) = ui
            .container(s)
            .hover(|st| if active { st } else { st.bg(colors.hover_bg) })
            .children_with_response(|ui| {
                if is_connected_active {
                    // 1px top/left/right outline with 0px bottom border so tab connects seamlessly down.
                    ui.container(
                        Style::row()
                            .absolute()
                            .left(0.0)
                            .right(0.0)
                            .top(0.0)
                            .h(STROKE_THICKNESS)
                            .bg(colors.border),
                    );
                    ui.container(
                        Style::row()
                            .absolute()
                            .left(0.0)
                            .top(0.0)
                            .bottom(0.0)
                            .w(STROKE_THICKNESS)
                            .bg(colors.border),
                    );
                    ui.container(
                        Style::row()
                            .absolute()
                            .right(0.0)
                            .top(0.0)
                            .bottom(0.0)
                            .w(STROKE_THICKNESS)
                            .bg(colors.border),
                    );
                    ui.text(label).text_size(13).truncate().text_color(fg);
                } else if active && matches!(style, VscEditorTabStyle::Classic) {
                    ui.container(Style::column().h_fill().justify_between()).children(|ui| {
                        ui.container(Style::row().w_fill().h(2.0).bg(colors.accent));
                        ui.text(label).text_size(13).truncate().text_color(fg);
                        ui.container(Style::row().w_fill().h(1.0));
                    });
                } else {
                    ui.text(label).text_size(13).truncate().text_color(fg);
                }
            });
        let post_close_hovered = post_menu_close_hover_pointer()
            .is_some_and(|(px, py)| resp.rect().contains(px, py));
        if resp.hovered() || post_close_hovered {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if post_close_hovered {
            clear_post_menu_close_hover_pointer();
            ui.request_repaint();
        }
        resp
    }
}

/// Locked VS Code panel composite tab primitive (Problems / Output / Debug Console / Terminal).
pub struct VscPanelTab;

impl VscPanelTab {
    /// Expected logical height (`32px` modern, `35px` classic).
    #[must_use]
    pub const fn height(is_modern: bool) -> f32 {
        if is_modern {
            PANEL_TAB_MODERN_HEIGHT
        } else {
            PANEL_TAB_CLASSIC_HEIGHT
        }
    }

    /// Renders a panel composite tab with optional diagnostic badge count.
    pub fn show(
        ui: &mut Ui<'_>,
        label: &str,
        is_modern: bool,
        active: bool,
        badge_count: Option<u32>,
        colors: VscTabColors,
    ) -> Response {
        let h = Self::height(is_modern);
        let fg = if active { colors.active_fg } else { colors.inactive_fg };
        let mut s = Style::row().h(h).px(8.0).gap(4.0).items_center();
        if is_modern {
            s = s.rounded(PANEL_TAB_RADIUS);
            if active {
                s = s.bg(colors.active_bg);
            }
        }
        let (_, resp) = ui
            .container(s)
            .hover(|st| if active { st } else { st.bg(colors.hover_bg) })
            .children_with_response(|ui| {
                ui.container(Style::column().h_fill().justify_between()).children(|ui| {
                    ui.container(Style::row().gap(4.0).items_center().h(h - 2.0)).children(|ui| {
                        ui.text(label).text_size(11).text_color(fg);
                        if let Some(count) = badge_count
                            && count > 0
                        {
                            let mut buf = [0u8; 16];
                            let text = format_u32_stack(count, &mut buf);
                            ui.container(
                                Style::row()
                                    .h(16.0)
                                    .min_w(16.0)
                                    .px(4.0)
                                    .rounded(8.0)
                                    .bg(colors.hover_bg)
                                    .center(),
                            )
                            .children(|ui| {
                                ui.text(text).text_size(10).text_color(colors.active_fg);
                            });
                        }
                    });
                    if !is_modern && active {
                        ui.container(Style::row().w_fill().h(STROKE_THICKNESS).bg(colors.accent));
                    }
                });
            });
        let post_close_hovered = post_menu_close_hover_pointer()
            .is_some_and(|(px, py)| resp.rect().contains(px, py));
        if resp.hovered() || post_close_hovered {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if post_close_hovered {
            clear_post_menu_close_hover_pointer();
            ui.request_repaint();
        }
        resp
    }
}

fn format_u32_stack(mut val: u32, buf: &mut [u8; 16]) -> &str {
    if val == 0 {
        return "0";
    }
    let mut i = buf.len();
    while val > 0 {
        i -= 1;
        buf[i] = b'0' + (val % 10) as u8;
        val /= 10;
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("0")
}

// hoverService.ts resolveMouseStyleHoverTarget and hoverWidget.ts computeYCordinate.
// File labels use the managed delay and a compact card without an arrow.
pub(crate) fn resource_hover(
    ui: &mut Ui<'_>,
    anchor: &Response,
    path: impl std::fmt::Display,
    delay: std::time::Duration,
    tab_seam: Option<f32>,
) {
    use std::fmt::Write;
    let now = ui.elapsed();
    let dismissed = anchor.clicked() || ui.input().pressed || ui.input().down
        || ui.input().keys.contains(&cpui::Key::Escape);
    let hovered = anchor.hovered() && !super::is_tooltip_alt_locked();
    let start = ui.local_mut(anchor.id(), || None, |since| {
        if !hovered {
            *since = None;
        } else if dismissed {
            *since = Some(std::time::Duration::MAX);
        } else if since.is_none() {
            *since = Some(now);
        }
        *since
    });
    let Some(start) = start.filter(|&t| t <= now) else { return };
    if now - start < delay {
        ui.request_repaint_after(delay - (now - start));
        return;
    }
    let mut text = super::kbd::StackBuf::<1024>::new();
    let (w, h) = ui.window_size();
    let r = anchor.rect();
    // iconLabel.ts:268 and multiEditorTabsControl.ts:1049 override the resource target for tabs.
    let (x, below, max_width) = if let Some(seam) = tab_seam {
        let Some((x, _)) = ui.pointer() else { return };
        (x, r.bottom() - seam, (w - 18.0).clamp(1.0, 500.0))
    } else {
        // shortcut: use the breadcrumb item center and a 500px padding box until
        // cpui can measure the wrapped label with the native hover font.
        (r.x + r.w / 2.0, r.bottom(), ((w - 2.0).min(500.0) - 16.0).max(1.0))
    };
    let measured = if write!(text, "{path}").is_ok() {
        ui.font_system().measure(cpui::Font::ui(12.0), text.as_str())
    } else {
        max_width
    };
    let width = measured.min(max_width) + 18.0;
    let height = 6.0 + 19.0 * (measured / max_width).ceil().max(1.0);
    let left = (x.round() + 10.0).min((w - width - 2.0).max(0.0));
    let top = if below + height > h { (r.y - height).max(0.0) } else { below };

    // roundedCorners.css:200 overrides hover.css's 5px radius in Modern UI.
    let pal = super::VscPalette::current();
    let radius = if pal.modern_ui { super::CORNER_RADIUS_LARGE } else { 5.0 };
    let bg = pal.hover_widget_bg;
    let edge = pal.hover_widget_border;
    // hover.css paints the border over the widget background.
    let border = bg.mix(edge.alpha(1.0), edge.a);
    let card = Style::column().max_w(max_width + 18.0).px(9).py(3).rounded(radius).border(1, border);
    let shadow = pal.widget_shadow.alpha(0.14); // style.css --vscode-shadow-lg
    let card = if pal.modern_ui {
        card.bg(hover_glass(bg, border, shadow, height, None))
    } else {
        card.bg(bg)
    };
    ui.overlay(cpui::Place::Edge(cpui::Side::Left))
        .offset(left, top)
        .rounded(radius)
        .shadow(12, 0, shadow)
        .children(|ui| {
            ui.container(card).children(|ui| {
                ui.text(path).text_size(12).line_height(19).text_color(pal.hover_widget_fg);
            });
        });
}

// frostedGlass.css: blur(12px) behind the padding box, then the glass surface.
// shortcut: average the vertical blur over the padding box until cpui exposes backdrop pixels.
pub(super) fn hover_glass(bg: Color, border: Color, shadow: Color, height: f32, under: Option<Color>) -> Color {
    const SIGMA: i32 = 12;
    let mut total = 0.0;
    let mut edge = 0.0;
    let mut shade = 0.0;
    // Compact single-line hovers use the center sample. Resource paths can wrap.
    let inset = if under.is_some() { (height * 0.5).floor() } else { STROKE_THICKNESS };
    for row in inset as i32..(height - inset) as i32 {
        for dy in -3 * SIGMA..=3 * SIGMA {
            let weight = (-0.5 * (dy as f32 / SIGMA as f32).powi(2)).exp();
            total += weight;
            let y = row as f32 + 0.5 + dy as f32;
            let distance = (-y).max(y - height);
            if (-STROKE_THICKNESS..0.0).contains(&distance) {
                edge += weight * border.a;
            } else if under.is_some() || distance >= 0.0 {
                // cpui-render canvas::Falloff spans both sides of the rounded contour.
                let u = (0.5 - distance / (2.0 * 12.0)).clamp(0.0, 1.0);
                // Use cpui-render Color::argb alpha and cpui-render Falloff::at integer coverage.
                let strength = (shadow.a * 255.0).round();
                shade += weight * (strength * u * u * (3.0 - 2.0 * u)).floor() / 255.0;
            }
        }
    }
    // Isolated chrome has a solid backing. The editor path below retains its live content.
    if let Some(base) = under {
        let channel = |g: f32, e: f32, s: f32, tint: f32| {
            let blurred = g + ((e - g) * edge + (s - g) * shade) / total;
            blurred + (tint - blurred) * (bg.a * 0.80)
        };
        return Color {
            r: channel(base.r, border.r, shadow.r, bg.r),
            g: channel(base.g, border.g, shadow.g, bg.g),
            b: channel(base.b, border.b, shadow.b, bg.b),
            a: 1.0,
        };
    }
    // Flatten the filtered layers to one source-over fill, retaining the scene underneath.
    let glass = bg.a * 0.80; // layoutService.ts ModernUIFrostedGlassOpacity.Default
    let edge = edge / total * (1.0 - glass);
    let shade = shade / total * (1.0 - glass);
    // Premultiplied RGBA8 filter output to cpui's straight-alpha format.
    let alpha = ((glass + edge + shade) * 255.0) as u8;
    if alpha == 0 {
        return bg.alpha(0.0);
    }
    let channel = |g: f32, e: f32, s: f32| {
        let premul = ((glass * g + edge * e + shade * s) * 255.0) as u8;
        f32::from(premul) / f32::from(alpha)
    };
    Color {
        r: channel(bg.r, border.r, shadow.r),
        g: channel(bg.g, border.g, shadow.g),
        b: channel(bg.b, border.b, shadow.b),
        a: f32::from(alpha) / 255.0,
    }
}

#[test]
fn hover_glass_preserves_uniform_tint_and_blurs_nearby_edges() {
    let tint = Color { r: 0.2, g: 0.4, b: 0.6, a: 1.0 };
    let compact = hover_glass(tint, tint, tint, 25.0, None);
    assert!((compact.r - tint.r).abs() <= 1.0 / 255.0);
    assert!(compact.a > 0.80);
    let clear = tint.alpha(0.0);
    assert_eq!(hover_glass(clear, clear, clear, 25.0, None).a, 0.0);
}
