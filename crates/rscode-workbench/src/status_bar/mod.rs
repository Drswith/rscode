//! Status Bar (`22px`) module with zero-allocation stack formatting and full QuickPick
//! picker loop (`ADR-0005` Decision C, `DRS-325`).

// statusbarpart.css:161–167. A press takes precedence over the hover fill.
pub(crate) fn pressed_item(mut style: cpui::Style) -> cpui::Style {
    let palette = crate::vsc_ui::VscPalette::current();
    if let Some(fill) = palette.status_bar_item_active_bg {
        style = style.bg(fill);
    }
    if palette.active_contrast_border.a > 0.0 {
        style = style.border(1, palette.active_contrast_border);
    }
    style
}

mod blame;
pub mod git_worker;
pub mod pickers;
mod render;
pub mod visibility;

pub use git_worker::{BranchPickerState, BranchWorkerEvent};
pub use visibility::{
    StatusBarItemId, StatusBarItemVisibility, reset_status_bar_item_visibility,
    status_bar_item_visibility, toggle_status_bar_item,
};

use crate::WorkbenchApp;

/// Encodings exposed by the Status Bar Encoding QuickPick.
pub const AVAILABLE_ENCODINGS: &[(&str, &str)] = &[
    ("UTF-8", "UTF-8"),
    ("GBK", "GBK"),
    ("Shift_JIS", "Shift_JIS"),
    ("windows-1252", "Windows 1252"),
    ("UTF-16LE", "UTF-16 LE"),
    ("UTF-16BE", "UTF-16 BE"),
];

/// Returns the effective `(insert_spaces, tab_size)` for the currently active buffer.
#[must_use]
pub fn active_buffer_indentation(app: &WorkbenchApp) -> (bool, u32) {
    buffer_indentation(app, app.active_buffer_entry())
}

fn buffer_indentation(app: &WorkbenchApp, entry: Option<&crate::BufferEntry>) -> (bool, u32) {
    if let Some(ov) = entry.and_then(|e| e.indent_override) {
        return ov;
    }
    let eff = entry.map_or(&app.default_editor_settings, |e| app.editor_settings_for_lang(e.language));
    (eff.insert_spaces, eff.render.tab_width.max(1))
}

/// Formats `"Spaces: N"` or `"Tab Size: N"` into a stack buffer (zero heap allocations).
pub fn format_indentation_label(insert_spaces: bool, tab_size: u32, buf: &mut [u8; 24]) -> &str {
    let prefix = if insert_spaces { "Spaces: " } else { "Tab Size: " };
    let mut len = 0;
    for &b in prefix.as_bytes() {
        buf[len] = b;
        len += 1;
    }
    len += write_u32(tab_size, &mut buf[len..]);
    std::str::from_utf8(&buf[..len]).unwrap_or("Spaces: 4")
}

/// Formats `"Ln X, Col Y"` (or `"Ln X, Col Y (N selected)"`) into a stack buffer.
pub fn format_cursor_label(
    line: u32,
    col: u32,
    sel_count: usize,
    buf: &mut [u8; 48],
) -> &str {
    let mut len = 0;
    for &b in b"Ln " {
        buf[len] = b;
        len += 1;
    }
    len += write_u32(line, &mut buf[len..]);
    for &b in b", Col " {
        buf[len] = b;
        len += 1;
    }
    len += write_u32(col, &mut buf[len..]);
    if sel_count > 1 {
        for &b in b" (" {
            buf[len] = b;
            len += 1;
        }
        len += write_u32(sel_count as u32, &mut buf[len..]);
        for &b in b" selected)" {
            buf[len] = b;
            len += 1;
        }
    }
    std::str::from_utf8(&buf[..len]).unwrap_or("Ln 1, Col 1")
}

fn write_u32(mut val: u32, out: &mut [u8]) -> usize {
    if val == 0 {
        out[0] = b'0';
        return 1;
    }
    let mut tmp = [0u8; 10];
    let mut i = 10;
    while val > 0 {
        i -= 1;
        tmp[i] = b'0' + (val % 10) as u8;
        val /= 10;
    }
    let n = (10 - i).min(out.len());
    out[..n].copy_from_slice(&tmp[i..i + n]);
    n
}

/// Converts leading whitespace on every line between spaces and tabs using `tab_size`.
#[must_use]
pub fn convert_leading_indentation(text: &str, to_spaces: bool, tab_size: u32) -> String {
    let width = tab_size.max(1) as usize;
    let mut out = String::with_capacity(text.len());
    for chunk in text.split_inclusive('\n') {
        let (line, nl) = if let Some(stripped) = chunk.strip_suffix('\n') {
            (stripped, "\n")
        } else {
            (chunk, "")
        };
        let mut spaces = 0usize;
        let mut rest_idx = 0usize;
        for (idx, ch) in line.char_indices() {
            match ch {
                ' ' => spaces += 1,
                '\t' => spaces += width - (spaces % width),
                _ => {
                    rest_idx = idx;
                    break;
                }
            }
            rest_idx = idx + ch.len_utf8();
        }
        if spaces > 0 {
            if to_spaces {
                for _ in 0..spaces {
                    out.push(' ');
                }
            } else {
                for _ in 0..(spaces / width) {
                    out.push('\t');
                }
                for _ in 0..(spaces % width) {
                    out.push(' ');
                }
            }
        }
        out.push_str(&line[rest_idx..]);
        out.push_str(nl);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_leading_indentation_both_ways() {
        assert_eq!(convert_leading_indentation("\tfoo\n    bar", true, 4), "    foo\n    bar");
        assert_eq!(convert_leading_indentation("    foo\n  bar", false, 4), "\tfoo\n  bar");
        assert_eq!(convert_leading_indentation("fn main() {}\n", false, 2), "fn main() {}\n");
    }

    #[test]
    fn formats_stack_labels_accurately() {
        let mut ibuf = [0u8; 24];
        assert_eq!(format_indentation_label(true, 2, &mut ibuf), "Spaces: 2");
        assert_eq!(format_indentation_label(false, 4, &mut ibuf), "Tab Size: 4");

        let mut cbuf = [0u8; 48];
        assert_eq!(format_cursor_label(15, 8, 1, &mut cbuf), "Ln 15, Col 8");
        assert_eq!(format_cursor_label(15, 8, 3, &mut cbuf), "Ln 15, Col 8 (3 selected)");
    }
}
