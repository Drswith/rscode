//! workbench/browser/media/style.css:12 — macOS uses -apple-system.
use crate::{WorkbenchApp, WorkbenchFontKinds};
use cpui::{Font, FontKind, FontSet, FontSpec, FontStack};
use rscode_theme::{CODICON_TTF_BYTES, SETI_TTF_BYTES};
use std::cell::Cell;

const FONT_SIZE: f32 = 13.0;
thread_local! {
    static ACTIVE: Cell<FontKind> = const { Cell::new(FontKind::Ui) };
}

#[cfg(target_os = "macos")]
static TRACKING: std::sync::OnceLock<[f32; 3]> = std::sync::OnceLock::new();

impl WorkbenchApp {
    /// Registers embedded `codicon.ttf` and `seti.ttf` stacks into `fonts` and returns their kinds.
    pub fn configure_fonts(fonts: &mut FontSet) -> WorkbenchFontKinds {
        #[cfg(target_os = "macos")]
        TRACKING.get_or_init(|| {
            std::fs::read("/System/Library/Fonts/SFNS.ttf")
                .ok()
                .map(|data| {
                    [11.0, 12.0, FONT_SIZE].map(|size| normal_tracking(&data, size).unwrap_or_default())
                })
                .unwrap_or_default()
        });
        let codicon = fonts.add(FontStack::proportional(vec![FontSpec::Bytes(
            CODICON_TTF_BYTES,
        )]));
        let seti = fonts.add(FontStack::proportional(vec![FontSpec::Bytes(
            SETI_TTF_BYTES,
        )]));
        #[cfg(target_os = "macos")]
        let system = fonts.add(FontStack::proportional(vec![FontSpec::Name(
            "SF Pro".into(),
        )]));
        #[cfg(not(target_os = "macos"))]
        let system = FontKind::Ui;
        WorkbenchFontKinds {
            codicon,
            seti,
            system,
        }
    }

    /// Returns a desktop `FontSet` unified on platform UI/monospace fonts together with the
    /// registered [`WorkbenchFontKinds`] handles so callers never discard them.
    #[must_use]
    pub fn desktop_fonts_with_kinds() -> (FontSet, WorkbenchFontKinds) {
        let mut fonts = FontSet::default();
        // Match upstream `Code - OSS 1.151.1`:
        // - `workbench/browser/media/style.css:12` (unified macOS `SF Pro` UI font)
        // - `src/vs/editor/common/config/fontInfo.ts:226-230` (platform monospace defaults)
        #[cfg(target_os = "macos")]
        {
            fonts.ui = vec![FontSpec::Name("SF Pro".into())];
            fonts.mono = vec![
                FontSpec::Name("Menlo".into()),
                FontSpec::Name("Monaco".into()),
                FontSpec::Name("Courier New".into()),
            ];
        }
        #[cfg(target_os = "windows")]
        {
            fonts.mono = vec![
                FontSpec::Name("Consolas".into()),
                FontSpec::Name("Courier New".into()),
            ];
        }
        #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
        {
            fonts.mono = vec![FontSpec::Name("Droid Sans Mono".into())];
        }
        let kinds = Self::configure_fonts(&mut fonts);
        activate(kinds.system);
        super::set_active_icon_fonts(kinds.codicon, kinds.seti);
        (fonts, kinds)
    }

    /// Returns a `FontSet` pre-populated with embedded Codicon, Seti, and platform UI/mono fonts
    /// for desktop launch.
    #[must_use]
    pub fn desktop_fonts() -> FontSet {
        Self::desktop_fonts_with_kinds().0
    }
}

pub(crate) fn activate(kind: FontKind) {
    ACTIVE.set(kind);
}

/// Returns the currently active system UI [`Font`] at the default `13px` body size.
#[must_use]
pub fn active_system_font() -> Font {
    system_font()
}

/// Returns the currently active system UI [`Font`] at `size`, including AAT tracking on macOS.
#[must_use]
pub fn active_system_font_at(size: f32) -> Font {
    system_font_at(size)
}

pub(crate) fn system_font() -> Font {
    system_font_at(FONT_SIZE)
}

/// Shared font used for both measuring and drawing Classic panel tab labels (`11px` regular).
pub(crate) fn classic_panel_label_font() -> Font {
    system_font_at(11.0)
}

pub(crate) fn system_font_at(size: f32) -> Font {
    let font = Font::new(ACTIVE.get(), size);
    #[cfg(target_os = "macos")]
    if font.kind != FontKind::Ui
        && let Some(tracking) = TRACKING.get()
    {
        if size == 11.0 {
            return font.letter_spacing(tracking[0]);
        }
        if size == 12.0 {
            return font.letter_spacing(tracking[1]);
        }
        if size == FONT_SIZE {
            return font.letter_spacing(tracking[2]);
        }
    }
    font
}

#[cfg(target_os = "macos")]
// cpui-render's shaper removes AAT tracking. Use the face's normal horizontal
// track at the CSS size. Never infer spacing from a label or its fallback font.
fn normal_tracking(data: &[u8], px: f32) -> Option<f32> {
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
        .find(|i| word(trak, sizes + i * 4) == Some((px as u32) << 16))?;
    let normal = tracks
        .get(8..)?
        .as_chunks::<8>()
        .0
        .iter()
        .take(short(tracks, 0)? as usize)
        .find(|row| word(*row, 0) == Some(0))?;
    let value = short(trak, short(normal, 6)? as usize + size * 2)? as i16;
    Some(f32::from(value) * px / f32::from(units))
}

#[cfg(target_os = "macos")]
#[test]
fn system_tracking_is_read_from_the_face() {
    let data = std::fs::read("/System/Library/Fonts/SFNS.ttf").unwrap();
    assert!(normal_tracking(&data, 12.0).is_some_and(f32::is_finite));
    assert!(normal_tracking(&data, FONT_SIZE).is_some_and(f32::is_finite));
    assert_eq!(normal_tracking(&data[..12], FONT_SIZE), None);
    assert_eq!(normal_tracking(&[], FONT_SIZE), None);
}
