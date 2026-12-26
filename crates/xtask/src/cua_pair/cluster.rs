//! Retina `2.0x -> 1.0x` normalization, morphological dilation, connected-component
//! diff clustering, and 3-panel triptych PNG slicer (`ADR-0011` Decision A).

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::visual_audit::dual_audit::{
    MAX_STRUCTURAL_CHANNEL_DELTA, RgbView, build_tight_ink_exclusion, channel_diff,
};
use crate::visual_audit::pixel_check::{FULL_WINDOW_HEIGHT, FULL_WINDOW_WIDTH};
use crate::visual_audit::png_codec::RgbImage;

use super::dom_map::{ClusterRect, DomSelectorHint, RefDomBoxIndex};

/// Default dilation radius in logical pixels when grouping adjacent mismatch pixels.
pub const DEFAULT_DILATION_RADIUS: usize = 3;
/// Default minimum actual mismatch pixel count required to emit a cluster.
pub const DEFAULT_MIN_CLUSTER_PIXELS: usize = 6;
/// Context margin added around each cluster bounding box in the 3-panel triptych PNG.
pub const DEFAULT_TRIPTYCH_PAD: u32 = 12;
/// Maximum clusters emitted per frame.
pub const DEFAULT_MAX_CLUSTERS_PER_FRAME: usize = 24;

/// Summary of one clustered visual difference region.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiffClusterRecord {
    /// 1-based rank sorted descending by `mismatch_pixels`.
    pub rank: usize,
    /// Tight bounding box of actual mismatch pixels in `1280×800` logical space.
    pub bbox: ClusterRect,
    /// Number of structural mismatch pixels (`> 3/255`) inside this cluster.
    pub mismatch_pixels: usize,
    /// Total pixels inside `bbox`.
    pub bbox_area: usize,
    /// Maximum single-channel RGB delta observed inside this cluster.
    pub max_channel_delta: u8,
    /// Dominant RGB hex color in VS Code inside `bbox`.
    pub vscode_dominant_bg: String,
    /// Dominant RGB hex color in rscode inside `bbox`.
    pub rscode_dominant_bg: String,
    /// Spatial DOM selector + `$VSCODE_SRC` CSS hints from `ref-dom-boxes.json`.
    pub dom_hints: Vec<DomSelectorHint>,
    /// Relative or absolute path to the generated 3-panel triptych PNG.
    pub triptych_png: String,
}

/// Normalizes a captured window image to exact `target_w × target_h` sRGB RGB8.
///
/// - When `img` is an exact integer multiple of `(target_w, target_h)` (e.g. macOS Retina
///   `2560×1600` -> `1280×800`), applies a clean box filter (`2×2` average).
/// - When dimensions differ slightly due to window-manager chrome/constraints, applies bilinear
///   resampling if scaled near `backing_scale`, or top-left crop/black-pad otherwise.
#[must_use]
pub fn normalize_to_logical(
    img: &RgbImage,
    target_w: u32,
    target_h: u32,
    reported_scale: f64,
) -> RgbImage {
    if img.width == target_w && img.height == target_h {
        return img.clone();
    }
    if target_w == 0 || target_h == 0 || img.width == 0 || img.height == 0 {
        return RgbImage::filled(target_w.max(1), target_h.max(1), [0, 0, 0]);
    }
    // Exact integer Retina downscale (e.g. 2x 2560x1600 -> 1280x800).
    if img.width.is_multiple_of(target_w) && img.height.is_multiple_of(target_h) {
        let sx = img.width / target_w;
        let sy = img.height / target_h;
        if sx == sy && sx >= 2 {
            return downsample_box(img, target_w, target_h, sx);
        }
    }
    // Near-2x (or non-1x) scale mismatch: resample proportionally using area/box averaging.
    let expected_w = (f64::from(target_w) * reported_scale).round() as u32;
    let expected_h = (f64::from(target_h) * reported_scale).round() as u32;
    let matches_scaled = (reported_scale - 1.0).abs() > 0.1
        && img.width.abs_diff(expected_w) <= 8
        && img.height.abs_diff(expected_h) <= 8;
    if matches_scaled {
        return resize_area_average(img, target_w, target_h);
    }

    // If Retina 2x screenshot is slightly different from target*2, first halve with 2x2 box filter.
    let working = if reported_scale >= 1.8 && img.width >= target_w + 16 && img.height >= target_h + 16 {
        let hw = img.width / 2;
        let hh = img.height / 2;
        downsample_box(img, hw, hh, 2)
    } else {
        img.clone()
    };

    if working.width == target_w && working.height == target_h {
        return working;
    }

    // Crop/pad top-left to preserve exact 1px layout coordinates without distorting aspect ratio.
    let mut out = RgbImage::filled(target_w, target_h, [0, 0, 0]);
    let copy_w = working.width.min(target_w);
    let copy_h = working.height.min(target_h);
    for y in 0..copy_h {
        for x in 0..copy_w {
            out.set_pixel(x, y, working.pixel(x, y));
        }
    }
    out
}

fn downsample_box(img: &RgbImage, target_w: u32, target_h: u32, factor: u32) -> RgbImage {
    let mut out = RgbImage::filled(target_w, target_h, [0, 0, 0]);
    let count = factor * factor;
    let half = count / 2;
    for y in 0..target_h {
        let sy0 = y * factor;
        for x in 0..target_w {
            let sx0 = x * factor;
            let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
            for dy in 0..factor {
                for dx in 0..factor {
                    let p = img.pixel(sx0 + dx, sy0 + dy);
                    r += u32::from(p[0]);
                    g += u32::from(p[1]);
                    b += u32::from(p[2]);
                }
            }
            out.set_pixel(
                x,
                y,
                [
                    ((r + half) / count) as u8,
                    ((g + half) / count) as u8,
                    ((b + half) / count) as u8,
                ],
            );
        }
    }
    out
}

fn resize_area_average(img: &RgbImage, target_w: u32, target_h: u32) -> RgbImage {
    let mut out = RgbImage::filled(target_w, target_h, [0, 0, 0]);
    let scale_x = f64::from(img.width) / f64::from(target_w);
    let scale_y = f64::from(img.height) / f64::from(target_h);
    for y in 0..target_h {
        let y0 = (f64::from(y) * scale_y).floor() as u32;
        let y1 = ((f64::from(y + 1) * scale_y).ceil() as u32)
            .max(y0 + 1)
            .min(img.height);
        for x in 0..target_w {
            let x0 = (f64::from(x) * scale_x).floor() as u32;
            let x1 = ((f64::from(x + 1) * scale_x).ceil() as u32)
                .max(x0 + 1)
                .min(img.width);
            let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let p = img.pixel(sx, sy);
                    r += u32::from(p[0]);
                    g += u32::from(p[1]);
                    b += u32::from(p[2]);
                    n += 1;
                }
            }
            if n > 0 {
                let half = n / 2;
                out.set_pixel(
                    x,
                    y,
                    [
                        ((r + half) / n) as u8,
                        ((g + half) / n) as u8,
                        ((b + half) / n) as u8,
                    ],
                );
            }
        }
    }
    out
}

/// Applies separable square morphological dilation with radius `radius` on a binary mask.
#[must_use]
pub fn dilate_mask(mask: &[bool], width: usize, height: usize, radius: usize) -> Vec<bool> {
    if radius == 0 || width == 0 || height == 0 {
        return mask.to_vec();
    }
    let mut horiz = vec![false; width * height];
    for y in 0..height {
        let row = y * width;
        let mut run = 0usize;
        let init_end = radius.min(width - 1);
        for x in 0..=init_end {
            if mask[row + x] {
                run += 1;
            }
        }
        for x in 0..width {
            horiz[row + x] = run > 0;
            if x >= radius && mask[row + x - radius] {
                run -= 1;
            }
            let next = x + radius + 1;
            if next < width && mask[row + next] {
                run += 1;
            }
        }
    }
    let mut out = vec![false; width * height];
    for x in 0..width {
        let mut run = 0usize;
        let init_end = radius.min(height - 1);
        for y in 0..=init_end {
            if horiz[y * width + x] {
                run += 1;
            }
        }
        for y in 0..height {
            out[y * width + x] = run > 0;
            if y >= radius && horiz[(y - radius) * width + x] {
                run -= 1;
            }
            let next = y + radius + 1;
            if next < height && horiz[next * width + x] {
                run += 1;
            }
        }
    }
    out
}

/// Extracted raw connected-component cluster before DOM mapping and PNG writing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawDiffCluster {
    /// Tight bounding box of actual mismatch pixels inside this cluster.
    pub bbox: ClusterRect,
    /// Actual (undilated) structural mismatch pixel count inside the component.
    pub mismatch_pixels: usize,
    /// Maximum single-channel RGB delta observed.
    pub max_channel_delta: u8,
}

/// Computes structural mismatch mask (`channel_diff > 3/255` outside tight glyph ink exclusion).
#[must_use]
pub fn compute_structural_mismatch_mask(
    vscode: &RgbImage,
    rscode: &RgbImage,
    glyph_boxes: &[crate::visual_audit::dual_audit::GlyphBox],
) -> (Vec<bool>, Vec<u8>) {
    let w = vscode.width.min(rscode.width);
    let h = vscode.height.min(rscode.height);
    let v_view = RgbView { width: vscode.width, height: vscode.height, data: &vscode.data };
    let r_view = RgbView { width: rscode.width, height: rscode.height, data: &rscode.data };
    let exclude = if glyph_boxes.is_empty() {
        vec![false; (w * h) as usize]
    } else {
        build_tight_ink_exclusion(v_view, r_view, w, h, glyph_boxes)
    };
    let wu = w as usize;
    let mut mismatch = vec![false; wu * h as usize];
    let mut deltas = vec![0u8; wu * h as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = y as usize * wu + x as usize;
            let d = channel_diff(vscode.pixel(x, y), rscode.pixel(x, y));
            deltas[idx] = d;
            if d > MAX_STRUCTURAL_CHANNEL_DELTA && !exclude[idx] {
                mismatch[idx] = true;
            }
        }
    }
    (mismatch, deltas)
}

/// Runs morphological dilation + 8-connected component clustering, returning clusters sorted
/// descending by actual mismatch pixel count.
#[must_use]
pub fn cluster_mismatch_mask(
    mismatch: &[bool],
    deltas: &[u8],
    width: u32,
    height: u32,
    dilation_radius: usize,
    min_pixels: usize,
) -> Vec<RawDiffCluster> {
    let (wu, hu) = (width as usize, height as usize);
    let dilated = dilate_mask(mismatch, wu, hu, dilation_radius);
    let mut visited = vec![false; wu * hu];
    let mut queue = VecDeque::new();
    let mut clusters = Vec::new();

    for sy in 0..hu {
        for sx in 0..wu {
            let start = sy * wu + sx;
            if !dilated[start] || visited[start] {
                continue;
            }
            visited[start] = true;
            queue.push_back((sx, sy));
            let mut min_x = usize::MAX;
            let mut min_y = usize::MAX;
            let mut max_x = 0usize;
            let mut max_y = 0usize;
            let mut count = 0usize;
            let mut max_d = 0u8;

            while let Some((cx, cy)) = queue.pop_front() {
                let idx = cy * wu + cx;
                if mismatch[idx] {
                    count += 1;
                    min_x = min_x.min(cx);
                    min_y = min_y.min(cy);
                    max_x = max_x.max(cx);
                    max_y = max_y.max(cy);
                    max_d = max_d.max(deltas[idx]);
                }
                let y0 = cy.saturating_sub(1);
                let y1 = (cy + 1).min(hu - 1);
                let x0 = cx.saturating_sub(1);
                let x1 = (cx + 1).min(wu - 1);
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        let nidx = ny * wu + nx;
                        if dilated[nidx] && !visited[nidx] {
                            visited[nidx] = true;
                            queue.push_back((nx, ny));
                        }
                    }
                }
            }

            if count >= min_pixels && min_x <= max_x && min_y <= max_y {
                clusters.push(RawDiffCluster {
                    bbox: ClusterRect {
                        x: min_x as u32,
                        y: min_y as u32,
                        width: (max_x - min_x + 1) as u32,
                        height: (max_y - min_y + 1) as u32,
                    },
                    mismatch_pixels: count,
                    max_channel_delta: max_d,
                });
            }
        }
    }

    clusters.sort_by(|a, b| {
        b.mismatch_pixels
            .cmp(&a.mismatch_pixels)
            .then_with(|| a.bbox.y.cmp(&b.bbox.y))
            .then_with(|| a.bbox.x.cmp(&b.bbox.x))
    });
    clusters
}

/// Renders a 3-panel triptych PNG for `bbox`:
/// Left = VS Code actual, Middle = rscode actual, Right = red/amber mismatch heatmap.
#[must_use]
pub fn render_cluster_triptych(
    vscode: &RgbImage,
    rscode: &RgbImage,
    bbox: ClusterRect,
    pad: u32,
) -> RgbImage {
    let max_w = vscode.width.min(rscode.width);
    let max_h = vscode.height.min(rscode.height);
    let x0 = bbox.x.saturating_sub(pad);
    let y0 = bbox.y.saturating_sub(pad);
    let x1 = (bbox.x + bbox.width + pad).min(max_w);
    let y1 = (bbox.y + bbox.height + pad).min(max_h);
    let cw = x1.saturating_sub(x0).max(1);
    let ch = y1.saturating_sub(y0).max(1);
    let sep = 2u32;
    let mut out = RgbImage::filled(cw * 3 + sep * 2, ch, [0x44, 0x44, 0x44]);

    for ly in 0..ch {
        let sy = (y0 + ly).min(max_h.saturating_sub(1));
        for lx in 0..cw {
            let sx = (x0 + lx).min(max_w.saturating_sub(1));
            let vp = vscode.pixel(sx, sy);
            let rp = rscode.pixel(sx, sy);
            out.set_pixel(lx, ly, vp);
            out.set_pixel(cw + sep + lx, ly, rp);

            let d = channel_diff(vp, rp);
            let on_bbox_border = (sx == bbox.x || sx + 1 == bbox.x + bbox.width)
                && sy >= bbox.y
                && sy < bbox.y + bbox.height
                || (sy == bbox.y || sy + 1 == bbox.y + bbox.height)
                    && sx >= bbox.x
                    && sx < bbox.x + bbox.width;
            let hm = if on_bbox_border {
                [0x00, 0xE5, 0xFF]
            } else if d > MAX_STRUCTURAL_CHANNEL_DELTA * 4 {
                let t = (f32::from(d) / 48.0).clamp(0.65, 1.0);
                [
                    (f32::from(rp[0]) * (1.0 - t) + 255.0 * t) as u8,
                    (f32::from(rp[1]) * (1.0 - t) + 36.0 * t) as u8,
                    (f32::from(rp[2]) * (1.0 - t) + 36.0 * t) as u8,
                ]
            } else if d > MAX_STRUCTURAL_CHANNEL_DELTA {
                // Minor mismatch (> 3/255): amber
                [245, 176, 40]
            } else {
                [
                    ((u16::from(rp[0]) * 2) / 5) as u8,
                    ((u16::from(rp[1]) * 2) / 5) as u8,
                    ((u16::from(rp[2]) * 2) / 5) as u8,
                ]
            };
            out.set_pixel((cw + sep) * 2 + lx, ly, hm);
        }
    }
    out
}

/// Computes the dominant RGB hex color inside `bbox`.
#[must_use]
pub fn dominant_rgb_hex(img: &RgbImage, bbox: ClusterRect) -> String {
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    let x1 = (bbox.x + bbox.width).min(img.width);
    let y1 = (bbox.y + bbox.height).min(img.height);
    let step_x = ((x1.saturating_sub(bbox.x)) / 32).max(1);
    let step_y = ((y1.saturating_sub(bbox.y)) / 32).max(1);
    let mut y = bbox.y;
    while y < y1 {
        let mut x = bbox.x;
        while x < x1 {
            *counts.entry(img.pixel(x, y)).or_insert(0) += 1;
            x += step_x;
        }
        y += step_y;
    }
    let rgb = counts
        .into_iter()
        .max_by_key(|&(_, c)| c)
        .map_or([0, 0, 0], |(c, _)| c);
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// Slices a normalized `1280×800` image pair into cluster records and triptych PNGs.
pub fn slice_frame_pair(
    vscode: &RgbImage,
    rscode: &RgbImage,
    dom_index: &RefDomBoxIndex,
    preferred_states: &[&str],
    cluster_dir: &std::path::Path,
    display_prefix: &str,
) -> Result<(usize, f64, Vec<DiffClusterRecord>), String> {
    let w = vscode.width.min(rscode.width).min(FULL_WINDOW_WIDTH);
    let h = vscode.height.min(rscode.height).min(FULL_WINDOW_HEIGHT);
    let (mismatch, deltas) = compute_structural_mismatch_mask(vscode, rscode, &[]);
    let total_mismatch = mismatch.iter().filter(|&&b| b).count();
    let ratio = total_mismatch as f64 / (w.max(1) as usize * h.max(1) as usize) as f64;
    let raw_clusters = cluster_mismatch_mask(
        &mismatch,
        &deltas,
        w,
        h,
        DEFAULT_DILATION_RADIUS,
        DEFAULT_MIN_CLUSTER_PIXELS,
    );

    let mut records = Vec::new();
    for (idx, raw) in raw_clusters.into_iter().take(DEFAULT_MAX_CLUSTERS_PER_FRAME).enumerate() {
        let rank = idx + 1;
        let file_name = format!("cluster_{rank:02}.png");
        let out_path = cluster_dir.join(&file_name);
        let triptych = render_cluster_triptych(vscode, rscode, raw.bbox, DEFAULT_TRIPTYCH_PAD);
        triptych.save_png(&out_path)?;
        records.push(DiffClusterRecord {
            rank,
            bbox: raw.bbox,
            mismatch_pixels: raw.mismatch_pixels,
            bbox_area: (raw.bbox.width as usize) * (raw.bbox.height as usize),
            max_channel_delta: raw.max_channel_delta,
            vscode_dominant_bg: dominant_rgb_hex(vscode, raw.bbox),
            rscode_dominant_bg: dominant_rgb_hex(rscode, raw.bbox),
            dom_hints: dom_index.match_cluster(raw.bbox, preferred_states, 3),
            triptych_png: format!("{display_prefix}/{file_name}"),
        });
    }
    Ok((total_mismatch, ratio, records))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retina_2x_box_filter_normalizes_cleanly_to_1x() {
        let mut hi = RgbImage::filled(8, 8, [0, 0, 0]);
        // Top-left 2x2 quad averages to [20, 40, 60]
        hi.set_pixel(0, 0, [10, 30, 50]);
        hi.set_pixel(1, 0, [30, 50, 70]);
        hi.set_pixel(0, 1, [10, 30, 50]);
        hi.set_pixel(1, 1, [30, 50, 70]);
        let lo = normalize_to_logical(&hi, 4, 4, 2.0);
        assert_eq!((lo.width, lo.height), (4, 4));
        assert_eq!(lo.pixel(0, 0), [20, 40, 60]);
        assert_eq!(lo.pixel(3, 3), [0, 0, 0]);
    }

    #[test]
    fn dilation_and_connected_components_cluster_and_sort_descending() {
        let (w, h) = (64u32, 48u32);
        let vscode = RgbImage::filled(w, h, [0x19, 0x1A, 0x1B]);
        let mut rscode = vscode.clone();

        // Small cluster near top-left: 4x4 = 16 px
        for y in 4..8 {
            for x in 4..8 {
                rscode.set_pixel(x, y, [0x40, 0x40, 0x40]);
            }
        }
        // Larger split pair separated by 2px gap (merged by radius=3 dilation): 2 * (6x6) = 72 px
        for y in 20..26 {
            for x in 30..36 {
                rscode.set_pixel(x, y, [0x80, 0x20, 0x20]);
            }
            for x in 38..44 {
                rscode.set_pixel(x, y, [0x80, 0x20, 0x20]);
            }
        }

        let (mask, deltas) = compute_structural_mismatch_mask(&vscode, &rscode, &[]);
        let clusters = cluster_mismatch_mask(&mask, &deltas, w, h, 3, 4);
        assert_eq!(clusters.len(), 2, "expected 2 merged clusters, got {clusters:?}");
        assert_eq!(clusters[0].mismatch_pixels, 72);
        assert_eq!(clusters[0].bbox, ClusterRect { x: 30, y: 20, width: 14, height: 6 });
        assert_eq!(clusters[1].mismatch_pixels, 16);
        assert_eq!(clusters[1].bbox, ClusterRect { x: 4, y: 4, width: 4, height: 4 });

        let trip = render_cluster_triptych(&vscode, &rscode, clusters[0].bbox, 4);
        // Padded region is (14+8)x(6+8) = 22x14 -> 3 panels + 2*2px separators = 70x14
        assert_eq!((trip.width, trip.height), (70, 14));
    }

    #[test]
    fn dilation_expands_single_pixel_by_radius() {
        let mut mask = vec![false; 11 * 11];
        mask[5 * 11 + 5] = true;
        let out = dilate_mask(&mask, 11, 11, 2);
        assert!(out[3 * 11 + 3]);
        assert!(out[7 * 11 + 7]);
        assert!(!out[2 * 11 + 5]);
        assert_eq!(out.iter().filter(|&&b| b).count(), 25);
    }

    #[test]
    fn slice_frame_pair_emits_triptych_and_dom_hints() {
        let ref_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../specs/vscode-1.151.1-ref/ref-dom-boxes.json");
        let dom_index = RefDomBoxIndex::load(&ref_path).expect("load ref-dom-boxes.json");
        let vscode = RgbImage::filled(FULL_WINDOW_WIDTH, FULL_WINDOW_HEIGHT, [0x19, 0x1A, 0x1B]);
        let mut rscode = vscode.clone();
        // Paint a mismatch inside the command center region (x=440..500, y=8..26).
        for y in 8..26 {
            for x in 440..500 {
                rscode.set_pixel(x, y, [0x33, 0x35, 0x3A]);
            }
        }
        let out_dir = std::env::temp_dir().join(format!("rscode-slice-test-{}", std::process::id()));
        let (total_mismatch, ratio, records) = slice_frame_pair(
            &vscode,
            &rscode,
            &dom_index,
            &["initial"],
            &out_dir,
            "clusters/dark_2026_modern/test",
        )
        .expect("slice_frame_pair");
        assert_eq!(total_mismatch, 60 * 18);
        assert!(ratio > 0.001 && ratio < 0.002);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].bbox, ClusterRect { x: 440, y: 8, width: 60, height: 18 });
        assert!(
            records[0]
                .dom_hints
                .iter()
                .any(|h| h.node_key.contains("command_center"))
        );
        let trip = RgbImage::load_png(&out_dir.join("cluster_01.png")).expect("read triptych");
        // x: (60 + 24)*3 + 4 = 256; y: clamped at top edge -> 0..(8+18+12) = 38
        assert_eq!((trip.width, trip.height), (256, 38));
        let _ = std::fs::remove_dir_all(&out_dir);
    }
}
