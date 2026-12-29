//! Adapted from rokartur/rscode edb1012d, native/crates/app/src/corner_lab.rs (Apache-2.0).
//! Copyright (c) 2026 - present Artur Rok. Changed to cpui-render and dual Chromium baselines.
#![forbid(unsafe_code)]

use cpui_render::{Color, Frame, Rect, Renderer, StrokeStyle, png};
use rscode_theme::Rgba8;
use rscode_workbench::to_render_color;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const LAB: &str = include_str!("../../../scripts/rokartur/corners/lab.json");
const PINNED: &[u8] = include_bytes!("../../../scripts/rokartur/corners/chromium.png");
const CELL: usize = 48;
const COLUMNS: usize = 8;
const INSET: usize = 8;
const SCALE: usize = 2;
const SIDE: usize = CELL * SCALE;
const WIDTH: usize = SIDE * COLUMNS;

#[derive(Deserialize)]
struct Lab {
    page: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Case {
    name: String,
    r: [f32; 4],
    b: [f32; 4],
    bg: String,
    bc: Option<String>,
    w: Option<f32>,
    h: Option<f32>,
    dx: Option<f32>,
    dy: Option<f32>,
    under: Option<String>,
    under_width: Option<f32>,
    backdrop: Option<f32>,
    child: Option<Child>,
    shadow: Option<Shadow>,
}

#[derive(Deserialize)]
struct Child {
    bg: String,
    h: f32,
}

#[derive(Deserialize)]
struct Shadow {
    color: String,
    blur: f32,
    y: f32,
    spread: f32,
}

fn color(s: &str) -> Color {
    to_render_color(Rgba8::parse_vscode_hex(s).expect("invalid fixture color"))
}

fn origin(i: usize) -> (usize, usize) {
    (i % COLUMNS * SIDE, i / COLUMNS * SIDE)
}

// cpui-render lacks backdrop-filter. Convolve the fixture's rectangular underlay with
// a separable Gaussian, then let the renderer clip and tint the padding box.
fn glass(page: Color, under: Color, width: f32, sigma: f32) -> Vec<u8> {
    let coverage = |size: f32| {
        let sigma = sigma * SCALE as f32;
        let reach = (3.0 * sigma).ceil() as i32;
        let kernel = (-reach..=reach).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp());
        let weight: f32 = kernel.clone().sum();
        let area = 2.0..2.0 + size;
        (0..SIDE)
            .map(|i| {
                kernel
                    .clone()
                    .enumerate()
                    .filter_map(|(j, k)| {
                        let p = ((i + j) as f32 - reach as f32 + 0.5) / SCALE as f32;
                        area.contains(&p).then_some(k)
                    })
                    .sum::<f32>()
                    / weight
            })
            .collect::<Vec<_>>()
    };
    let x = coverage(width);
    let mut pixels = Vec::with_capacity(SIDE * SIDE * 4);
    for y in coverage(44.) {
        for &a in &x {
            let c = page.mix(under, a * y);
            pixels.extend([c.r, c.g, c.b, 1.].map(|v| (v * 255.).round() as u8));
        }
    }
    pixels
}

fn paint(frame: &mut Frame<'_>, page: Color, c: &Case, i: usize) {
    let (x, y) = origin(i);
    let (x, y) = (x as f32 / SCALE as f32, y as f32 / SCALE as f32);
    let under_w = c.under_width.unwrap_or(44.);
    if let Some(under) = &c.under {
        frame.rect(Rect::new(x + 2., y + 2., under_w, 44.), color(under));
    }
    let outer = Rect::new(
        x + INSET as f32 + c.dx.unwrap_or_default(),
        y + INSET as f32 + c.dy.unwrap_or_default(),
        c.w.unwrap_or(32.),
        c.h.unwrap_or(32.),
    );
    let [t, r, b, l] = c.b;
    let inner = Rect::new(outer.x + l, outer.y + t, outer.w - l - r, outer.h - t - b);
    let radii = [t.max(l), t.max(r), b.max(r), b.max(l)];
    let inside = std::array::from_fn::<_, 4, _>(|n| (c.r[n] - radii[n]).max(0.));
    if let Some(s) = &c.shadow {
        frame.shadow(
            outer.inset(-s.spread, -s.spread),
            c.r.map(|v| v + s.spread),
            s.blur,
            s.y,
            color(&s.color),
            Some(frame.covered(outer, c.r)),
        );
    }
    let bg = color(&c.bg);
    if let Some(bc) = &c.bc {
        let border = color(bc);
        if bg.a < 1.0 || border.a < 1.0 || c.backdrop.is_some() {
            assert_eq!(c.b, [t; 4]);
            if c.backdrop.is_none() {
                frame.rounded(outer, c.r, bg);
            }
            let half = t / 2.;
            frame.stroke_rounded(
                outer.inset(half, half),
                c.r.map(|v| (v - half).max(0.)),
                StrokeStyle::new(t),
                border,
                frame.bounds(),
            );
        } else {
            frame.rounded(outer, c.r, border);
            frame.rounded(inner, inside, bg);
        }
    } else {
        frame.rounded(outer, c.r, bg);
    }
    if let Some(child) = &c.child {
        frame.rounded(
            Rect::new(inner.x, inner.y, inner.w, child.h),
            [inside[0], inside[1], 0., 0.],
            color(&child.bg),
        );
    }
    if let Some(blur) = c.backdrop {
        let rgba = glass(page, color(c.under.as_deref().unwrap()), under_w, blur);
        frame.within_rounded(inner, inside, (0, 0), (0, 0, i32::MAX, i32::MAX), |f| {
            f.pixels((x, y), SIDE as u32, SIDE as u32, &rgba, inner);
            f.rect(inner, bg);
        });
    }
}

fn decode(bytes: &[u8], height: usize) -> Result<Vec<u8>> {
    let (w, h, rgba) = png::decode(bytes, WIDTH * height)?;
    if (w as usize, h as usize) != (WIDTH, height) {
        return Err(format!("unexpected corner grid {w}×{h}").into());
    }
    Ok(rgba)
}

fn write_png(path: &Path, pixels: &[u8]) -> Result<()> {
    let height = pixels.len() / (WIDTH * 4);
    fs::write(path, png::encode(WIDTH as u32, height as u32, pixels))?;
    Ok(())
}

fn live(dir: &Path, count: usize, height: usize) -> Result<Vec<u8>> {
    let mut grid = Vec::new();
    for i in 0..count {
        let frame = decode(&fs::read(dir.join(format!("case-{i}.png")))?, height)?;
        if i == 0 {
            grid = frame;
            continue;
        }
        let (x, y) = origin(i);
        for row in y..y + SIDE {
            let start = (row * WIDTH + x) * 4;
            let range = start..start + SIDE * 4;
            grid[range.clone()].copy_from_slice(&frame[range]);
        }
    }
    write_png(&dir.join("live.png"), &grid)?;
    Ok(grid)
}

fn passed(backdrop: bool, max: u8, inside: u8) -> bool {
    if backdrop {
        max <= 9 && inside <= 1
    } else {
        max <= 4
    }
}

fn compare(label: &str, lab: &Lab, a: &[u8], b: &[u8], out: &Path) -> Result<Value> {
    assert_eq!(a.len(), b.len());
    let mut diff = vec![0; a.len()];
    for px in diff.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    let mut rows = Vec::new();
    let central = (INSET + 8) * SCALE..(INSET + 24) * SCALE;
    let mut matched = 0;
    for (i, c) in lab.cases.iter().enumerate() {
        let (x0, y0) = origin(i);
        let (mut differing, mut max, mut inside) = (0, 0, 0);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let p = ((y0 + y) * WIDTH + x0 + x) * 4;
                let d = (p..p + 3).map(|j| a[j].abs_diff(b[j])).max().unwrap();
                differing += usize::from(d > 0);
                max = max.max(d);
                if central.contains(&x) && central.contains(&y) {
                    inside = inside.max(d);
                }
                diff[p..p + 3].fill(d);
            }
        }
        let ok = passed(c.backdrop.is_some(), max, inside);
        matched += usize::from(ok);
        rows.push(
            json!({"name":c.name,"different":differing,"max":max,"inside":inside,"passed":ok}),
        );
    }
    write_png(&out.join(format!("{label}-diff.png")), &diff)?;
    println!("{label}: {matched}/{} cases passed", rows.len());
    Ok(json!({"passed":matched,"total":rows.len(),"cases":rows}))
}

fn main() -> Result<()> {
    let lab: Lab = serde_json::from_str(LAB)?;
    let count = lab.cases.len();
    let height = count.div_ceil(COLUMNS) * SIDE;
    let page = color(&lab.page);
    let mut renderer = Renderer::offscreen_with(
        (WIDTH / SCALE) as f32,
        (height / SCALE) as f32,
        SCALE as f32,
        page,
        &cpui_test::fonts(),
    )?;
    renderer.draw(|frame| {
        for (i, c) in lab.cases.iter().enumerate() {
            paint(frame, page, c, i);
        }
    });
    let cpu: Vec<u8> = renderer
        .snapshot()
        .unwrap()
        .pixels
        .iter()
        .flat_map(|p| ((p << 8) | 255).to_be_bytes())
        .collect();
    let capture = std::env::args_os().nth(1).map(PathBuf::from);
    let out = capture
        .clone()
        .unwrap_or_else(|| PathBuf::from("target/rokartur/corners-pinned"));
    fs::create_dir_all(&out)?;
    write_png(&out.join("cpui.png"), &cpu)?;
    let pinned = decode(PINNED, height)?;
    let mut report = json!({"scale":SCALE,"width":WIDTH,"height":height,
        "thresholds":{"max":4,"backdrop":9,"backdropInside":1},
        "pinnedCpu":compare("pinned-cpu",&lab,&pinned,&cpu,&out)?});
    let mut ok = report["pinnedCpu"]["passed"] == count;
    if let Some(dir) = capture {
        let live = live(&dir, count, height)?;
        report["capture"] = serde_json::from_slice(&fs::read(dir.join("capture.json"))?)?;
        report["liveCpu"] = compare("live-cpu", &lab, &live, &cpu, &out)?;
        report["pinnedLive"] = compare("pinned-live", &lab, &pinned, &live, &out)?;
        ok &= report["liveCpu"]["passed"] == count && report["pinnedLive"]["passed"] == count;
    }
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    if !ok {
        return Err(format!(
            "corner differences exceed upstream limits, see {}",
            out.join("summary.json").display()
        )
        .into());
    }
    Ok(())
}

#[test]
fn upstream_limits_and_grid() {
    assert_eq!(serde_json::from_str::<Lab>(LAB).unwrap().cases.len(), 33);
    assert_eq!(origin(32), (0, 384));
    assert!(passed(false, 4, 4) && !passed(false, 5, 1));
    assert!(passed(true, 9, 1) && !passed(true, 10, 1) && !passed(true, 8, 2));
}
