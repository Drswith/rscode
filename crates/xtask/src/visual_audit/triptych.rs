//! Failing-frame 3-up diagnostic triptych generator with 4× amplified red diff mask and
//! Top-5 connected-component red bounding boxes (`ADR-0012` Lock 3).
//!
//! Writes `target/visual-audit/triptychs/<mode>/<frame_id>.png` ONLY for frames where
//! `structural_diff_ratio > 0.005` OR `missing_ink_boxes > 0`. Stale PNGs from previously
//! failing frames that now pass are removed by [`clear_triptychs_dir`] at run start.

use std::collections::VecDeque;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::dual_audit::{
    MAX_STRUCTURAL_CHANNEL_DELTA, MAX_STRUCTURAL_DIFF_RATIO, RgbView, build_tight_ink_exclusion,
    build_two_sided_tight_ink_exclusion, channel_diff, GlyphBox,
};
use super::png_codec::RgbImage;

/// Number of largest connected-component diff regions highlighted and serialized.
pub const TOP_DIFF_BBOX_LIMIT: usize = 5;
/// Amplification factor applied to structural mismatch channel delta in the right diff panel.
pub const DIFF_AMPLIFICATION: u16 = 4;

/// Axis-aligned bounding box of a connected component of structural diff pixels.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffBbox {
    /// 1-based rank ordered descending by `diff_pixels`.
    pub rank: usize,
    /// Left X coordinate in crop/window logical pixels.
    pub x: u32,
    /// Top Y coordinate in crop/window logical pixels.
    pub y: u32,
    /// Bounding box width in logical pixels.
    pub width: u32,
    /// Bounding box height in logical pixels.
    pub height: u32,
    /// Count of unmasked structural diff pixels (`> 3/255`) inside this component.
    pub diff_pixels: usize,
    /// Worst single-channel RGB delta observed inside this component.
    pub max_channel_delta: u8,
}

/// Returns `true` when a frame fails the ADR-0012 hard bar and must emit a diagnostic triptych.
#[inline]
#[must_use]
pub fn should_emit_triptych(structural_diff_ratio: f64, missing_ink_boxes: usize) -> bool {
    structural_diff_ratio > MAX_STRUCTURAL_DIFF_RATIO || missing_ink_boxes > 0
}

/// Removes stale PNGs under `triptychs_root` so only currently failing frames remain on disk.
pub fn clear_triptychs_dir(triptychs_root: &Path) -> Result<(), String> {
    if triptychs_root.exists() {
        fs::remove_dir_all(triptychs_root).map_err(|e| {
            format!("failed clearing stale triptychs `{}`: {e}", triptychs_root.display())
        })?;
    }
    fs::create_dir_all(triptychs_root).map_err(|e| {
        format!("failed creating triptychs dir `{}`: {e}", triptychs_root.display())
    })
}

/// Finds the Top-N connected components (8-connected) of unmasked structural diff pixels.
#[must_use]
pub fn extract_top_diff_bboxes(
    diff_mask: &[bool],
    deltas: &[u8],
    width: u32,
    height: u32,
    limit: usize,
) -> Vec<DiffBbox> {
    let w = width as usize;
    let h = height as usize;
    let total = w * h;
    if limit == 0 || diff_mask.len() != total || deltas.len() != total {
        return Vec::new();
    }

    let mut visited = vec![false; total];
    let mut queue = VecDeque::new();
    let mut comps = Vec::new();

    for sy in 0..h {
        for sx in 0..w {
            let start = sy * w + sx;
            if !diff_mask[start] || visited[start] {
                continue;
            }
            visited[start] = true;
            queue.push_back((sx, sy));

            let mut min_x = sx;
            let mut max_x = sx;
            let mut min_y = sy;
            let mut max_y = sy;
            let mut pixels = 0usize;
            let mut max_delta = 0u8;

            while let Some((x, y)) = queue.pop_front() {
                let idx = y * w + x;
                pixels += 1;
                max_delta = max_delta.max(deltas[idx]);
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);

                let ny0 = y.saturating_sub(1);
                let ny1 = (y + 1).min(h - 1);
                let nx0 = x.saturating_sub(1);
                let nx1 = (x + 1).min(w - 1);
                for ny in ny0..=ny1 {
                    let row = ny * w;
                    for nx in nx0..=nx1 {
                        let nidx = row + nx;
                        if diff_mask[nidx] && !visited[nidx] {
                            visited[nidx] = true;
                            queue.push_back((nx, ny));
                        }
                    }
                }
            }

            comps.push(DiffBbox {
                rank: 0,
                x: min_x as u32,
                y: min_y as u32,
                width: (max_x - min_x + 1) as u32,
                height: (max_y - min_y + 1) as u32,
                diff_pixels: pixels,
                max_channel_delta: max_delta,
            });
        }
    }

    comps.sort_by(|a, b| {
        b.diff_pixels
            .cmp(&a.diff_pixels)
            .then_with(|| b.max_channel_delta.cmp(&a.max_channel_delta))
            .then_with(|| a.y.cmp(&b.y))
            .then_with(|| a.x.cmp(&b.x))
    });
    comps.truncate(limit);
    for (i, c) in comps.iter_mut().enumerate() {
        c.rank = i + 1;
    }
    comps
}

/// Removes stale crop triptych PNGs under `triptychs_root/<mode>` while preserving
/// `triptychs_root/fullwindow/` (written by `m21_fullwindow_live_gate`).
pub fn clear_crop_triptychs_dir(triptychs_root: &Path, modes: &[&str]) -> Result<(), String> {
    fs::create_dir_all(triptychs_root).map_err(|e| {
        format!("failed creating triptychs dir `{}`: {e}", triptychs_root.display())
    })?;
    for mode in modes {
        let dir = triptychs_root.join(mode);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|e| {
                format!("failed clearing stale triptychs `{}`: {e}", dir.display())
            })?;
        }
        fs::create_dir_all(&dir)
            .map_err(|e| format!("failed creating triptychs dir `{}`: {e}", dir.display()))?;
    }
    Ok(())
}

/// Renders a 3-up diagnostic triptych:
/// `[Left: VS Code 1.151.1 Golden | Center: rscode Actual | Right: 4× amplified red diff mask + Top-5 red bboxes]`
/// and draws amber 1px outlines around any failed `glyph_checks` boxes (useful for centroid/fg-only failures).
#[must_use]
pub fn render_diagnostic_triptych_with_audit(
    golden: &RgbImage,
    actual: &RgbImage,
    golden_boxes: &[GlyphBox],
    actual_boxes: &[GlyphBox],
    failed_glyph_rects: &[(f64, f64, f64, f64)],
) -> (RgbImage, Vec<DiffBbox>) {
    let (mut img, top_bboxes) =
        render_diagnostic_triptych(golden, actual, golden_boxes, actual_boxes);
    let w = golden.width.max(actual.width);
    let h = golden.height.max(actual.height);
    let rx_off = w * 2 + 8;
    let amber = [0xFF, 0xCC, 0x00];
    for &(gx, gy, gw, gh) in failed_glyph_rects {
        let x0 = gx.floor().max(0.0) as u32;
        let y0 = gy.floor().max(0.0) as u32;
        let x1 = (gx + gw).ceil().min(f64::from(w)).max(0.0) as u32;
        let y1 = (gy + gh).ceil().min(f64::from(h)).max(0.0) as u32;
        if x1 > x0 && y1 > y0 {
            draw_rect_outline(&mut img, rx_off + x0, y0, x1 - x0, y1 - y0, amber);
        }
    }
    (img, top_bboxes)
}

/// Renders a 3-up diagnostic triptych:
/// `[Left: VS Code 1.151.1 Golden | Center: rscode Actual | Right: 4× amplified red diff mask + Top-5 red bboxes]`
/// and returns `(image, top_diff_bboxes)`.
#[must_use]
pub fn render_diagnostic_triptych(
    golden: &RgbImage,
    actual: &RgbImage,
    golden_boxes: &[GlyphBox],
    actual_boxes: &[GlyphBox],
) -> (RgbImage, Vec<DiffBbox>) {
    let w = golden.width.max(actual.width);
    let h = golden.height.max(actual.height);
    let gap = 4u32;
    let out_w = w * 3 + gap * 2;
    let mut out = RgbImage::filled(out_w, h, [0x2A, 0x2B, 0x2C]);

    let g_view = RgbView { width: golden.width, height: golden.height, data: &golden.data };
    let a_view = RgbView { width: actual.width, height: actual.height, data: &actual.data };
    let exclude = if actual_boxes.is_empty() {
        build_tight_ink_exclusion(g_view, a_view, w, h, golden_boxes)
    } else {
        build_two_sided_tight_ink_exclusion(g_view, a_view, w, h, golden_boxes, actual_boxes)
    };

    let wu = w as usize;
    let hu = h as usize;
    let mut diff_mask = vec![false; wu * hu];
    let mut deltas = vec![0u8; wu * hu];
    let rx_off = w * 2 + gap * 2;

    for y in 0..h {
        for x in 0..w {
            let idx = y as usize * wu + x as usize;
            let in_g = x < golden.width && y < golden.height;
            let in_a = x < actual.width && y < actual.height;
            let gp = if in_g { golden.pixel(x, y) } else { [0x10, 0x10, 0x10] };
            let ap = if in_a { actual.pixel(x, y) } else { [0x10, 0x10, 0x10] };
            out.set_pixel(x, y, gp);
            out.set_pixel(w + gap + x, y, ap);

            let d = if in_g && in_a { channel_diff(gp, ap) } else { 255 };
            deltas[idx] = d;
            let is_excl = exclude[idx];

            let right_px = if d > MAX_STRUCTURAL_CHANNEL_DELTA && !is_excl {
                diff_mask[idx] = true;
                let amp = (u16::from(d) * DIFF_AMPLIFICATION).min(255) as u8;
                let base_r = (u16::from(ap[0]) / 3 + u16::from(amp)).min(255) as u8;
                let base_g = (ap[1] / 5).min(48);
                let base_b = (ap[2] / 5).min(48);
                [base_r.max(180), base_g, base_b]
            } else if d > MAX_STRUCTURAL_CHANNEL_DELTA && is_excl {
                [
                    (u16::from(ap[0]) / 3 + 56).min(255) as u8,
                    (u16::from(ap[1]) / 3 + 42).min(255) as u8,
                    ap[2] / 3,
                ]
            } else {
                [ap[0] / 3, ap[1] / 3, ap[2] / 3]
            };
            out.set_pixel(rx_off + x, y, right_px);
        }
    }

    let top_bboxes = extract_top_diff_bboxes(&diff_mask, &deltas, w, h, TOP_DIFF_BBOX_LIMIT);
    let box_red = [0xFF, 0x2D, 0x20];
    for bb in &top_bboxes {
        draw_rect_outline(&mut out, rx_off + bb.x, bb.y, bb.width, bb.height, box_red);
    }

    (out, top_bboxes)
}

/// Computes `top_diff_bboxes` for a crop/frame without allocating the 3-up output image.
#[must_use]
pub fn compute_top_diff_bboxes(
    golden: &RgbImage,
    actual: &RgbImage,
    golden_boxes: &[GlyphBox],
    actual_boxes: &[GlyphBox],
) -> Vec<DiffBbox> {
    let w = golden.width.max(actual.width);
    let h = golden.height.max(actual.height);
    let g_view = RgbView { width: golden.width, height: golden.height, data: &golden.data };
    let a_view = RgbView { width: actual.width, height: actual.height, data: &actual.data };
    let exclude = if actual_boxes.is_empty() {
        build_tight_ink_exclusion(g_view, a_view, w, h, golden_boxes)
    } else {
        build_two_sided_tight_ink_exclusion(g_view, a_view, w, h, golden_boxes, actual_boxes)
    };
    let wu = w as usize;
    let hu = h as usize;
    let mut diff_mask = vec![false; wu * hu];
    let mut deltas = vec![0u8; wu * hu];
    for y in 0..h {
        for x in 0..w {
            let idx = y as usize * wu + x as usize;
            let in_g = x < golden.width && y < golden.height;
            let in_a = x < actual.width && y < actual.height;
            let d = if in_g && in_a {
                channel_diff(golden.pixel(x, y), actual.pixel(x, y))
            } else {
                255
            };
            deltas[idx] = d;
            if d > MAX_STRUCTURAL_CHANNEL_DELTA && !exclude[idx] {
                diff_mask[idx] = true;
            }
        }
    }
    extract_top_diff_bboxes(&diff_mask, &deltas, w, h, TOP_DIFF_BBOX_LIMIT)
}

fn draw_rect_outline(img: &mut RgbImage, x0: u32, y0: u32, w: u32, h: u32, rgb: [u8; 3]) {
    if w == 0 || h == 0 {
        return;
    }
    let x1 = x0.saturating_add(w).saturating_sub(1);
    let y1 = y0.saturating_add(h).saturating_sub(1);
    for x in x0..=x1 {
        img.set_pixel(x, y0, rgb);
        img.set_pixel(x, y1, rgb);
    }
    for y in y0..=y1 {
        img.set_pixel(x0, y, rgb);
        img.set_pixel(x1, y, rgb);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_only_for_failing_frames() {
        assert!(!should_emit_triptych(0.0049, 0));
        assert!(!should_emit_triptych(0.005, 0));
        assert!(should_emit_triptych(0.0051, 0));
        assert!(should_emit_triptych(0.001, 1));
    }

    #[test]
    fn extracts_top_5_connected_components_sorted_desc() {
        let (w, h) = (80u32, 40u32);
        let mut mask = vec![false; (w * h) as usize];
        let mut deltas = vec![0u8; (w * h) as usize];
        let paint = |m: &mut [bool], d: &mut [u8], x0: u32, y0: u32, bw: u32, bh: u32, val: u8| {
            for y in y0..y0 + bh {
                for x in x0..x0 + bw {
                    let i = (y * w + x) as usize;
                    m[i] = true;
                    d[i] = val;
                }
            }
        };
        // 6 disjoint regions with distinct areas
        paint(&mut mask, &mut deltas, 2, 2, 10, 10, 40);  // 100 px
        paint(&mut mask, &mut deltas, 20, 2, 5, 5, 20);   // 25 px
        paint(&mut mask, &mut deltas, 30, 2, 8, 8, 50);   // 64 px
        paint(&mut mask, &mut deltas, 45, 2, 3, 3, 15);   // 9 px
        paint(&mut mask, &mut deltas, 55, 2, 6, 4, 30);   // 24 px
        paint(&mut mask, &mut deltas, 65, 2, 1, 1, 10);   // 1 px (dropped beyond top 5)

        let top = extract_top_diff_bboxes(&mask, &deltas, w, h, TOP_DIFF_BBOX_LIMIT);
        assert_eq!(top.len(), 5);
        assert_eq!(top[0].diff_pixels, 100);
        assert_eq!(top[0].rank, 1);
        assert_eq!(top[1].diff_pixels, 64);
        assert_eq!(top[4].diff_pixels, 9);
    }

    #[test]
    fn renders_3up_triptych_with_amplified_red_mask_and_bbox() {
        let g = RgbImage::filled(60, 40, [0x19, 0x1A, 0x1B]);
        let mut a = RgbImage::filled(60, 40, [0x19, 0x1A, 0x1B]);
        for y in 10..20 {
            for x in 15..30 {
                a.set_pixel(x, y, [0x21, 0x1A, 0x1B]); // delta = 8 (>3)
            }
        }
        let (img, bbs) = render_diagnostic_triptych(&g, &a, &[], &[]);
        assert_eq!(img.width, 60 * 3 + 8);
        assert_eq!(img.height, 40);
        assert_eq!(bbs.len(), 1);
        assert_eq!((bbs[0].x, bbs[0].y, bbs[0].width, bbs[0].height), (15, 10, 15, 10));
        let border_px = img.pixel(128 + 15, 10);
        assert_eq!(border_px, [0xFF, 0x2D, 0x20]);
    }
}
