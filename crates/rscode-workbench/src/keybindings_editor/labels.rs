//! `usLayoutResolvedKeybinding.ts` `_keyCodeToUILabel` keeps macOS arrows as glyphs and
//! prints other keys with `KeyCodeUtils.toString` (`Tab`, `Enter`, `Escape`, `Del`, …).

use rscode_workspace::{KeyChord, Platform};
use crate::tooltip::DisplayChord;

/// Formats `chord` with VS Code macOS UI labels (`Tab` / `Enter` / `Del`, arrows stay glyphs).
#[must_use]
pub(super) fn vscode_ui_chord_display(chord: KeyChord, platform: Platform) -> String {
    let raw = DisplayChord::new(chord, platform).to_string();
    if platform != Platform::MacOs {
        return raw;
    }
    raw.replace('⇥', "Tab")
        .replace('↩', "Enter")
        .replace('⎋', "Escape")
        .replace('⌫', "Backspace")
        .replace('⌦', "Del")
        .replace('↖', "Home")
        .replace('↘', "End")
        .replace('⇞', "PageUp")
        .replace('⇟', "PageDown")
}
