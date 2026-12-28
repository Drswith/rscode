//! lineNumbers.css:6–14 and fontInfo.ts:226. The host mono stack can differ
//! from the configured editor face. Cache tabular figures, brackets and syntax words off the UI thread.
use cpui::{Font, FontSet, FontSpec, Rect, Ui};
use cpui_render::{Frame, Renderer};
use rscode_theme::{Rgba8, ThemePackage};
use std::sync::{Arc, mpsc};

use crate::{EffectiveEditorSettings, to_cpui_color};

// cpui-render draws glyphs at quarter-pixel origins (Frame::draw_run_glyph).
const PHASES: usize = 4;
const MAX_GLYPH_PIXELS: usize = 1024;
const PAIRS: &str = "()[]{}";

pub(crate) struct Decorations {
    pub(super) scale: f32,
    advance: f32,
    top_offset: f32,
    width: u32,
    height: u32,
    images: [[Vec<u8>; 10]; 2],
    ascii: Vec<u8>,
    brackets: Vec<(Rgba8, [Vec<u8>; 6])>,
}

pub(crate) fn load(
    ui: &mut Ui<'_>,
    settings: &EffectiveEditorSettings,
    theme: &ThemePackage,
) -> Option<Arc<Decorations>> {
    let family = settings
        .font_family
        .split(',')
        .next()?
        .trim()
        .trim_matches(['\'', '"']);
    if !cfg!(target_os = "macos") || family.is_empty() {
        return None;
    }
    let scale = ui.scale_factor();
    let size = settings.render.font_size.clamp(6., 120.);
    let colors = [
        theme.colors.editor_line_number_fg,
        theme.colors.editor_line_number_active_fg,
    ];
    let brackets = theme.colors.editor_bracket_fg;
    let key = (
        "editor-decorations",
        family,
        size.to_bits(),
        scale.to_bits(),
        colors,
        brackets,
    );
    let wake = ui.waker();
    ui.local_mut(
        key,
        || {
            let family = family.to_owned();
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::spawn(move || {
                if let Some(atlas) = raster(family, size, scale, colors, brackets)
                    && tx.send(Arc::new(atlas)).is_ok()
                {
                    wake.wake();
                }
            });
            (rx, None)
        },
        |(rx, ready)| {
            if ready.is_none() {
                *ready = rx.try_recv().ok();
            }
            ready.clone()
        },
    )
}

fn raster(
    family: String,
    size: f32,
    scale: f32,
    colors: [Rgba8; 2],
    brackets: [Rgba8; 6],
) -> Option<Decorations> {
    let family_is_menlo = family.eq_ignore_ascii_case("Menlo");
    let mut fonts = FontSet::default();
    fonts.mono.clear();
    fonts.mono.push(FontSpec::Name(family));
    let mut renderer =
        Renderer::offscreen_with(1., 1., scale, crate::transparent(), &fonts).ok()?;
    let font = Font::mono(size).tabular_nums();
    let m = renderer.font_system().metrics(font);
    // fontMeasurements.ts:224 uses the widest tabular figure.
    let advance = ('0'..='9')
        .map(|c| {
            renderer
                .font_system()
                .measure(font, c.encode_utf8(&mut [0; 4]))
        })
        .fold(0., f32::max);
    let width = (advance * scale).ceil() as u32;
    let height = ((m.ascent + m.descent) * scale).ceil() as u32;
    let mut glyph = |fg: Rgba8, ch| {
        let image =
            renderer.draw_transparent(width as f32 / scale, height as f32 / scale, |frame| {
                frame.cell_char(
                    font,
                    (0., m.ascent),
                    advance,
                    1,
                    ch,
                    to_cpui_color(fg),
                    frame.bounds(),
                );
            });
        // draw_transparent is premultiplied. Frame::pixels expects straight RGBA.
        image
            .pixels
            .iter()
            .flat_map(|p| [fg.r, fg.g, fg.b, (p >> 24) as u8])
            .collect()
    };
    let images = colors.map(|fg| std::array::from_fn(|i| glyph(fg, char::from(b'0' + i as u8))));
    let brackets = brackets
        .into_iter()
        .filter(|fg| fg.a != 0)
        .map(|fg| {
            (
                fg,
                std::array::from_fn(|i| glyph(fg, char::from(PAIRS.as_bytes()[i]))),
            )
        })
        .collect();
    let mut ascii = Vec::new();
    let pixels = ((width + 1) * height) as usize;
    if pixels <= MAX_GLYPH_PIXELS && family_is_menlo {
        let mut renderer = renderer.with_hinting(true);
        ascii.reserve((b'!'..=b'~').count() * PHASES * pixels);
        for ch in b'!'..=b'~' {
            for phase in 0..PHASES {
                let x = phase as f32 / (PHASES as f32 * scale);
                let image = renderer.draw_transparent(
                    (width + 1) as f32 / scale,
                    height as f32 / scale,
                    |frame| {
                        frame.cell_char(
                            font,
                            (x, m.ascent),
                            advance,
                            1,
                            char::from(ch),
                            cpui::Color::hex(0xffffff),
                            frame.bounds(),
                        );
                    },
                );
                ascii.extend(image.pixels.iter().map(|p| (p >> 24) as u8));
            }
        }
    }
    Some(Decorations {
        ascii,
        brackets,
        scale,
        advance,
        top_offset: (m.ascent - m.descent) * 0.5 - (m.ascent * scale).round() / scale,
        width,
        height,
        images,
    })
}

impl Decorations {
    pub(super) fn word(
        &self,
        frame: &mut Frame<'_>,
        pos: (f32, f32),
        cell: f32,
        text: &str,
        fg: Rgba8,
        clip: Rect,
    ) -> bool {
        if self.ascii.is_empty() || fg.a != 255 || !text.bytes().all(|b| b.is_ascii_graphic()) {
            return false;
        }
        let mut rgba = [0; MAX_GLYPH_PIXELS * 4];
        let pixels = ((self.width + 1) * self.height) as usize;
        let y = ((pos.1 + self.top_offset) * self.scale).floor() / self.scale;
        for (i, ch) in text.bytes().enumerate() {
            let x = pos.0 + i as f32 * cell;
            let quarters = (x * self.scale * PHASES as f32).round() as i32;
            let phase = quarters.rem_euclid(PHASES as i32) as usize;
            let offset = (usize::from(ch - b'!') * PHASES + phase) * pixels;
            for (pixel, a) in rgba
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(&self.ascii[offset..offset + pixels])
            {
                *pixel = [fg.r, fg.g, fg.b, *a];
            }
            let left = quarters.div_euclid(PHASES as i32) as f32 / self.scale;
            frame.pixels((left, y), self.width + 1, self.height, &rgba, clip);
        }
        true
    }

    pub(super) fn bracket(
        &self,
        frame: &mut Frame<'_>,
        pos: (f32, f32),
        text: &str,
        fg: Rgba8,
        clip: Rect,
    ) -> bool {
        let Some(i) = PAIRS.find(text).filter(|_| text.len() == 1) else {
            return false;
        };
        let Some((_, images)) = self.brackets.iter().find(|(color, _)| *color == fg) else {
            return false;
        };
        frame.pixels(
            (pos.0, pos.1 + self.top_offset),
            self.width,
            self.height,
            &images[i],
            clip,
        );
        true
    }

    pub(super) fn draw_number(
        &self,
        frame: &mut Frame<'_>,
        right: f32,
        center: f32,
        text: &str,
        active: bool,
        clip: Rect,
    ) {
        let mut x = right;
        for digit in text.bytes().rev() {
            x -= self.advance;
            let image = &self.images[usize::from(active)][usize::from(digit - b'0')];
            frame.pixels(
                (x, center + self.top_offset),
                self.width,
                self.height,
                image,
                clip,
            );
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn tabular_digits_and_brackets_keep_theme_ink_at_both_scales() {
    let colors = rscode_theme::WorkbenchColors::dark_modern();
    let ink = [
        colors.editor_line_number_fg,
        colors.editor_line_number_active_fg,
    ];
    for scale in [1., 2.] {
        let atlas = raster(
            "Menlo".into(),
            super::EDITOR_FONT_SIZE,
            scale,
            ink,
            colors.editor_bracket_fg,
        )
        .unwrap();
        let pixels = ((atlas.width + 1) * atlas.height) as usize;
        assert_eq!(atlas.ascii.len(), (b'!'..=b'~').count() * PHASES * pixels);
        assert!(
            atlas
                .ascii
                .chunks_exact(pixels)
                .all(|glyph| glyph.iter().any(|&a| a != 0))
        );
        let check = |image: &[u8], fg: Rgba8| {
            assert_eq!(image.len(), (atlas.width * atlas.height * 4) as usize);
            assert!(
                image
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 0 && pixel[..3] == [fg.r, fg.g, fg.b])
            );
        };
        for (palette, fg) in atlas.images.iter().zip(ink) {
            for image in palette {
                check(image, fg);
            }
        }
        assert_eq!(
            atlas.brackets.len(),
            colors
                .editor_bracket_fg
                .iter()
                .filter(|fg| fg.a != 0)
                .count()
        );
        for (fg, palette) in &atlas.brackets {
            for image in palette {
                check(image, *fg);
            }
        }
    }
}
