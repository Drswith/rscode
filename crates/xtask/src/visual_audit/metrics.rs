//! Unmasked dual pixel/centroid comparison metrics and red-box triptych renderer (`ADR-0008`).
//!
//! All morphological smear masking has been physically deleted. Structural comparisons run raw
//! (`max_channel_diff <= 3/255`, `< 0.5%` budget) everywhere outside tight glyph/icon ink pixels
//! + `1px` AA ring inside `glyph_boxes`, while every glyph box is verified by ink-projection
//!   centroid (`<= 1.5px`) and peak foreground RGB delta (`<= 30/255`).

use super::dual_audit::{
    DualAuditMetrics, GlyphBox, RgbView, audit_dual, audit_dual_two_sided,
    build_tight_ink_exclusion, channel_diff, MAX_STRUCTURAL_CHANNEL_DELTA,
};
use super::png_codec::RgbImage;

/// Runs the unmasked dual audit comparing `golden` (live Electron PNG) vs `actual` (`rscode` PNG).
#[must_use]
pub fn compare_crops_dual(
    golden: &RgbImage,
    actual: &RgbImage,
    glyph_boxes: &[GlyphBox],
) -> DualAuditMetrics {
    audit_dual(as_view(golden), as_view(actual), glyph_boxes)
}

/// Runs the unmasked two-sided dual audit with crop-local actual glyph boxes to exclude
/// cross-engine glyph-advance ink differences without altering structural thresholds.
#[must_use]
pub fn compare_crops_dual_two_sided(
    golden: &RgbImage,
    actual: &RgbImage,
    golden_boxes: &[GlyphBox],
    actual_boxes: &[GlyphBox],
) -> DualAuditMetrics {
    audit_dual_two_sided(as_view(golden), as_view(actual), golden_boxes, actual_boxes)
}

/// Renders a 3-panel triptych image:
/// `VS Code 1.151.1 Live | rscode WorkbenchApp | Unmasked Red-Box Diff Heatmap`.
///
/// Highlights structural diff pixels (`> 3/255` outside tight glyph ink) in bright red, and
/// dims glyph-only AA differences in faint amber so reviewers instantly spot real defects.
#[must_use]
pub fn render_triptych(
    golden: &RgbImage,
    actual: &RgbImage,
    glyph_boxes: &[GlyphBox],
) -> RgbImage {
    render_triptych_two_sided(golden, actual, glyph_boxes, &[])
}

/// Two-sided variant of [`render_triptych`] using crop-local actual tight glyph-ink boxes.
#[must_use]
pub fn render_triptych_two_sided(
    golden: &RgbImage,
    actual: &RgbImage,
    golden_boxes: &[GlyphBox],
    actual_boxes: &[GlyphBox],
) -> RgbImage {
    let w = golden.width.max(actual.width);
    let h = golden.height.max(actual.height);
    let gap = 4u32;
    let out_w = w * 3 + gap * 2;
    let mut out = RgbImage::filled(out_w, h, [0x2A, 0x2B, 0x2C]);

    let mut exclude = build_tight_ink_exclusion(as_view(golden), as_view(actual), w, h, golden_boxes);
    if !actual_boxes.is_empty() {
        let excl_actual =
            build_tight_ink_exclusion(as_view(golden), as_view(actual), w, h, actual_boxes);
        for (dst, src) in exclude.iter_mut().zip(excl_actual) {
            *dst |= src;
        }
    }
    let wu = w as usize;

    for y in 0..h {
        for x in 0..w {
            let in_g = x < golden.width && y < golden.height;
            let in_a = x < actual.width && y < actual.height;
            let gp = if in_g { golden.pixel(x, y) } else { [0x10, 0x10, 0x10] };
            let ap = if in_a { actual.pixel(x, y) } else { [0x10, 0x10, 0x10] };
            out.set_pixel(x, y, gp);
            out.set_pixel(w + gap + x, y, ap);

            let d = if in_g && in_a { channel_diff(gp, ap) } else { 255 };
            let is_excl = exclude[y as usize * wu + x as usize];
            let overlay = if d > MAX_STRUCTURAL_CHANNEL_DELTA && !is_excl {
                let t = (f32::from(d) / 48.0).clamp(0.60, 1.0);
                [
                    (f32::from(ap[0]) * (1.0 - t) + 255.0 * t) as u8,
                    (f32::from(ap[1]) * (1.0 - t) + 32.0 * t) as u8,
                    (f32::from(ap[2]) * (1.0 - t) + 32.0 * t) as u8,
                ]
            } else if d > MAX_STRUCTURAL_CHANNEL_DELTA && is_excl {
                [
                    (u16::from(ap[0]) / 2 + 80).min(255) as u8,
                    (u16::from(ap[1]) / 2 + 60).min(255) as u8,
                    ap[2] / 2,
                ]
            } else {
                [ap[0] / 2, ap[1] / 2, ap[2] / 2]
            };
            out.set_pixel(w * 2 + gap * 2 + x, y, overlay);
        }
    }

    // Draw 1px amber outlines around failed glyph_boxes on the diff panel.
    let m = compare_crops_dual_two_sided(golden, actual, golden_boxes, actual_boxes);
    let ox = w * 2 + gap * 2;
    for chk in &m.glyph_checks {
        if chk.passed {
            continue;
        }
        let x0 = chk.x.floor().max(0.0) as u32;
        let y0 = chk.y.floor().max(0.0) as u32;
        let x1 = (chk.x + chk.width).ceil().min(f64::from(w)).max(0.0) as u32;
        let y1 = (chk.y + chk.height).ceil().min(f64::from(h)).max(0.0) as u32;
        for x in x0..x1 {
            out.set_pixel(ox + x, y0, [0xFF, 0xCC, 0x00]);
            if y1 > 0 {
                out.set_pixel(ox + x, y1 - 1, [0xFF, 0xCC, 0x00]);
            }
        }
        for y in y0..y1 {
            out.set_pixel(ox + x0, y, [0xFF, 0xCC, 0x00]);
            if x1 > 0 {
                out.set_pixel(ox + x1 - 1, y, [0xFF, 0xCC, 0x00]);
            }
        }
    }
    out
}

#[inline]
fn as_view(img: &RgbImage) -> RgbView<'_> {
    RgbView {
        width: img.width,
        height: img.height,
        data: &img.data,
    }
}

#[cfg(test)]
mod tests {
    use super::super::dual_audit::GlyphBoxKind;
    use super::*;

    fn fill_rect(img: &mut RgbImage, x0: u32, y0: u32, w: u32, h: u32, rgb: [u8; 3]) {
        for y in y0..(y0 + h).min(img.height) {
            for x in x0..(x0 + w).min(img.width) {
                img.set_pixel(x, y, rgb);
            }
        }
    }

    fn draw_box(img: &mut RgbImage, x0: u32, y0: u32, w: u32, h: u32, border: [u8; 3], fill: [u8; 3]) {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let on_edge = x == x0 || x == x0 + w - 1 || y == y0 || y == y0 + h - 1;
                img.set_pixel(x, y, if on_edge { border } else { fill });
            }
        }
    }

    fn draw_stroke_glyph(img: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, fg: [u8; 3]) {
        fill_rect(img, x, y, 2, h, fg);
        fill_rect(img, x + w.saturating_sub(2), y, 2, h, fg);
        fill_rect(img, x, y + h / 2, w, 2, fg);
    }

    #[test]
    fn identical_crop_with_1lsb_noise_passes_dual_audit() {
        let mut g = RgbImage::filled(128, 36, [0x19, 0x1A, 0x1B]);
        let mut a = RgbImage::filled(128, 36, [0x1A, 0x1A, 0x1C]);
        draw_box(&mut g, 12, 6, 104, 24, [0x33, 0x35, 0x36], [0x20, 0x21, 0x22]);
        draw_box(&mut a, 12, 6, 104, 24, [0x34, 0x35, 0x36], [0x20, 0x22, 0x22]);
        draw_stroke_glyph(&mut g, 24, 12, 10, 12, [0xBF, 0xBF, 0xBF]);
        draw_stroke_glyph(&mut a, 24, 12, 10, 12, [0xC1, 0xBF, 0xBE]);
        let boxes = vec![GlyphBox {
            kind: GlyphBoxKind::Icon,
            text: "codicon-search".into(),
            x: 22.0,
            y: 10.0,
            width: 14.0,
            height: 16.0,
            fg_rgb: [0xBF, 0xBF, 0xBF],
            font_weight: 400,
        }];
        let m = compare_crops_dual(&g, &a, &boxes);
        assert!(m.passed, "expected pass, got {:?}", m.failure_reasons);
        assert_eq!(m.structural_diff_pixels, 0);
    }

    #[test]
    fn neg_1_wrong_text_fails() {
        let mut g = RgbImage::filled(140, 32, [0x19, 0x1A, 0x1B]);
        let mut a = RgbImage::filled(140, 32, [0x19, 0x1A, 0x1B]);
        // Golden has "OK" glyph centered near x=36; actual draws a longer bar shifted right to x=62.
        draw_stroke_glyph(&mut g, 30, 10, 12, 12, [0xBF, 0xBF, 0xBF]);
        draw_stroke_glyph(&mut a, 58, 10, 12, 12, [0xBF, 0xBF, 0xBF]);
        let boxes = vec![GlyphBox {
            kind: GlyphBoxKind::Text,
            text: "Save".into(),
            x: 20.0,
            y: 8.0,
            width: 80.0,
            height: 16.0,
            fg_rgb: [0xBF, 0xBF, 0xBF],
            font_weight: 400,
        }];
        let m = compare_crops_dual(&g, &a, &boxes);
        assert!(!m.passed, "wrong_text must fail dual audit");
        assert!(m.max_centroid_delta_px > 1.5);
    }

    #[test]
    fn neg_2_missing_icon_fails() {
        let mut g = RgbImage::filled(80, 32, [0x19, 0x1A, 0x1B]);
        let a = RgbImage::filled(80, 32, [0x19, 0x1A, 0x1B]);
        draw_stroke_glyph(&mut g, 32, 8, 14, 14, [0x8C, 0x8C, 0x8C]);
        let boxes = vec![GlyphBox {
            kind: GlyphBoxKind::Icon,
            text: "codicon-settings-gear".into(),
            x: 28.0,
            y: 6.0,
            width: 22.0,
            height: 20.0,
            fg_rgb: [0x8C, 0x8C, 0x8C],
            font_weight: 400,
        }];
        let m = compare_crops_dual(&g, &a, &boxes);
        assert!(!m.passed, "missing_icon must fail dual audit");
        assert_eq!(m.missing_ink_boxes, 1);
    }

    #[test]
    fn neg_3_merged_keycaps_fails() {
        let mut g = RgbImage::filled(96, 32, [0x12, 0x13, 0x14]);
        let mut a = RgbImage::filled(96, 32, [0x12, 0x13, 0x14]);
        // Two separated keycaps with 4px gap (x=10..34 and x=38..62).
        draw_box(&mut g, 10, 7, 24, 18, [0x50, 0x52, 0x54], [0x26, 0x27, 0x28]);
        draw_box(&mut g, 38, 7, 24, 18, [0x50, 0x52, 0x54], [0x26, 0x27, 0x28]);
        draw_stroke_glyph(&mut g, 18, 11, 8, 10, [0xFF, 0xFF, 0xFF]);
        draw_stroke_glyph(&mut g, 46, 11, 8, 10, [0xFF, 0xFF, 0xFF]);
        // Actual merges them together across the 4px gap!
        draw_box(&mut a, 10, 7, 52, 18, [0x50, 0x52, 0x54], [0x26, 0x27, 0x28]);
        draw_stroke_glyph(&mut a, 18, 11, 8, 10, [0xFF, 0xFF, 0xFF]);
        draw_stroke_glyph(&mut a, 46, 11, 8, 10, [0xFF, 0xFF, 0xFF]);
        let boxes = vec![
            GlyphBox {
                kind: GlyphBoxKind::Keycap,
                text: "⌘".into(),
                x: 10.0,
                y: 7.0,
                width: 24.0,
                height: 18.0,
                fg_rgb: [0xFF, 0xFF, 0xFF],
                font_weight: 400,
            },
            GlyphBox {
                kind: GlyphBoxKind::Keycap,
                text: "K".into(),
                x: 38.0,
                y: 7.0,
                width: 24.0,
                height: 18.0,
                fg_rgb: [0xFF, 0xFF, 0xFF],
                font_weight: 400,
            },
        ];
        let m = compare_crops_dual(&g, &a, &boxes);
        assert!(!m.passed, "merged_keycaps must fail dual audit");
        assert_eq!(m.merged_keycap_gaps, 1);
        assert!(m.structural_diff_ratio >= 0.005);
    }

    #[test]
    fn neg_4_reversed_concave_shoulder_fails() {
        let mut g = RgbImage::filled(120, 44, [0x19, 0x1A, 0x1B]);
        let mut a = RgbImage::filled(120, 44, [0x19, 0x1A, 0x1B]);
        // Active tab body bottom-connected to #121314 editor card.
        fill_rect(&mut g, 20, 8, 80, 36, [0x12, 0x13, 0x14]);
        fill_rect(&mut a, 20, 8, 80, 36, [0x12, 0x13, 0x14]);
        // Concave shoulder flares outward at y=28..34 in golden, inward (reversed!) in actual.
        for dy in 0..6u32 {
            let flare = dy + 1;
            fill_rect(&mut g, 20 - flare, 28 + dy, flare, 1, [0x12, 0x13, 0x14]);
            fill_rect(&mut a, 20, 28 + dy, flare, 1, [0x19, 0x1A, 0x1B]);
        }
        let m = compare_crops_dual(&g, &a, &[]);
        assert!(!m.passed, "reversed_concave_shoulder must fail dual audit");
        assert!(m.structural_diff_ratio >= 0.005);
    }

    #[test]
    fn neg_5_pill_scrollbar_fails() {
        let mut g = RgbImage::filled(64, 120, [0x19, 0x1A, 0x1B]);
        let mut a = RgbImage::filled(64, 120, [0x19, 0x1A, 0x1B]);
        // Golden: flat rectangular 10px edge-flush scrollbar slider.
        fill_rect(&mut g, 54, 20, 10, 60, [0x3E, 0x40, 0x42]);
        // Actual: rounded inset pill scrollbar (6px wide with corner cutouts).
        fill_rect(&mut a, 56, 22, 6, 56, [0x3E, 0x40, 0x42]);
        let m = compare_crops_dual(&g, &a, &[]);
        assert!(!m.passed, "pill_scrollbar must fail dual audit");
        assert!(m.structural_diff_ratio >= 0.005);
    }

    #[test]
    fn neg_6_missing_highlight_slice_fails() {
        let mut g = RgbImage::filled(128, 32, [0x20, 0x21, 0x22]);
        let mut a = RgbImage::filled(128, 32, [0x20, 0x21, 0x22]);
        // Golden highlights "View:" in bright #48A0C7; actual renders dim un-highlighted #BFBFBF.
        draw_stroke_glyph(&mut g, 24, 9, 28, 14, [0x48, 0xA0, 0xC7]);
        draw_stroke_glyph(&mut a, 24, 9, 28, 14, [0xBF, 0xBF, 0xBF]);
        let boxes = vec![GlyphBox {
            kind: GlyphBoxKind::Highlight,
            text: "View:".into(),
            x: 22.0,
            y: 7.0,
            width: 34.0,
            height: 18.0,
            fg_rgb: [0x48, 0xA0, 0xC7],
            font_weight: 700,
        }];
        let m = compare_crops_dual(&g, &a, &boxes);
        assert!(!m.passed, "missing_highlight_slice must fail dual audit");
        assert!(m.max_fg_peak_delta > super::super::MAX_FG_PEAK_DELTA);
    }

    #[test]
    fn neg_7_shifted_border_2px_fails() {
        let mut g = RgbImage::filled(128, 40, [0x19, 0x1A, 0x1B]);
        let mut a = RgbImage::filled(128, 40, [0x19, 0x1A, 0x1B]);
        draw_box(&mut g, 16, 6, 96, 28, [0x44, 0x46, 0x48], [0x20, 0x21, 0x22]);
        draw_box(&mut a, 18, 6, 96, 28, [0x44, 0x46, 0x48], [0x20, 0x21, 0x22]);
        let m = compare_crops_dual(&g, &a, &[]);
        assert!(!m.passed, "shifted_border_2px must fail dual audit");
        assert!(m.structural_diff_ratio >= 0.005);
    }
}
