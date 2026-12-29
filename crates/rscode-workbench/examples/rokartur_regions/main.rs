//! Count every pixel of the existing unmasked 2× diff once, under its reference DOM region.
#![forbid(unsafe_code)]
use serde::Deserialize;
use std::io::{self, BufRead};

const W: usize = 2048;
const H: usize = 1536;
const TILE: usize = 64;

#[derive(Deserialize)]
struct Frame {
    path: String,
    boxes: Vec<(usize, [f64; 4])>,
    regions: usize,
    different: usize,
    aa: usize,
}

fn span(origin: f64, length: f64, limit: usize) -> std::ops::Range<usize> {
    let edge = |x: f64| (((2. * x - 0.5).ceil()) as usize).min(limit);
    edge(origin)..edge(origin + length)
}

fn measure(f: Frame, rgba: &[u8]) -> Vec<[usize; 6]> {
    let mut owner = vec![0u8; W * H];
    assert!((1..=64).contains(&f.regions));
    for (region, [x, y, w, h]) in f.boxes {
        assert!(region < f.regions && w >= 0. && h >= 0.);
        let columns = span(x, w, W);
        for j in span(y, h, H) {
            owner[j * W + columns.start..j * W + columns.end].fill(region as u8);
        }
    }
    let mut counts = vec![[0; 6]; f.regions];
    let mut tiles = vec![[0; W * H / (TILE * TILE)]; f.regions];
    for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let id = owner[i] as usize;
        counts[id][0] += 1;
        match px {
            [255, 0, 0, 255] => {
                counts[id][1] += 1;
                let x = i % W / TILE;
                let y = i / W / TILE;
                tiles[id][y * (W / TILE) + x] += 1;
            }
            [255, 255, 0, 255] => counts[id][2] += 1,
            [r, g, b, 255] if r == g && g == b => (),
            _ => panic!("unexpected diff pixel in {}", f.path),
        }
    }
    for (row, pixels) in counts.iter_mut().zip(tiles) {
        let (tile, n) = pixels.iter().enumerate().max_by_key(|(_, n)| **n).unwrap();
        row[3..].copy_from_slice(&[
            tile % (W / TILE) * TILE / 2,
            tile / (W / TILE) * TILE / 2,
            *n,
        ]);
    }
    for (column, expected) in [W * H, f.different, f.aa].into_iter().enumerate() {
        assert_eq!(
            counts.iter().map(|r| r[column]).sum::<usize>(),
            expected,
            "{}",
            f.path
        );
    }
    counts
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for line in io::stdin().lock().lines() {
        let f: Frame = serde_json::from_str(&line?)?;
        let (w, h, rgba) = cpui_render::png::decode(&std::fs::read(&f.path)?, W * H)?;
        assert_eq!([w as usize, h as usize], [W, H]);
        println!("{}", serde_json::to_string(&measure(f, &rgba))?);
    }
    Ok(())
}

#[test]
fn topmost_visible_box_claims_each_pixel_once() {
    let mut data = vec![255; W * H * 4];
    data[..8].copy_from_slice(&[255, 0, 0, 255, 255, 255, 0, 255]);
    let f = Frame {
        path: String::new(),
        boxes: vec![(1, [-2., 0., 4., 1.]), (2, [0.25, 0., 0.5, 0.5])],
        regions: 3,
        different: 1,
        aa: 1,
    };
    let rows = measure(f, &data);
    assert_eq!(rows[2], [1, 1, 0, 0, 0, 1]);
    assert_eq!(rows[1][..3], [7, 0, 1]);
}
