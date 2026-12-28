//! Zero-dependency anti-cheat dual pixel/centroid audit engine (`ADR-0008` Decision D / `DRS-344`).
//!
//! Shared between `cargo xtask visual-audit` and `tests/vsc_ui_pair_parity_gate.rs` (`#[path]`).
//! Part 1: unmasked structural diff (`max_ch <= 3/255`, `< 0.5%` budget) excluding only tight
//! glyph/icon ink + `1px` AA ring inside `glyph_boxes` interiors (keycap bevels protected).
//! Part 2: per-box ink-projection centroid/anchor (`<= 1.5px`), peak fg RGB (`<= 30/255`), and
//! unmerged background seams between adjacent keycaps.

#![allow(missing_docs)]

use std::collections::BTreeMap;

/// Maximum allowed fraction of structural pixels differing by `> 3/255` (`< 0.5%`).
pub const MAX_STRUCTURAL_DIFF_RATIO: f64 = 0.005;
/// Maximum allowed per-channel delta for unmasked structural pixels (`<= 3/255`).
pub const MAX_STRUCTURAL_CHANNEL_DELTA: u8 = 3;
/// Maximum allowed glyph/icon centroid or anchor drift in logical pixels (`<= 1.5px`).
pub const MAX_CENTROID_DELTA_PX: f64 = 1.5;
/// Maximum allowed peak foreground RGB single-channel delta (`<= 30/255`).
pub const MAX_FG_PEAK_DELTA: u8 = 30;

const INK_THRESHOLD: u8 = 8;
const MASK_INK_THRESHOLD: u8 = 6;
const MIN_BOX_DIM_PX: i32 = 3;

/// Classification of a DOM-extracted `glyph_box`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphBoxKind { Text, Icon, Keycap, Highlight }

impl GlyphBoxKind {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "text" => Some(Self::Text),
            "icon" => Some(Self::Icon),
            "keycap" => Some(Self::Keycap),
            "highlight" => Some(Self::Highlight),
            _ => None,
        }
    }
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self { Self::Text => "text", Self::Icon => "icon", Self::Keycap => "keycap", Self::Highlight => "highlight" }
    }
}

/// Crop-local glyph/icon box from `specs/vscode-1.151.1-ui-pairs.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphBox {
    pub kind: GlyphBoxKind,
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub fg_rgb: [u8; 3],
    pub font_weight: u16,
}

/// Per-box ink-projection centroid and foreground peak audit record.
#[derive(Clone, Debug)]
pub struct GlyphBoxAudit {
    pub kind: &'static str,
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub passed: bool,
    pub centroid_delta_px: f64,
    pub fg_peak_delta: u8,
    pub anchor_mode: &'static str,
    pub failure_reason: Option<String>,
}

/// Verification result for the background gap between two adjacent keycaps.
#[derive(Clone, Debug)]
pub struct KeycapGapCheck {
    pub left_text: String,
    pub right_text: String,
    pub passed: bool,
    pub failure_reason: Option<String>,
}

/// Combined result of the unmasked structural diff + glyph centroid/peak gate.
#[derive(Clone, Debug)]
pub struct DualAuditMetrics {
    pub passed: bool,
    pub structural_diff_ratio: f64,
    pub structural_diff_pixels: usize,
    pub structural_total_pixels: usize,
    pub raw_diff_pixel_ratio: f64,
    pub bg_delta_max_channel: u8,
    pub golden_bg_rgb: [u8; 3],
    pub rscode_bg_rgb: [u8; 3],
    pub max_centroid_delta_px: f64,
    pub max_fg_peak_delta: u8,
    pub missing_ink_boxes: usize,
    pub merged_keycap_gaps: usize,
    pub glyph_checks: Vec<GlyphBoxAudit>,
    pub keycap_gap_checks: Vec<KeycapGapCheck>,
    pub failure_reasons: Vec<String>,
}

/// Borrowed packed RGB8 image view (`width * height * 3` bytes, row-major).
#[derive(Clone, Copy, Debug)]
pub struct RgbView<'a> {
    pub width: u32,
    pub height: u32,
    pub data: &'a [u8],
}

impl<'a> RgbView<'a> {
    #[inline]
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let cx = x.min(self.width.saturating_sub(1)) as usize;
        let cy = y.min(self.height.saturating_sub(1)) as usize;
        let i = (cy * self.width as usize + cx) * 3;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }
}

/// Runs the honest unmasked dual pixel/centroid audit comparing `golden` vs `actual`.
#[must_use]
pub fn audit_dual(golden: RgbView<'_>, actual: RgbView<'_>, glyph_boxes: &[GlyphBox]) -> DualAuditMetrics {
    audit_dual_two_sided(golden, actual, glyph_boxes, &[])
}

/// Runs the honest unmasked dual pixel/centroid audit with optional `actual_glyph_boxes`
/// for two-sided tight ink+`1px` AA exclusion across cross-engine font metrics (`ADR-0009`).
///
/// Thresholds (`< 0.5%`, `<= 3/255`, `<= 1.5px`, `<= 30/255`) per ADR-0012 Route B.
/// Backgrounds, borders, corners, row highlights, keycap bevels, and scrollbars are NEVER masked.
#[must_use]
pub fn audit_dual_two_sided(
    golden: RgbView<'_>,
    actual: RgbView<'_>,
    golden_boxes: &[GlyphBox],
    actual_boxes: &[GlyphBox],
) -> DualAuditMetrics {
    let w = golden.width.max(actual.width);
    let h = golden.height.max(actual.height);
    if golden.width == 0 || golden.height == 0 || actual.width == 0 || actual.height == 0 {
        return DualAuditMetrics {
            passed: false,
            structural_diff_ratio: 1.0,
            structural_diff_pixels: 1,
            structural_total_pixels: 1,
            raw_diff_pixel_ratio: 1.0,
            bg_delta_max_channel: 255,
            golden_bg_rgb: [0, 0, 0],
            rscode_bg_rgb: [255, 255, 255],
            max_centroid_delta_px: f64::INFINITY,
            max_fg_peak_delta: 255,
            missing_ink_boxes: 1,
            merged_keycap_gaps: 0,
            glyph_checks: Vec::new(),
            keycap_gap_checks: Vec::new(),
            failure_reasons: vec!["empty crop dimensions".to_owned()],
        };
    }

    let (wu, hu) = (w as usize, h as usize);
    let exclude = if actual_boxes.is_empty() {
        build_tight_ink_exclusion(golden, actual, w, h, golden_boxes)
    } else {
        build_two_sided_tight_ink_exclusion(golden, actual, w, h, golden_boxes, actual_boxes)
    };
    let (mut raw_diff, mut struct_diff, mut struct_total) = (0usize, 0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            let in_bounds = x < golden.width && y < golden.height && x < actual.width && y < actual.height;
            let diff = if in_bounds { channel_diff(golden.pixel(x, y), actual.pixel(x, y)) } else { 255 };
            if diff > MAX_STRUCTURAL_CHANNEL_DELTA { raw_diff += 1; }
            if !exclude[y as usize * wu + x as usize] {
                struct_total += 1;
                if diff > MAX_STRUCTURAL_CHANNEL_DELTA { struct_diff += 1; }
            }
        }
    }
    let structural_diff_ratio = if struct_total == 0 { 1.0 } else { struct_diff as f64 / struct_total as f64 };
    let raw_diff_pixel_ratio = raw_diff as f64 / (wu * hu) as f64;
    let golden_bg_rgb = dominant_bg_rgb(golden);
    let rscode_bg_rgb = dominant_bg_rgb(actual);
    let bg_delta_max_channel = channel_diff(golden_bg_rgb, rscode_bg_rgb);

    let mut failure_reasons = Vec::new();
    if golden.width != actual.width || golden.height != actual.height {
        failure_reasons.push(format!("dimension mismatch: golden {}x{} vs actual {}x{}", golden.width, golden.height, actual.width, actual.height));
    }
    if structural_diff_ratio >= MAX_STRUCTURAL_DIFF_RATIO {
        failure_reasons.push(format!("structural_diff_ratio {:.4}% >= {:.2}% ({struct_diff}/{struct_total} px > {MAX_STRUCTURAL_CHANNEL_DELTA}/255)", structural_diff_ratio * 100.0, MAX_STRUCTURAL_DIFF_RATIO * 100.0));
    }

    let mut glyph_checks = Vec::with_capacity(golden_boxes.len());
    let (mut max_centroid_delta_px, mut max_fg_peak_delta, mut missing_ink_boxes) = (0.0f64, 0u8, 0usize);
    for gb in golden_boxes {
        if let Some(chk) = audit_single_glyph_box(golden, actual, gb) {
            if !chk.passed {
                if chk.failure_reason.as_deref().is_some_and(|r| r.contains("missing ink") || r.contains("unexpected ink")) {
                    missing_ink_boxes += 1;
                }
                if let Some(r) = &chk.failure_reason {
                    failure_reasons.push(format!("box[{} {:?}]: {r}", chk.kind, chk.text));
                }
            }
            max_centroid_delta_px = max_centroid_delta_px.max(chk.centroid_delta_px);
            max_fg_peak_delta = max_fg_peak_delta.max(chk.fg_peak_delta);
            glyph_checks.push(chk);
        }
    }

    let keycap_gap_checks = audit_adjacent_keycap_gaps(golden, actual, golden_boxes);
    let mut merged_keycap_gaps = 0usize;
    for kc in &keycap_gap_checks {
        if !kc.passed {
            merged_keycap_gaps += 1;
            if let Some(r) = &kc.failure_reason {
                failure_reasons.push(format!("keycap_gap[{:?}|{:?}]: {r}", kc.left_text, kc.right_text));
            }
        }
    }

    let passed = failure_reasons.is_empty();
    DualAuditMetrics {
        passed,
        structural_diff_ratio,
        structural_diff_pixels: struct_diff,
        structural_total_pixels: struct_total,
        raw_diff_pixel_ratio,
        bg_delta_max_channel,
        golden_bg_rgb,
        rscode_bg_rgb,
        max_centroid_delta_px,
        max_fg_peak_delta,
        missing_ink_boxes,
        merged_keycap_gaps,
        glyph_checks,
        keycap_gap_checks,
        failure_reasons,
    }
}

/// Tight exclusion mask covering only glyph/icon ink + `1px` AA ring inside `glyph_boxes`
/// interiors (keycap borders/bevels protected by `(2, 2, 2, 3)` inset).
#[must_use]
pub fn build_tight_ink_exclusion(golden: RgbView<'_>, actual: RgbView<'_>, w: u32, h: u32, glyph_boxes: &[GlyphBox]) -> Vec<bool> {
    let (wu, hu) = (w as usize, h as usize);
    let mut mask = vec![false; wu * hu];
    let mut seed = Vec::new();
    for gb in glyph_boxes {
        let Some((x0, y0, x1, y1)) = box_interior_rect(gb, w, h) else { continue };
        let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let g_bg = estimate_box_bg(golden, x0, y0, x1, y1);
        let a_bg = estimate_box_bg(actual, x0, y0, x1, y1);
        seed.clear();
        seed.resize(bw * bh, false);
        for y in y0..y1 {
            for x in x0..x1 {
                let g_ink = x < golden.width && y < golden.height && channel_diff(golden.pixel(x, y), g_bg) > MASK_INK_THRESHOLD;
                let a_ink = x < actual.width && y < actual.height && channel_diff(actual.pixel(x, y), a_bg) > MASK_INK_THRESHOLD;
                if g_ink || a_ink {
                    seed[(y - y0) as usize * bw + (x - x0) as usize] = true;
                }
            }
        }
        for ly in 0..bh {
            for lx in 0..bw {
                if !seed[ly * bw + lx] { continue; }
                for yy in ly.saturating_sub(1)..=(ly + 1).min(bh - 1) {
                    for xx in lx.saturating_sub(1)..=(lx + 1).min(bw - 1) {
                        mask[(y0 as usize + yy) * wu + (x0 as usize + xx)] = true;
                    }
                }
            }
        }
    }
    mask
}

/// Two-sided tight ink exclusion mask: marks ink + `1px` AA ring from `golden_boxes` on `golden`
/// AND from `actual_boxes` on `actual`. Keycap borders/bevels remain protected by `(2, 2, 2, 3)` inset.
#[must_use]
pub fn build_two_sided_tight_ink_exclusion(
    golden: RgbView<'_>,
    actual: RgbView<'_>,
    w: u32,
    h: u32,
    golden_boxes: &[GlyphBox],
    actual_boxes: &[GlyphBox],
) -> Vec<bool> {
    let (wu, hu) = (w as usize, h as usize);
    let mut mask = vec![false; wu * hu];
    let mut seed = Vec::new();
    mark_ink_for_image(golden, w, h, golden_boxes, &mut seed, &mut mask);
    mark_ink_for_image(actual, w, h, actual_boxes, &mut seed, &mut mask);
    mask
}

fn mark_ink_for_image(
    img: RgbView<'_>,
    w: u32,
    h: u32,
    boxes: &[GlyphBox],
    seed: &mut Vec<bool>,
    mask: &mut [bool],
) {
    let wu = w as usize;
    for gb in boxes {
        let Some((x0, y0, x1, y1)) = box_interior_rect(gb, w, h) else { continue };
        let (bw, bh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let bg = estimate_box_bg(img, x0, y0, x1, y1);
        seed.clear();
        seed.resize(bw * bh, false);
        for y in y0..y1 {
            for x in x0..x1 {
                if x < img.width && y < img.height && channel_diff(img.pixel(x, y), bg) > MASK_INK_THRESHOLD {
                    seed[(y - y0) as usize * bw + (x - x0) as usize] = true;
                }
            }
        }
        for ly in 0..bh {
            for lx in 0..bw {
                if !seed[ly * bw + lx] { continue; }
                for yy in ly.saturating_sub(1)..=(ly + 1).min(bh - 1) {
                    for xx in lx.saturating_sub(1)..=(lx + 1).min(bw - 1) {
                        mask[(y0 as usize + yy) * wu + (x0 as usize + xx)] = true;
                    }
                }
            }
        }
    }
}

fn box_interior_rect(gb: &GlyphBox, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let (il, it, ir, ib) = if gb.kind == GlyphBoxKind::Keycap { (2.0, 2.0, 2.0, 3.0) } else { (0.0, 0.0, 0.0, 0.0) };
    let fx0 = (gb.x + il).floor().max(0.0) as i32;
    let fy0 = (gb.y + it).floor().max(0.0) as i32;
    let fx1 = (gb.x + gb.width - ir).ceil().min(f64::from(w)) as i32;
    let fy1 = (gb.y + gb.height - ib).ceil().min(f64::from(h)) as i32;
    (fx1 - fx0 >= MIN_BOX_DIM_PX && fy1 - fy0 >= MIN_BOX_DIM_PX).then_some((fx0 as u32, fy0 as u32, fx1 as u32, fy1 as u32))
}

#[derive(Clone, Copy)]
struct InkStats { has_ink: bool, x_start: f64, cx: f64, cy: f64, peak_fg: [u8; 3] }

fn measure_ink_stats(img: RgbView<'_>, x0: u32, y0: u32, x1: u32, y1: u32) -> InkStats {
    let bg = estimate_box_bg(img, x0, y0, x1, y1);
    let (mut sum_w, mut sum_wx, mut sum_wy, mut min_x, mut peak_d, mut peak_fg) = (0.0, 0.0, 0.0, u32::MAX, 0u8, bg);
    for y in y0..y1.min(img.height) {
        for x in x0..x1.min(img.width) {
            let p = img.pixel(x, y);
            let d = channel_diff(p, bg);
            if d > INK_THRESHOLD {
                let wf = f64::from(d);
                sum_w += wf;
                sum_wx += wf * f64::from(x);
                sum_wy += wf * f64::from(y);
                min_x = min_x.min(x);
                if d > peak_d { peak_d = d; peak_fg = p; }
            }
        }
    }
    if sum_w <= 0.0 {
        InkStats { has_ink: false, x_start: 0.0, cx: 0.0, cy: 0.0, peak_fg: bg }
    } else {
        InkStats { has_ink: true, x_start: f64::from(min_x), cx: sum_wx / sum_w, cy: sum_wy / sum_w, peak_fg }
    }
}

fn audit_single_glyph_box(golden: RgbView<'_>, actual: RgbView<'_>, gb: &GlyphBox) -> Option<GlyphBoxAudit> {
    let (w, h) = (golden.width.min(actual.width), golden.height.min(actual.height));
    let (x0, y0, x1, y1) = box_interior_rect(gb, w, h)?;
    // Independent runs and clipped slivers have no stable single-run anchor or peak.
    let is_multiline_or_sliver = gb.text.contains('\n')
        || ((x0 == 0 || y0 == 0 || x1 >= w || y1 >= h) && (x1 - x0 < 10 || y1 - y0 < 10));
    let gs = measure_ink_stats(golden, x0, y0, x1, y1);
    let ac = measure_ink_stats(actual, x0, y0, x1, y1);
    let use_x_start = gb.kind == GlyphBoxKind::Text;
    let anchor_mode = if use_x_start { "x_start+cy" } else { "cx+cy" };
    let mk = |passed, centroid_delta_px, fg_peak_delta, failure_reason| GlyphBoxAudit {
        kind: gb.kind.as_str(), text: gb.text.clone(), x: gb.x, y: gb.y, width: gb.width, height: gb.height,
        passed, centroid_delta_px, fg_peak_delta, anchor_mode, failure_reason,
    };
    if gs.has_ink && !ac.has_ink { return Some(mk(false, f64::INFINITY, 255, Some("missing ink in actual crop".to_owned()))); }
    if !gs.has_ink && ac.has_ink { return Some(mk(false, f64::INFINITY, 255, Some("unexpected ink in actual crop".to_owned()))); }
    if !gs.has_ink || is_multiline_or_sliver { return Some(mk(true, 0.0, 0, None)); }
    let dx = if use_x_start { gs.x_start - ac.x_start } else { gs.cx - ac.cx };
    let dy = gs.cy - ac.cy;
    let delta = (dx * dx + dy * dy).sqrt();
    let fg_d = channel_diff(gs.peak_fg, ac.peak_fg);
    let mut errs = Vec::new();
    if delta > MAX_CENTROID_DELTA_PX { errs.push(format!("{anchor_mode} delta {delta:.2}px > {MAX_CENTROID_DELTA_PX:.2}px")); }
    if fg_d > MAX_FG_PEAK_DELTA { errs.push(format!("fg_peak delta {fg_d}/255 > {MAX_FG_PEAK_DELTA}/255 (golden {} vs actual {})", fmt_hex(gs.peak_fg), fmt_hex(ac.peak_fg))); }
    Some(mk(errs.is_empty(), delta, fg_d, (!errs.is_empty()).then(|| errs.join("; "))))
}

fn audit_adjacent_keycap_gaps(golden: RgbView<'_>, actual: RgbView<'_>, glyph_boxes: &[GlyphBox]) -> Vec<KeycapGapCheck> {
    let mut caps: Vec<&GlyphBox> = glyph_boxes.iter().filter(|b| b.kind == GlyphBoxKind::Keycap).collect();
    caps.sort_by(|a, b| ((a.y + a.height * 0.5) / 8.0).round().total_cmp(&((b.y + b.height * 0.5) / 8.0).round()).then_with(|| a.x.total_cmp(&b.x)));
    let mut out = Vec::new();
    for pair in caps.windows(2) {
        let (l, r) = (pair[0], pair[1]);
        let (y_top, y_bot) = (l.y.max(r.y), (l.y + l.height).min(r.y + r.height));
        let (gx0, gx1) = ((l.x + l.width).ceil() as i32, r.x.floor() as i32);
        if y_bot - y_top < 6.0 || !(1..=20).contains(&(gx1 - gx0)) { continue; }
        let (y0, y1) = ((y_top + 2.0).round().max(0.0) as u32, (y_bot - 2.0).round().min(f64::from(golden.height.min(actual.height))) as u32);
        let (x0, x1) = (gx0.max(0) as u32, (gx1 as u32).min(golden.width.min(actual.width)));
        if y1 <= y0 || x1 <= x0 { continue; }
        let has_seam = (x0..x1).any(|x| {
            (y0..y1).all(|y| channel_diff(actual.pixel(x, y), golden.pixel(x, y)) <= MAX_STRUCTURAL_CHANNEL_DELTA)
        });
        out.push(KeycapGapCheck {
            left_text: l.text.clone(),
            right_text: r.text.clone(),
            passed: has_seam,
            failure_reason: (!has_seam).then(|| format!("no matching golden seam in gap x={x0}..{x1}, y={y0}..{y1}")),
        });
    }
    out
}

fn estimate_box_bg(img: RgbView<'_>, x0: u32, y0: u32, x1: u32, y1: u32) -> [u8; 3] {
    let (rx0, ry0) = (x0.min(img.width.saturating_sub(1)), y0.min(img.height.saturating_sub(1)));
    let (rx1, ry1) = (x1.min(img.width), y1.min(img.height));
    if rx1 <= rx0 || ry1 <= ry0 { return [0, 0, 0]; }
    let mut samples = Vec::with_capacity(((rx1 - rx0) * 2 + (ry1 - ry0) * 2) as usize);
    for x in rx0..rx1 {
        samples.push(img.pixel(x, ry0));
        if ry1 - 1 > ry0 { samples.push(img.pixel(x, ry1 - 1)); }
    }
    for y in (ry0 + 1)..(ry1 - 1) {
        samples.push(img.pixel(rx0, y));
        if rx1 - 1 > rx0 { samples.push(img.pixel(rx1 - 1, y)); }
    }
    most_frequent_rgb(&samples)
}

fn most_frequent_rgb(samples: &[[u8; 3]]) -> [u8; 3] {
    let mut counts: BTreeMap<[u8; 3], usize> = BTreeMap::new();
    for &c in samples { *counts.entry(c).or_insert(0) += 1; }
    counts.into_iter().max_by_key(|&(_, n)| n).map_or([0, 0, 0], |(rgb, _)| rgb)
}

fn dominant_bg_rgb(img: RgbView<'_>) -> [u8; 3] {
    let mut counts: BTreeMap<[u8; 3], usize> = BTreeMap::new();
    let (sx, sy) = ((img.width / 64).max(1), (img.height / 32).max(1));
    let mut y = 0;
    while y < img.height {
        let mut x = 0;
        while x < img.width { *counts.entry(img.pixel(x, y)).or_insert(0) += 1; x += sx; }
        y += sy;
    }
    counts.into_iter().max_by_key(|&(_, c)| c).map_or([0, 0, 0], |(rgb, _)| rgb)
}

#[inline]
pub(crate) fn channel_diff(a: [u8; 3], b: [u8; 3]) -> u8 {
    a[0].abs_diff(b[0]).max(a[1].abs_diff(b[1])).max(a[2].abs_diff(b[2]))
}

#[inline]
fn fmt_hex(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

#[cfg(test)]
mod tests {
    use super::{GlyphBox, GlyphBoxKind, RgbView, audit_adjacent_keycap_gaps, audit_dual, most_frequent_rgb};

    fn keycap(x: f64) -> GlyphBox {
        GlyphBox {
            kind: GlyphBoxKind::Keycap, text: "K".into(), x, y: 0.0,
            width: 8.0, height: 10.0, fg_rgb: [255; 3], font_weight: 400,
        }
    }

    #[test]
    fn shaded_golden_seam_passes_but_a_bridge_across_it_fails() {
        let caps = [keycap(0.0), keycap(10.0)];
        let mut pixels = [100; 18 * 10 * 3];
        for (y, row) in pixels.as_chunks_mut::<{ 18 * 3 }>().0.iter_mut().enumerate() {
            row[8 * 3..10 * 3].fill(10 * y as u8);
        }
        let golden = RgbView { width: 18, height: 10, data: &pixels };
        assert!(audit_adjacent_keycap_gaps(golden, golden, &caps)[0].passed);
        let mut merged = pixels;
        merged[(4 * 18 + 8) * 3..(4 * 18 + 10) * 3].fill(100);
        let actual = RgbView { data: &merged, ..golden };
        assert!(!audit_adjacent_keycap_gaps(golden, actual, &caps)[0].passed);
    }

    #[test]
    fn tied_background_is_independent_of_sample_order() {
        assert_eq!(most_frequent_rgb(&[[2; 3], [1; 3]]), most_frequent_rgb(&[[1; 3], [2; 3]]));
    }

    #[test]
    fn multiline_and_crop_edge_slivers_still_require_matching_ink_presence() {
        let blank = RgbView { width: 20, height: 20, data: &[0; 1200] };
        let mut pixels = [0; 1200];
        pixels[(4 * 20 + 4) * 3..(4 * 20 + 5) * 3].fill(255);
        let golden = RgbView { data: &pixels, ..blank };
        let mut shifted = [0; 1200];
        shifted[(7 * 20 + 7) * 3..(7 * 20 + 8) * 3].fill(100);
        let actual = RgbView { data: &shifted, ..blank };
        let text_box = |text: &str, x, y, width, height| GlyphBox {
            kind: GlyphBoxKind::Text, text: text.into(), x, y, width, height, ..keycap(x)
        };
        for b in [
            text_box("a\nb", 2., 2., 12., 12.),
            text_box("a", -1., 2., 10., 10.),
            text_box("a", 2., -1., 10., 10.),
        ] {
            let boxes = &[b];
            for (g, a, reason) in [(golden, blank, "missing ink"), (blank, golden, "unexpected ink")] {
                let audit = audit_dual(g, a, boxes);
                assert!(!audit.passed);
                assert_eq!(audit.missing_ink_boxes, 1);
                assert!(audit.failure_reasons.iter().any(|r| r.contains(reason)));
            }
            let healthy = audit_dual(golden, actual, boxes);
            assert!(healthy.passed);
            assert_eq!(healthy.glyph_checks.len(), 1);
            assert_eq!(healthy.missing_ink_boxes, 0);
        }
        for b in [text_box("a", 0., 0., 10., 10.), text_box("a", 2., 2., 9., 9.)] {
            assert!(!audit_dual(golden, actual, &[b]).glyph_checks[0].passed);
        }
        let edge = GlyphBox { kind: GlyphBoxKind::Text, ..keycap(0.) };
        let changed = RgbView { data: &[100; 1200], ..blank };
        assert_eq!(audit_dual(blank, changed, &[edge]).structural_diff_pixels, 400);
    }

    #[test]
    fn multiline_container_keeps_structural_comparison() {
        let container = GlyphBox { kind: GlyphBoxKind::Text, text: "a\nb".into(), ..keycap(0.0) };
        let golden = RgbView { width: 8, height: 10, data: &[0; 240] };
        let actual = RgbView { data: &[100; 240], ..golden };
        let audit = audit_dual(golden, actual, &[container]);
        assert_eq!(audit.glyph_checks.len(), 1);
        assert_eq!(audit.structural_diff_pixels, 80);
        assert!(!audit.passed);
    }
}
