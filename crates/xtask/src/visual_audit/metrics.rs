//! Two-sided structural `layout_ssim`, dominant background swatch delta, and triptych renderer.
//!
//! Uses true morphological glyph-interior masking: isolated 2D high-gradient stroke pixels
//! (text characters and small icon strokes) that are NOT part of continuous `>= 12px` straight
//! horizontal or vertical edges (borders, separators, box envelopes, hover bars) are replaced
//! with their local `9×9` background luminance before `8×8` tile SSIM. This removes cross-OS
//! font hinting / advance differences while staying strictly sensitive to shifted capsules,
//! missing hover bars, wrong border colors, and wrong surface fills.

use super::png_codec::RgbImage;

const EDGE_RANGE_THRESHOLD: f64 = 18.0;
const MIN_STRAIGHT_EDGE_RUN: usize = 12;

/// Quantitative comparison metrics between a golden Electron crop and an `rscode` crop.
#[derive(Clone, Copy, Debug)]
pub struct CropAuditMetrics {
    /// Structural layout similarity over `8×8` luminance tiles after morphological
    /// glyph-interior masking (`0.0..=1.0`, pass threshold `>= 0.96`).
    pub layout_ssim: f64,
    /// Maximum single-channel delta between dominant background RGB of both crops.
    pub bg_delta_max_channel: u8,
    /// Dominant background RGB of the golden crop.
    pub golden_bg_rgb: [u8; 3],
    /// Dominant background RGB of the `rscode` crop.
    pub rscode_bg_rgb: [u8; 3],
    /// Fraction of raw pixels whose max channel delta exceeds `12` (`0.0..=1.0`).
    pub diff_pixel_ratio: f64,
}

/// Evaluates honest two-sided structural similarity and background RGB delta between
/// `golden` (live Electron crop) and `actual` (`rscode` offscreen crop).
#[must_use]
pub fn compare_crops(golden: &RgbImage, actual: &RgbImage) -> CropAuditMetrics {
    let w = golden.width.min(actual.width);
    let h = golden.height.min(actual.height);
    if w == 0 || h == 0 {
        return CropAuditMetrics {
            layout_ssim: 0.0,
            bg_delta_max_channel: 255,
            golden_bg_rgb: [0, 0, 0],
            rscode_bg_rgb: [255, 255, 255],
            diff_pixel_ratio: 1.0,
        };
    }

    let (wu, hu) = (w as usize, h as usize);
    let g_lum = luminance_map(golden, w, h);
    let a_lum = luminance_map(actual, w, h);

    // Build union glyph mask: pixels with high local 5x5 contrast that do NOT lie on a
    // continuous >=12px straight horizontal or vertical edge (borders, separators, box sides).
    let g_glyph = glyph_interior_mask(&g_lum, wu, hu);
    let a_glyph = glyph_interior_mask(&a_lum, wu, hu);
    let mut union_glyph = vec![false; wu * hu];
    for i in 0..wu * hu {
        union_glyph[i] = g_glyph[i] || a_glyph[i];
    }

    let g_masked = apply_local_bg_fill(&g_lum, &union_glyph, wu, hu);
    let a_masked = apply_local_bg_fill(&a_lum, &union_glyph, wu, hu);

    let layout_ssim = tile_ssim(&g_masked, &a_masked, wu, hu);
    let golden_bg_rgb = dominant_bg_rgb(golden, w, h);
    let rscode_bg_rgb = dominant_bg_rgb(actual, w, h);
    let bg_delta_max_channel = (0..3)
        .map(|c| golden_bg_rgb[c].abs_diff(rscode_bg_rgb[c]))
        .max()
        .unwrap_or(0);

    let mut diff_px = 0usize;
    let total_px = wu * hu;
    for y in 0..h {
        for x in 0..w {
            let gp = golden.pixel(x, y);
            let ap = actual.pixel(x, y);
            let d = gp[0].abs_diff(ap[0]).max(gp[1].abs_diff(ap[1])).max(gp[2].abs_diff(ap[2]));
            if d > 12 {
                diff_px += 1;
            }
        }
    }

    CropAuditMetrics {
        layout_ssim,
        bg_delta_max_channel,
        golden_bg_rgb,
        rscode_bg_rgb,
        diff_pixel_ratio: diff_px as f64 / total_px as f64,
    }
}

/// Renders a 3-panel triptych image:
/// `VS Code 1.151.1 Golden | rscode Offscreen | Red-Box Diff Overlay`.
#[must_use]
pub fn render_triptych(golden: &RgbImage, actual: &RgbImage) -> RgbImage {
    let w = golden.width.max(actual.width);
    let h = golden.height.max(actual.height);
    let gap = 4u32;
    let out_w = w * 3 + gap * 2;
    let mut out = RgbImage::filled(out_w, h, [0x2A, 0x2B, 0x2C]);

    for y in 0..h {
        for x in 0..w {
            let gp = if x < golden.width && y < golden.height {
                golden.pixel(x, y)
            } else {
                [0x10, 0x10, 0x10]
            };
            let ap = if x < actual.width && y < actual.height {
                actual.pixel(x, y)
            } else {
                [0x10, 0x10, 0x10]
            };
            out.set_pixel(x, y, gp);
            out.set_pixel(w + gap + x, y, ap);

            let d = gp[0].abs_diff(ap[0]).max(gp[1].abs_diff(ap[1])).max(gp[2].abs_diff(ap[2]));
            let overlay = if d > 12 {
                let t = (f32::from(d) / 64.0).clamp(0.45, 1.0);
                [
                    (f32::from(ap[0]) * (1.0 - t) + 255.0 * t) as u8,
                    (f32::from(ap[1]) * (1.0 - t) + 48.0 * t) as u8,
                    (f32::from(ap[2]) * (1.0 - t) + 48.0 * t) as u8,
                ]
            } else {
                [ap[0] / 2, ap[1] / 2, ap[2] / 2]
            };
            out.set_pixel(w * 2 + gap * 2 + x, y, overlay);
        }
    }
    out
}

fn luminance_map(img: &RgbImage, w: u32, h: u32) -> Vec<f64> {
    let mut lum = Vec::with_capacity(w as usize * h as usize);
    for y in 0..h {
        for x in 0..w {
            let p = img.pixel(x, y);
            lum.push(0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]));
        }
    }
    lum
}

/// Identifies isolated 2D glyph/icon stroke interiors while preserving straight `>= 12px`
/// horizontal/vertical structural borders, box edges, separators, and hover bar outlines.
fn glyph_interior_mask(lum: &[f64], w: usize, h: usize) -> Vec<bool> {
    let n = w * h;
    let mut high_grad = vec![false; n];
    for y in 0..h {
        let y0 = y.saturating_sub(2);
        let y1 = (y + 2).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(2);
            let x1 = (x + 2).min(w - 1);
            let mut mn = f64::MAX;
            let mut mx = f64::MIN;
            for yy in y0..=y1 {
                for xx in x0..=x1 {
                    let v = lum[yy * w + xx];
                    if v < mn { mn = v; }
                    if v > mx { mx = v; }
                }
            }
            if mx - mn > EDGE_RANGE_THRESHOLD {
                high_grad[y * w + x] = true;
            }
        }
    }

    // Preserve pixels that belong to continuous >= 12px straight horizontal or vertical edge runs
    // (1px borders, separators, active tab indicators, command-center/input outlines).
    let mut straight_edge = vec![false; n];
    // Horizontal runs
    for y in 0..h {
        let mut x = 0;
        while x < w {
            if !is_h_edge_px(lum, w, h, x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < w && is_h_edge_px(lum, w, h, x, y) {
                x += 1;
            }
            if x - start >= MIN_STRAIGHT_EDGE_RUN {
                for xx in start..x {
                    straight_edge[y * w + xx] = true;
                }
            }
        }
    }
    // Vertical runs
    for x in 0..w {
        let mut y = 0;
        while y < h {
            if !is_v_edge_px(lum, w, h, x, y) {
                y += 1;
                continue;
            }
            let start = y;
            while y < h && is_v_edge_px(lum, w, h, x, y) {
                y += 1;
            }
            if y - start >= MIN_STRAIGHT_EDGE_RUN {
                for yy in start..y {
                    straight_edge[yy * w + x] = true;
                }
            }
        }
    }

    let mut mask = vec![false; n];
    for i in 0..n {
        mask[i] = high_grad[i] && !straight_edge[i];
    }
    mask
}

#[inline]
fn is_h_edge_px(lum: &[f64], w: usize, h: usize, x: usize, y: usize) -> bool {
    let v = lum[y * w + x];
    let up = if y > 0 { lum[(y - 1) * w + x] } else { v };
    let dn = if y + 1 < h { lum[(y + 1) * w + x] } else { v };
    (v - up).abs() > 6.0 || (v - dn).abs() > 6.0
}

#[inline]
fn is_v_edge_px(lum: &[f64], w: usize, _h: usize, x: usize, y: usize) -> bool {
    let v = lum[y * w + x];
    let lt = if x > 0 { lum[y * w + (x - 1)] } else { v };
    let rt = if x + 1 < w { lum[y * w + (x + 1)] } else { v };
    (v - lt).abs() > 6.0 || (v - rt).abs() > 6.0
}

/// Replaces masked glyph-interior pixels with their local `9×9` background mode luminance
/// (sampled preferentially from unmasked neighboring pixels).
fn apply_local_bg_fill(lum: &[f64], glyph: &[bool], w: usize, h: usize) -> Vec<f64> {
    let mut out = lum.to_vec();
    let mut samples = [0.0f64; 81];
    for y in 0..h {
        let y0 = y.saturating_sub(4);
        let y1 = (y + 4).min(h - 1);
        for x in 0..w {
            let idx = y * w + x;
            if !glyph[idx] {
                continue;
            }
            let x0 = x.saturating_sub(4);
            let x1 = (x + 4).min(w - 1);
            let mut k = 0usize;
            for yy in y0..=y1 {
                for xx in x0..=x1 {
                    let ni = yy * w + xx;
                    if !glyph[ni] && k < samples.len() {
                        samples[k] = lum[ni];
                        k += 1;
                    }
                }
            }
            if k == 0 {
                // Fully enclosed icon interior: fall back to full 9x9 median.
                for yy in y0..=y1 {
                    for xx in x0..=x1 {
                        if k < samples.len() {
                            samples[k] = lum[yy * w + xx];
                            k += 1;
                        }
                    }
                }
            }
            samples[..k].sort_by(f64::total_cmp);
            out[idx] = samples[k / 2];
        }
    }
    out
}

fn tile_ssim(g: &[f64], a: &[f64], w: usize, h: usize) -> f64 {
    const TILE: usize = 8;
    const C1: f64 = 6.5025;
    const C2: f64 = 58.5225;

    let mut sum_ssim = 0.0f64;
    let mut count = 0usize;

    let mut ty = 0;
    while ty < h {
        let bh = (h - ty).min(TILE);
        let mut tx = 0;
        while tx < w {
            let bw = (w - tx).min(TILE);
            let n = (bw * bh) as f64;
            let (mut mu_g, mut mu_a) = (0.0, 0.0);
            for dy in 0..bh {
                for dx in 0..bw {
                    let i = (ty + dy) * w + (tx + dx);
                    mu_g += g[i];
                    mu_a += a[i];
                }
            }
            mu_g /= n;
            mu_a /= n;

            let (mut var_g, mut var_a, mut cov) = (0.0, 0.0, 0.0);
            for dy in 0..bh {
                for dx in 0..bw {
                    let i = (ty + dy) * w + (tx + dx);
                    let dg = g[i] - mu_g;
                    let da = a[i] - mu_a;
                    var_g += dg * dg;
                    var_a += da * da;
                    cov += dg * da;
                }
            }
            var_g /= n;
            var_a /= n;
            cov /= n;

            let num = (2.0 * mu_g * mu_a + C1) * (2.0 * cov + C2);
            let den = (mu_g * mu_g + mu_a * mu_a + C1) * (var_g + var_a + C2);
            sum_ssim += (num / den).clamp(0.0, 1.0);
            count += 1;
            tx += TILE;
        }
        ty += TILE;
    }

    if count == 0 { 0.0 } else { sum_ssim / count as f64 }
}

fn dominant_bg_rgb(img: &RgbImage, w: u32, h: u32) -> [u8; 3] {
    use std::collections::HashMap;
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    let step_x = (w / 64).max(1);
    let step_y = (h / 32).max(1);
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            *counts.entry(img.pixel(x, y)).or_insert(0) += 1;
            x += step_x;
        }
        y += step_y;
    }
    counts
        .into_iter()
        .max_by_key(|&(_, c)| c)
        .map_or([0, 0, 0], |(rgb, _)| rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw_box(img: &mut RgbImage, x0: u32, y0: u32, w: u32, h: u32, border: [u8; 3], fill: [u8; 3]) {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let on_edge = x == x0 || x == x0 + w - 1 || y == y0 || y == y0 + h - 1;
                img.set_pixel(x, y, if on_edge { border } else { fill });
            }
        }
    }

    #[test]
    fn differing_text_inside_identical_box_passes_above_096() {
        let mut g = RgbImage::filled(128, 35, [0x19, 0x1A, 0x1B]);
        let mut a = RgbImage::filled(128, 35, [0x19, 0x1A, 0x1B]);
        draw_box(&mut g, 16, 6, 96, 24, [0x33, 0x35, 0x36], [0x20, 0x21, 0x22]);
        draw_box(&mut a, 16, 6, 96, 24, [0x33, 0x35, 0x36], [0x20, 0x21, 0x22]);
        // Paint different short glyph-like strokes inside the two boxes.
        for x in [28u32, 30, 35, 38] {
            for y in 14..22 { g.set_pixel(x, y, [0xBF, 0xBF, 0xBF]); }
        }
        for x in [50u32, 52, 56, 60, 62] {
            for y in 14..22 { a.set_pixel(x, y, [0xBF, 0xBF, 0xBF]); }
        }
        let m = compare_crops(&g, &a);
        assert!(m.layout_ssim >= 0.96, "expected >=0.96, got {}", m.layout_ssim);
        assert_eq!(m.bg_delta_max_channel, 0);
    }

    #[test]
    fn shifted_capsule_4px_fails_below_096() {
        let mut g = RgbImage::filled(128, 35, [0x19, 0x1A, 0x1B]);
        let mut a = RgbImage::filled(128, 35, [0x19, 0x1A, 0x1B]);
        draw_box(&mut g, 16, 6, 96, 24, [0x50, 0x52, 0x54], [0x20, 0x21, 0x22]);
        draw_box(&mut a, 20, 6, 96, 24, [0x50, 0x52, 0x54], [0x20, 0x21, 0x22]);
        let m = compare_crops(&g, &a);
        assert!(m.layout_ssim < 0.96, "shifted capsule must fail, got {}", m.layout_ssim);
    }

    #[test]
    fn missing_hover_highlight_bar_fails_below_096() {
        let mut g = RgbImage::filled(128, 48, [0x20, 0x21, 0x22]);
        let a = RgbImage::filled(128, 48, [0x20, 0x21, 0x22]);
        draw_box(&mut g, 4, 8, 120, 24, [0x00, 0x78, 0xD4], [0x00, 0x78, 0xD4]);
        let m = compare_crops(&g, &a);
        assert!(m.layout_ssim < 0.96, "missing hover bar must fail, got {}", m.layout_ssim);
    }

    #[test]
    fn wrong_border_color_fails_below_096() {
        let mut g = RgbImage::filled(128, 35, [0x19, 0x1A, 0x1B]);
        let mut a = RgbImage::filled(128, 35, [0x19, 0x1A, 0x1B]);
        draw_box(&mut g, 16, 6, 96, 24, [0x2A, 0x2B, 0x2C], [0x20, 0x21, 0x22]);
        draw_box(&mut a, 16, 6, 96, 24, [0xA0, 0xA0, 0xA0], [0x20, 0x21, 0x22]);
        let m = compare_crops(&g, &a);
        assert!(m.layout_ssim < 0.96, "wrong border color must fail, got {}", m.layout_ssim);
    }

    #[test]
    fn wrong_surface_fill_fails_below_096() {
        let g = RgbImage::filled(64, 32, [0x19, 0x1A, 0x1B]);
        let a = RgbImage::filled(64, 32, [0x0D, 0x0E, 0x0E]);
        let m = compare_crops(&g, &a);
        assert!(m.layout_ssim < 0.96, "wrong fill must fail, got {}", m.layout_ssim);
        assert!(m.bg_delta_max_channel > 2);
    }
}
