//! Adapted from rokartur/rscode edb1012d, native/crates/pixeldiff (Apache-2.0).
//! Copyright (c) 2026 - present Artur Rok. Based on mapbox/pixelmatch v5 (ISC).
//! Modified for borrowed RGBA buffers, cpui PNG output and the CLI's fixed zero threshold.

use super::{Result, Value, fs, json};
use std::path::Path;

pub(super) fn picture(s: &cpui::Snapshot) -> Vec<u8> {
    let mut data = Vec::with_capacity(s.pixels.len() * 4);
    for p in &s.pixels {
        data.extend_from_slice(&(p << 8 | 0xff).to_be_bytes());
    }
    data
}

// Measure only each engine's response to the event, not its absolute text rasterization.
pub(super) fn changed(
    before: &[u8],
    after: &[u8],
    point: [i32; 2],
    [width, height]: [u32; 2],
) -> usize {
    let [x, y] = point;
    let mut count = 0;
    for row in y.saturating_sub(10).max(0)..y.saturating_add(11).min(height as i32) {
        for col in x.saturating_sub(14).max(0)..x.saturating_add(15).min(width as i32) {
            let i = ((row * width as i32 + col) * 4) as usize;
            if (0..3).any(|c| before[i + c].abs_diff(after[i + c]) > 4) {
                count += 1;
            }
        }
    }
    count
}

type Pixel = [u8; 4];

struct Image<'a> {
    pixels: &'a [Pixel],
    width: usize,
    height: usize,
}

impl Image<'_> {
    fn at(&self, x: usize, y: usize) -> Pixel {
        self.pixels[y * self.width + x]
    }

    fn on_edge(&self, x: usize, y: usize) -> bool {
        x == 0 || y == 0 || x + 1 == self.width || y + 1 == self.height
    }

    fn neighbors(&self, x: usize, y: usize) -> impl Iterator<Item = (usize, usize)> {
        // Pixelmatch resolves ties in column-major order.
        (x.saturating_sub(1)..=(x + 1).min(self.width - 1))
            .flat_map(move |u| {
                (y.saturating_sub(1)..=(y + 1).min(self.height - 1)).map(move |v| (u, v))
            })
            .filter(move |p| *p != (x, y))
    }

    fn flat(&self, x: usize, y: usize) -> bool {
        let p = self.at(x, y);
        let mut equal = usize::from(self.on_edge(x, y));
        for (u, v) in self.neighbors(x, y) {
            equal += usize::from(self.at(u, v) == p);
            if equal > 2 {
                return true;
            }
        }
        false
    }

    fn anti_aliased(&self, x: usize, y: usize, other: &Image<'_>) -> bool {
        let center = luminance(self.at(x, y));
        let mut equal = usize::from(self.on_edge(x, y));
        let mut low = (0.0, x, y);
        let mut high = low;
        for (u, v) in self.neighbors(x, y) {
            let d = center - luminance(self.at(u, v));
            if d == 0.0 {
                equal += 1;
                if equal > 2 {
                    return false;
                }
            } else if d < low.0 {
                low = (d, u, v);
            } else if d > high.0 {
                high = (d, u, v);
            }
        }
        low.0 < 0.0
            && high.0 > 0.0
            && [low, high]
                .into_iter()
                .any(|(_, u, v)| self.flat(u, v) && other.flat(u, v))
    }
}

fn over_white([r, g, b, a]: Pixel) -> [f64; 3] {
    let alpha = f64::from(a) / 255.0;
    [r, g, b].map(|v| 255.0 + (f64::from(v) - 255.0) * alpha)
}

fn luminance(p: Pixel) -> f64 {
    let [r, g, b] = over_white(p);
    r * 0.29889531 + g * 0.58662247 + b * 0.11448223
}

fn differs(a: Pixel, b: Pixel) -> bool {
    if a[3] == 255 && b[3] == 255 {
        return a != b;
    }
    // At threshold zero YIQ distance is positive when any component changes.
    let yiq = |p| {
        let [r, g, b] = over_white(p);
        [
            luminance(p),
            r * 0.59597799 - g * 0.2741761 - b * 0.32180189,
            r * 0.21147017 - g * 0.52261711 + b * 0.31114694,
        ]
    };
    yiq(a) != yiq(b)
}

fn diff(a: &Image<'_>, b: &Image<'_>) -> (usize, usize, Vec<u8>) {
    let mut out = Vec::with_capacity(a.pixels.len() * 4);
    let (mut different, mut aa) = (0, 0);
    for (index, (&p, &q)) in a.pixels.iter().zip(b.pixels).enumerate() {
        let color = if !differs(p, q) {
            let gray = (255.0 + (luminance(p) - 255.0) * 0.1) as u8;
            [gray, gray, gray, 255]
        } else {
            let (x, y) = (index % a.width, index / a.width);
            if a.anti_aliased(x, y, b) || b.anti_aliased(x, y, a) {
                aa += 1;
                [255, 255, 0, 255]
            } else {
                different += 1;
                [255, 0, 0, 255]
            }
        };
        out.extend_from_slice(&color);
    }
    (different, aa, out)
}

pub(super) fn rgb(vs: &[u8], pixels: &[u8]) -> (u32, u64) {
    // A raw full-frame measure independent of the interactive signals and CI masks.
    let mut different = 0_u32;
    let mut absolute = 0_u64;
    for (left, right) in vs.chunks(64).zip(pixels.chunks(64)) {
        if left == right {
            continue;
        }
        for (a, b) in left.as_chunks::<4>().0.iter().zip(right.as_chunks::<4>().0) {
            if a[..3] != b[..3] {
                different += 1;
                absolute += u64::from(a[0].abs_diff(b[0]))
                    + u64::from(a[1].abs_diff(b[1]))
                    + u64::from(a[2].abs_diff(b[2]));
            }
        }
    }
    (different, absolute)
}

pub(super) fn write(
    dir: &Path,
    seq: usize,
    [width, height]: [u32; 2],
    vs: &[u8],
    rs: &[u8],
) -> Result<Value> {
    let frame = |pixels| Image {
        pixels,
        width: width as usize,
        height: height as usize,
    };
    let (different, aa, pixels) = diff(&frame(vs.as_chunks().0), &frame(rs.as_chunks().0));
    let image = format!("diff-{seq}.png");
    fs::write(
        dir.join(&image),
        cpui_render::png::encode(width, height, &pixels),
    )?;
    Ok(json!({"different":different, "antiAliased":aa, "threshold":0.0, "image":image}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_counts_small_surface_changes_but_skips_anti_aliasing_in_either_image() {
        let black = [24, 24, 24, 255];
        let mut pixels = [[255; 4]; 81];
        for row in pixels.as_chunks_mut::<9>().0 {
            row[..5].fill(black);
        }
        let mut changed = pixels;
        for row in changed.as_chunks_mut::<9>().0 {
            row[4] = [128, 128, 128, 255];
        }
        changed[0] = [31, 31, 31, 255];
        let a = Image {
            pixels: &pixels,
            width: 9,
            height: 9,
        };
        let b = Image {
            pixels: &changed,
            ..a
        };
        for (left, right) in [(&a, &b), (&b, &a)] {
            let (n, aa, rgb) = diff(left, right);
            assert_eq!((n, aa), (1, 9));
            assert_eq!(rgb[..4], [255, 0, 0, 255]);
            assert_eq!(rgb[16..20], [255, 255, 0, 255]);
        }
        assert!(!differs([0; 4], [255; 4]));
    }
}
