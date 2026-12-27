//! Minimal pure-CPU SVG rasterizer backed by `zeno`.

use std::collections::HashMap;
use std::sync::Arc;

use zeno::{Fill, Format, Mask, Origin, Style, Transform};

use super::RgbaBitmap;
use crate::Rgba8;

#[derive(Clone, Copy, Debug)]
struct SvgPaint {
    fill: Rgba8,
    opacity: f32,
    fill_rule: Fill,
}

impl Default for SvgPaint {
    fn default() -> Self {
        Self {
            fill: Rgba8::rgb(0x000000),
            opacity: 1.0,
            fill_rule: Fill::NonZero,
        }
    }
}

impl RgbaBitmap {
    /// Four rotated coverage samples per pixel for small extension icons.
    pub fn from_svg_multisampled(svg: &str, size: u16) -> Option<Self> {
        if size > 256 {
            return None;
        }
        rasterize_svg(svg, size, true)
    }
}

/// Rasterizes simple icon SVGs (`<path>`, `<circle>`, `<ellipse>`, `<rect>`, `<polygon>`, `<polyline>`, `<g>`)
/// onto a `size x size` non-premultiplied RGBA8 bitmap using `zeno::Mask`.
pub(super) fn rasterize_svg(svg: &str, size: u16, multisample: bool) -> Option<RgbaBitmap> {
    if size == 0 {
        return None;
    }
    let px_size = u32::from(size);
    let mut canvas = vec![0u8; (px_size * px_size * 4) as usize];
    let raster_size = if multisample { px_size * 4 } else { px_size };
    let mut alpha_buf = vec![0u8; (raster_size * raster_size) as usize];

    let mut view_box = (0.0f32, 0.0f32, px_size as f32, px_size as f32);
    let mut paint_stack = vec![SvgPaint::default()];
    let mut rendered_any = false;

    let mut pos = 0usize;
    let bytes = svg.as_bytes();
    while pos < bytes.len() {
        let Some(rel_lt) = svg[pos..].find('<') else {
            break;
        };
        let lt = pos + rel_lt;
        if svg[lt..].starts_with("<!--") {
            pos = svg[lt + 4..]
                .find("-->")
                .map_or(bytes.len(), |i| lt + 4 + i + 3);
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
        let inner = svg[lt + 1..gt].trim();
        pos = gt + 1;

        if let Some(closing) = inner.strip_prefix('/') {
            let tag = closing.trim().to_ascii_lowercase();
            if tag == "g" && paint_stack.len() > 1 {
                paint_stack.pop();
            }
            continue;
        }

        let (self_closing, content) = if let Some(stripped) = inner.strip_suffix('/') {
            (true, stripped.trim())
        } else {
            (false, inner)
        };

        let (tag_raw, attrs_str) = split_tag_and_attrs(content);
        let tag = tag_raw.to_ascii_lowercase();
        let attrs = parse_xml_attrs(attrs_str);

        if tag == "svg" {
            if let Some(vb) = attrs.get("viewbox").and_then(|s| parse_view_box(s)) {
                view_box = vb;
            } else if let (Some(w), Some(h)) = (
                attrs.get("width").and_then(|s| parse_svg_len(s)),
                attrs.get("height").and_then(|s| parse_svg_len(s)),
            ) && w > 0.0
                && h > 0.0
            {
                view_box = (0.0, 0.0, w, h);
            }
            if let Some(next_paint) =
                derive_paint(paint_stack.last().copied().unwrap_or_default(), &attrs)
                && let Some(top) = paint_stack.last_mut()
            {
                *top = next_paint;
            }
            continue;
        }

        if tag == "g" {
            let inherited = paint_stack.last().copied().unwrap_or_default();
            let next = derive_paint(inherited, &attrs).unwrap_or(inherited);
            if !self_closing {
                paint_stack.push(next);
            }
            continue;
        }

        let inherited = paint_stack.last().copied().unwrap_or_default();
        let Some(shape_paint) = derive_paint(inherited, &attrs) else {
            continue;
        };

        let path_data = match tag.as_str() {
            "path" => attrs.get("d").map(String::as_str).map(str::to_owned),
            "circle" => circle_to_path(&attrs),
            "ellipse" => ellipse_to_path(&attrs),
            "rect" => rect_to_path(&attrs),
            "polygon" => points_to_path(&attrs, true),
            "polyline" => points_to_path(&attrs, false),
            _ => None,
        };
        let Some(d) = path_data else {
            continue;
        };
        if d.trim().is_empty() {
            continue;
        }

        let (vb_x, vb_y, vb_w, vb_h) = view_box;
        if vb_w <= 0.0 || vb_h <= 0.0 {
            continue;
        }
        let sx = raster_size as f32 / vb_w;
        let sy = raster_size as f32 / vb_h;
        let transform = Transform::translation(-vb_x, -vb_y).then_scale(sx, sy);

        alpha_buf.fill(0);
        Mask::new(d.as_str())
            .style(Style::Fill(shape_paint.fill_rule))
            .format(Format::Alpha)
            .origin(Origin::TopLeft)
            .transform(Some(transform))
            .size(raster_size, raster_size)
            .render_into(&mut alpha_buf, None);

        if multisample {
            // Resolve the standard 4x rotated grid into the front of the coverage buffer.
            let stride = raster_size as usize;
            for i in 0..usize::from(size).pow(2) {
                let base = (i / usize::from(size) * stride + i % usize::from(size)) * 4;
                let hits = [1, stride + 3, stride * 2, stride * 3 + 2]
                    .into_iter()
                    .filter(|offset| alpha_buf[base + offset] >= 128)
                    .count();
                alpha_buf[i] = ((hits * 255 + 2) / 4) as u8;
            }
        }

        blend_mask_non_premultiplied(
            &mut canvas,
            &alpha_buf[..usize::from(size).pow(2)],
            shape_paint.fill,
            shape_paint.opacity,
        );
        rendered_any = true;
    }

    if !rendered_any {
        return None;
    }

    Some(RgbaBitmap {
        width: size,
        height: size,
        rgba: Arc::from(canvas),
    })
}

fn blend_mask_non_premultiplied(dst: &mut [u8], mask: &[u8], color: Rgba8, opacity: f32) {
    let base_a = (f32::from(color.a) / 255.0) * opacity.clamp(0.0, 1.0);
    let sr = f32::from(color.r);
    let sg = f32::from(color.g);
    let sb = f32::from(color.b);

    for (pixel, &cov) in dst.as_chunks_mut::<4>().0.iter_mut().zip(mask.iter()) {
        if cov == 0 {
            continue;
        }
        let sa = (f32::from(cov) / 255.0) * base_a;
        if sa <= 0.0 {
            continue;
        }
        let da = f32::from(pixel[3]) / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.0 {
            continue;
        }
        let dr = f32::from(pixel[0]);
        let dg = f32::from(pixel[1]);
        let db = f32::from(pixel[2]);

        pixel[0] = ((sr * sa + dr * da * (1.0 - sa)) / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        pixel[1] = ((sg * sa + dg * da * (1.0 - sa)) / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        pixel[2] = ((sb * sa + db * da * (1.0 - sa)) / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        pixel[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

fn derive_paint(base: SvgPaint, attrs: &HashMap<String, String>) -> Option<SvgPaint> {
    let mut paint = base;
    if let Some(fill_str) = attrs.get("fill") {
        let f = fill_str.trim();
        if f.eq_ignore_ascii_case("none") || f.eq_ignore_ascii_case("transparent") {
            return None;
        }
        if let Some(color) = parse_svg_color(f) {
            paint.fill = color;
        }
    }
    if let Some(op) = attrs.get("opacity").and_then(|s| s.parse::<f32>().ok()) {
        paint.opacity *= op.clamp(0.0, 1.0);
    }
    if let Some(fop) = attrs
        .get("fill-opacity")
        .and_then(|s| s.parse::<f32>().ok())
    {
        paint.opacity *= fop.clamp(0.0, 1.0);
    }
    if let Some(rule) = attrs.get("fill-rule") {
        paint.fill_rule = if rule.eq_ignore_ascii_case("evenodd") {
            Fill::EvenOdd
        } else {
            Fill::NonZero
        };
    }
    Some(paint)
}

fn parse_svg_color(raw: &str) -> Option<Rgba8> {
    let trimmed = raw.trim();
    if trimmed.starts_with('#') {
        return Rgba8::parse_vscode_hex(trimmed);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "black" => Some(Rgba8::rgb(0x000000)),
        "white" => Some(Rgba8::rgb(0xFFFFFF)),
        "red" => Some(Rgba8::rgb(0xFF0000)),
        "green" => Some(Rgba8::rgb(0x008000)),
        "blue" => Some(Rgba8::rgb(0x0000FF)),
        "yellow" => Some(Rgba8::rgb(0xFFFF00)),
        "cyan" => Some(Rgba8::rgb(0x00FFFF)),
        "magenta" => Some(Rgba8::rgb(0xFF00FF)),
        "orange" => Some(Rgba8::rgb(0xFFA500)),
        "gray" | "grey" => Some(Rgba8::rgb(0x808080)),
        "currentcolor" => Some(Rgba8::rgb(0xCCCCCC)),
        _ => None,
    }
}

fn split_tag_and_attrs(s: &str) -> (&str, &str) {
    match s.find(char::is_whitespace) {
        Some(idx) => (&s[..idx], s[idx..].trim()),
        None => (s, ""),
    }
}

fn parse_xml_attrs(mut input: &str) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    while !input.is_empty() {
        input = input.trim_start();
        if input.is_empty() {
            break;
        }
        let Some(eq) = input.find('=') else {
            break;
        };
        let key = input[..eq].trim().to_ascii_lowercase();
        input = input[eq + 1..].trim_start();
        let Some(quote) = input.chars().next() else {
            break;
        };
        if quote != '"' && quote != '\'' {
            break;
        }
        input = &input[quote.len_utf8()..];
        let Some(end_q) = input.find(quote) else {
            break;
        };
        let val = input[..end_q].to_string();
        attrs.insert(key, val);
        input = &input[end_q + quote.len_utf8()..];
    }
    attrs
}

fn parse_svg_len(s: &str) -> Option<f32> {
    let trimmed = s.trim().trim_end_matches("px");
    trimmed.parse::<f32>().ok()
}

fn parse_view_box(s: &str) -> Option<(f32, f32, f32, f32)> {
    let nums: Vec<f32> = s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f32>().ok())
        .collect();
    if nums.len() == 4 {
        Some((nums[0], nums[1], nums[2], nums[3]))
    } else {
        None
    }
}

fn circle_to_path(attrs: &HashMap<String, String>) -> Option<String> {
    let cx = attrs.get("cx").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let cy = attrs.get("cy").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let r = attrs.get("r").and_then(|s| parse_svg_len(s))?;
    if r <= 0.0 {
        return None;
    }
    Some(format!(
        "M {} {} A {} {} 0 1 0 {} {} A {} {} 0 1 0 {} {} Z",
        cx - r,
        cy,
        r,
        r,
        cx + r,
        cy,
        r,
        r,
        cx - r,
        cy
    ))
}

fn ellipse_to_path(attrs: &HashMap<String, String>) -> Option<String> {
    let cx = attrs.get("cx").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let cy = attrs.get("cy").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let rx = attrs.get("rx").and_then(|s| parse_svg_len(s))?;
    let ry = attrs.get("ry").and_then(|s| parse_svg_len(s))?;
    if rx <= 0.0 || ry <= 0.0 {
        return None;
    }
    Some(format!(
        "M {} {} A {} {} 0 1 0 {} {} A {} {} 0 1 0 {} {} Z",
        cx - rx,
        cy,
        rx,
        ry,
        cx + rx,
        cy,
        rx,
        ry,
        cx - rx,
        cy
    ))
}

fn rect_to_path(attrs: &HashMap<String, String>) -> Option<String> {
    let x = attrs.get("x").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let y = attrs.get("y").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let w = attrs.get("width").and_then(|s| parse_svg_len(s))?;
    let h = attrs.get("height").and_then(|s| parse_svg_len(s))?;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let rx = attrs
        .get("rx")
        .and_then(|s| parse_svg_len(s))
        .unwrap_or(0.0)
        .min(w * 0.5);
    let ry = attrs
        .get("ry")
        .and_then(|s| parse_svg_len(s))
        .unwrap_or(rx)
        .min(h * 0.5);
    if rx > 0.0 && ry > 0.0 {
        Some(format!(
            "M {} {} H {} A {} {} 0 0 1 {} {} V {} A {} {} 0 0 1 {} {} H {} A {} {} 0 0 1 {} {} V {} A {} {} 0 0 1 {} {} Z",
            x + rx,
            y,
            x + w - rx,
            rx,
            ry,
            x + w,
            y + ry,
            y + h - ry,
            rx,
            ry,
            x + w - rx,
            y + h,
            x + rx,
            rx,
            ry,
            x,
            y + h - ry,
            y + ry,
            rx,
            ry,
            x + rx,
            y
        ))
    } else {
        Some(format!("M {} {} h {} v {} h {} Z", x, y, w, h, -w))
    }
}

fn points_to_path(attrs: &HashMap<String, String>, close: bool) -> Option<String> {
    let raw = attrs.get("points")?;
    let nums: Vec<f32> = raw
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f32>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let mut out = format!("M {} {}", nums[0], nums[1]);
    for pair in nums[2..].as_chunks::<2>().0 {
        out.push_str(&format!(" L {} {}", pair[0], pair[1]));
    }
    if close {
        out.push_str(" Z");
    }
    Some(out)
}
