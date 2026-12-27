//! workbench/browser/media/style.css:12 — macOS uses -apple-system.
use std::cell::OnceCell;

use cpui_render::{Font, FontSet, FontSystem};

use super::metrics::FONT_SIZE;

thread_local! {
    static SYSTEM_FONT: OnceCell<Option<(FontSystem, Font)>> = const { OnceCell::new() };
}

pub(crate) fn preload_system_font() {
    SYSTEM_FONT.with(|slot| {
        slot.get_or_init(|| {
            let fonts = FontSystem::new(&FontSet::default()).ok()?;
            let tracking = std::fs::read("/System/Library/Fonts/SFNS.ttf")
                .ok()
                .and_then(|data| normal_tracking(&data))
                .unwrap_or_default();
            Some((fonts, Font::ui(FONT_SIZE).letter_spacing(tracking)))
        });
    });
}

pub(super) fn width(text: &str) -> Option<f32> {
    SYSTEM_FONT.with(|slot| {
        let (fonts, font) = slot.get()?.as_ref()?;
        // CoreText includes the trailing tracking, cpui spaces between clusters only.
        Some(if text.is_empty() {
            0.0
        } else {
            fonts.measure(*font, text) + font.letter_spacing
        })
    })
}

// cpui-render's shaper removes AAT tracking. Use the face's normal horizontal
// track at the CSS size. Never infer spacing from a label or its fallback font.
fn normal_tracking(data: &[u8]) -> Option<f32> {
    fn short(bytes: &[u8], offset: usize) -> Option<u16> {
        Some(u16::from_be_bytes(
            bytes.get(offset..offset + 2)?.try_into().ok()?,
        ))
    }
    fn word(bytes: &[u8], offset: usize) -> Option<u32> {
        Some(u32::from_be_bytes(
            bytes.get(offset..offset + 4)?.try_into().ok()?,
        ))
    }
    let tables = data
        .get(12..)?
        .as_chunks::<16>()
        .0
        .iter()
        .take(short(data, 4)? as usize);
    let table = |tag: &[u8; 4]| {
        let entry = tables.clone().find(|row| &row[..4] == tag)?;
        data.get(word(entry, 8)? as usize..)?
            .get(..word(entry, 12)? as usize)
    };
    let units = short(table(b"head")?, 18)?;
    let trak = table(b"trak")?;
    let horizontal = short(trak, 6)? as usize;
    if units == 0 || horizontal == 0 {
        return None;
    }
    let tracks = trak.get(horizontal..)?;
    let sizes = word(tracks, 4)? as usize;
    let size = (0..short(tracks, 2)? as usize)
        .find(|i| word(trak, sizes + i * 4) == Some((FONT_SIZE as u32) << 16))?;
    let normal = tracks
        .get(8..)?
        .as_chunks::<8>()
        .0
        .iter()
        .take(short(tracks, 0)? as usize)
        .find(|row| word(*row, 0) == Some(0))?;
    let value = short(trak, short(normal, 6)? as usize + size * 2)? as i16;
    Some(f32::from(value) * FONT_SIZE / f32::from(units))
}

#[test]
fn system_tracking_is_read_from_the_face() {
    let data = std::fs::read("/System/Library/Fonts/SFNS.ttf").unwrap();
    assert!(normal_tracking(&data).is_some_and(f32::is_finite));
    assert_eq!(normal_tracking(&data[..12]), None);
    preload_system_font();
    assert_eq!(width(""), Some(0.0));
    assert!(width("⌘K O").unwrap() > width("⌘K").unwrap());
}
