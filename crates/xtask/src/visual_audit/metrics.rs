//! Two-sided structural `layout_ssim`, dominant background swatch delta, and triptych renderer.

use super::png_codec::RgbImage;

/// Quantitative comparison metrics between a golden Electron crop and an `rscode` crop.
#[derive(Clone, Copy, Debug)]
pub struct CropAuditMetrics {
    /// Structural layout similarity over `8x8` luminance tiles after suppressing isolated
    /// glyph-stroke subpixel gradients (`0.0..=1.0`, pass threshold `>= 0.96`).
    pub layout_ssim: f64,
    /// Maximum single-channel delta between dominant (median) background RGB of both crops.
    pub bg_delta_max_channel: u8,
    /// Dominant background RGB of the golden crop.
    pub golden_bg_rgb: [u8; 3],
    /// Dominant background RGB of the `rscode` crop.
    pub rscode_bg_rgb: [u8; 3],
    /// Fraction of pixels whose max channel delta exceeds `12` (`0.0..=1.0`).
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

    let g_lum = luminance_map(golden, w, h);
    let a_lum = luminance_map(actual, w, h);

    // Morphological stroke suppression: attenuate high-frequency single-pixel glyph strokes
    // (3x3 median filter) so cross-OS subpixel font hinting noise disappears while boxes,
    // borders, fills, dark holes, hover rectangles, and icon-slot envelopes stay intact.
    let g_smooth = median_3x3(&g_lum, w as usize, h as usize);
    let a_smooth = median_3x3(&a_lum, w as usize, h as usize);

    let layout_ssim = tile_ssim(&g_smooth, &a_smooth, w as usize, h as usize);
    let golden_bg_rgb = dominant_bg_rgb(golden, w, h);
    let rscode_bg_rgb = dominant_bg_rgb(actual, w, h);
    let bg_delta_max_channel = (0..3)
        .map(|c| golden_bg_rgb[c].abs_diff(rscode_bg_rgb[c]))
        .max()
        .unwrap_or(0);

    let mut diff_px = 0usize;
    let total_px = w as usize * h as usize;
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
                // Blend bright red proportional to pixel delta over dimmed actual image.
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

fn median_3x3(src: &[f64], w: usize, h: usize) -> Vec<f64> {
    if w < 3 || h < 3 {
        return src.to_vec();
    }
    let mut dst = src.to_vec();
    let mut win = [0.0f64; 9];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let mut k = 0;
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    let yy = (y as isize + dy) as usize;
                    let xx = (x as isize + dx) as usize;
                    win[k] = src[yy * w + xx];
                    k += 1;
                }
            }
            win.sort_by(f64::total_cmp);
            dst[y * w + x] = win[4];
        }
    }
    dst
}

fn tile_ssim(g: &[f64], a: &[f64], w: usize, h: usize) -> f64 {
    const TILE: usize = 8;
    const C1: f64 = 6.5025; // (0.01 * 255)^2
    const C2: f64 = 58.5225; // (0.03 * 255)^2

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

/// Computes the dominant surface background RGB via quantized histogram mode (robust to text/icons).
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
