//! Pure-CPU SVG dimensions parser, zoom state, and preview renderer (`M8-AC1`).
//!
//! Rasterization runs off-thread via `rscode_theme::SvgIconCache` (`zeno` backend);
//! this module only draws pre-rasterized `cpui::Bitmap` snapshots and pre-formatted metadata.

use std::path::Path;

use cpui::{Bitmap, Color, CursorIcon, Style, Ui};
use rscode_theme::{Rgba8, ThemePackage};

use crate::to_cpui_color;

/// Available discrete zoom percentages for SVG previews.
pub const SVG_ZOOM_STEPS: &[u16] = &[25, 50, 75, 100, 150, 200, 300, 400];

/// Intrinsic SVG dimensions parsed from `viewBox` or `width`/`height` attributes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SvgDimensions {
    /// Intrinsic width in SVG user units / pixels.
    pub width: u32,
    /// Intrinsic height in SVG user units / pixels.
    pub height: u32,
}

/// Pre-rasterized SVG preview asset ready for zero-allocation `ui()` rendering.
pub struct SvgPreviewAsset {
    /// CPU-rasterized RGBA bitmap (`zeno` backend).
    pub bitmap: Bitmap,
    /// Intrinsic dimensions parsed from the source SVG.
    pub dims: SvgDimensions,
    /// Pre-formatted info text (`"256 × 256 px"`).
    pub dims_label: String,
    /// Raster size used when invoking `SvgIconCache::insert_svg`.
    pub raster_size: u16,
}

/// Action emitted by the SVG preview zoom toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvgPreviewAction {
    /// No user interaction this frame.
    None,
    /// Decrease zoom to the previous discrete step.
    ZoomOut,
    /// Reset zoom to `100%`.
    ZoomReset,
    /// Increase zoom to the next discrete step.
    ZoomIn,
    /// Toggle subtle checkerboard backdrop.
    ToggleBackdrop,
}

/// Extracts intrinsic `(width, height)` from an SVG document header without XML DOM allocation.
#[must_use]
pub fn parse_svg_dimensions(svg: &str) -> SvgDimensions {
    let bytes = svg.as_bytes();
    let mut pos = 0_usize;
    while pos < bytes.len() {
        let Some(rel_lt) = svg[pos..].find('<') else {
            break;
        };
        let lt = pos + rel_lt;
        if svg[lt..].starts_with("<!--") {
            pos = svg[lt + 4..].find("-->").map_or(bytes.len(), |i| lt + 4 + i + 3);
            continue;
        }
        if svg[lt..].starts_with("<?") || svg[lt..].starts_with("<!") {
            pos = svg[lt..].find('>').map_or(bytes.len(), |i| lt + i + 1);
            continue;
        }
        let Some(rel_gt) = svg[lt..].find('>') else {
            break;
        };
        let gt = lt + rel_gt;
        let inner = svg[lt + 1..gt].trim().trim_end_matches('/').trim();
        let lower_prefix: String = inner.chars().take(4).flat_map(char::to_lowercase).collect();
        if lower_prefix == "svg " || lower_prefix == "svg" {
            let w_attr = extract_attr(inner, "width").and_then(parse_len);
            let h_attr = extract_attr(inner, "height").and_then(parse_len);
            if let (Some(w), Some(h)) = (w_attr, h_attr)
                && w > 0.0
                && h > 0.0
            {
                return SvgDimensions {
                    width: w.round().max(1.0) as u32,
                    height: h.round().max(1.0) as u32,
                };
            }
            if let Some(vb) = extract_attr(inner, "viewBox")
                .or_else(|| extract_attr(inner, "viewbox"))
                .and_then(parse_view_box)
            {
                return vb;
            }
            break;
        }
        pos = gt + 1;
    }
    SvgDimensions {
        width: 256,
        height: 256,
    }
}

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let needle = name.to_ascii_lowercase();
    let mut start = 0_usize;
    while let Some(found) = lower[start..].find(&needle) {
        let idx = start + found;
        let before_ok = idx == 0
            || lower
                .as_bytes()
                .get(idx - 1)
                .is_some_and(|b| b.is_ascii_whitespace());
        let after_idx = idx + needle.len();
        if before_ok {
            let rest = &tag[after_idx..];
            let trimmed = rest.trim_start();
            if let Some(after_eq) = trimmed.strip_prefix('=') {
                let val_start = after_eq.trim_start();
                let quote = val_start.chars().next()?;
                if quote == '"' || quote == '\'' {
                    let inner = &val_start[quote.len_utf8()..];
                    let end = inner.find(quote)?;
                    return Some(&inner[..end]);
                }
            }
        }
        start = after_idx;
    }
    None
}

fn parse_len(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    let num_end = trimmed
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == '+'))
        .unwrap_or(trimmed.len());
    let val: f32 = trimmed[..num_end].parse().ok()?;
    val.is_finite().then_some(val)
}

fn parse_view_box(raw: &str) -> Option<SvgDimensions> {
    let parts: Vec<f32> = raw
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f32>().ok())
        .collect();
    if parts.len() == 4 && parts[2] > 0.0 && parts[3] > 0.0 {
        Some(SvgDimensions {
            width: parts[2].round().max(1.0) as u32,
            height: parts[3].round().max(1.0) as u32,
        })
    } else {
        None
    }
}

/// Computes the next zoom percentage step relative to `current`.
#[must_use]
pub fn step_zoom(current: u16, zoom_in: bool) -> u16 {
    if zoom_in {
        SVG_ZOOM_STEPS
            .iter()
            .copied()
            .find(|&s| s > current)
            .unwrap_or(*SVG_ZOOM_STEPS.last().unwrap_or(&400))
    } else {
        SVG_ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|&s| s < current)
            .unwrap_or(*SVG_ZOOM_STEPS.first().unwrap_or(&25))
    }
}

/// Renders the standalone pure-CPU `.svg` preview pane with zoom controls and dimensions bar.
#[allow(clippy::too_many_arguments)]
pub fn render_svg_preview(
    ui: &mut Ui<'_>,
    rel_path: &Path,
    asset: Option<&SvgPreviewAsset>,
    failed_message: Option<&str>,
    zoom_percent: u16,
    zoom_label: &str,
    show_backdrop: bool,
    theme: &ThemePackage,
) -> SvgPreviewAction {
    let bg = to_cpui_color(theme.colors.editor_bg);
    let bar_bg = to_cpui_color(theme.colors.side_bar_bg);
    let fg = to_cpui_color(theme.colors.editor_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let border = to_cpui_color(theme.colors.side_bar_border);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let backdrop_bg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x2A2A2D)
    } else {
        Rgba8::rgb(0xEAEAEF)
    });
    let mut action = SvgPreviewAction::None;

    ui.container(Style::column().fill().bg(bg).overflow_hidden())
        .children(|ui| {
            // Toolbar header showing SVG dimensions and zoom controls.
            ui.container(
                Style::row()
                    .w_fill()
                    .h(30)
                    .px(12)
                    .gap(8)
                    .bg(bar_bg)
                    .items_center()
                    .justify_between()
                    .overflow_hidden(),
            )
            .children(|ui| {
                ui.row().gap(10).items_center().overflow_hidden().children(|ui| {
                    let name = rel_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("image.svg");
                    ui.text(name).text_size(12).font_semibold().text_color(fg);
                    if let Some(a) = asset {
                        ui.text(a.dims_label.as_str()).text_size(11).text_color(muted);
                    }
                    ui.text("Pure-CPU zeno").text_size(10).text_color(muted);
                });

                ui.row().gap(4).items_center().children(|ui| {
                    if toolbar_btn(ui, "-", hover_bg, fg) {
                        action = SvgPreviewAction::ZoomOut;
                    }
                    if toolbar_btn(ui, zoom_label, hover_bg, fg) {
                        action = SvgPreviewAction::ZoomReset;
                    }
                    if toolbar_btn(ui, "+", hover_bg, fg) {
                        action = SvgPreviewAction::ZoomIn;
                    }
                    let bg_label = if show_backdrop { "BG: On" } else { "BG: Off" };
                    if toolbar_btn(ui, bg_label, hover_bg, muted) {
                        action = SvgPreviewAction::ToggleBackdrop;
                    }
                });
            });
            ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});

            // Centered scrollable image canvas.
            crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
                ui.container(Style::column().fill().center().p(24)).children(|ui| {
                    if let Some(a) = asset {
                        let scale = f32::from(zoom_percent) / 100.0;
                        let draw_w = (a.dims.width as f32 * scale).clamp(16.0, 2048.0);
                        let draw_h = (a.dims.height as f32 * scale).clamp(16.0, 2048.0);
                        let frame_bg = if show_backdrop {
                            backdrop_bg
                        } else {
                            Color::hex(0x000000).alpha(0.0)
                        };
                        ui.container(
                            Style::column()
                                .p(12)
                                .rounded(4)
                                .bg(frame_bg)
                                .border(1, border)
                                .center(),
                        )
                        .children(|ui| {
                            ui.image(&a.bitmap).size(draw_w, draw_h);
                        });
                    } else if let Some(msg) = failed_message {
                        ui.text(msg)
                            .text_sm()
                            .text_color(to_cpui_color(theme.colors.editor_error_fg));
                    } else {
                        ui.text("Rasterizing SVG off-thread...")
                            .text_sm()
                            .text_color(muted);
                    }
                });
            });
        });

    action
}

fn toolbar_btn(ui: &mut Ui<'_>, label: &str, hover_bg: Color, fg: Color) -> bool {
    let (_, resp) = ui
        .container(Style::row().h(22).px(8).rounded(3).center())
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.text(label).text_size(11).text_color(fg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}
