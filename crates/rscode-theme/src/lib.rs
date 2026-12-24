//! VS Code color theme structures, JSONC preprocessor, recursive loader, and pure-CPU icon pipeline.

#![forbid(unsafe_code)]

mod icons;
mod loader;
mod syntax;

pub use icons::{RgbaBitmap, SvgIconCache, VsCodeIconTheme};
pub use loader::{ThemeError, ThemeLoader, ThemeRegistry};
pub use syntax::SyntaxCapture;

use rscode_syntax::LanguageId;

/// Registered font family name for embedded VS Code Codicons.
pub const CODICON_FONT_FAMILY: &str = "codicon";
/// Registered font family name for embedded VS Code Seti file icons.
pub const SETI_FONT_FAMILY: &str = "seti";
/// Embedded TrueType bytes for `codicon.ttf` (`microsoft/vscode` 1.151.1, MIT).
pub const CODICON_TTF_BYTES: &[u8] = include_bytes!("../assets/icons/codicon.ttf");
/// Embedded TrueType bytes for `seti.ttf` unpacked from `seti.woff` (`microsoft/vscode` 1.151.1, MIT).
pub const SETI_TTF_BYTES: &[u8] = include_bytes!("../assets/icons/seti.ttf");

/// 8-bit non-premultiplied sRGB color with alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgba8 {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
    /// Alpha channel (`0..=255`, `255` = opaque).
    pub a: u8,
}

impl Rgba8 {
    /// Constructs an opaque `Rgba8` from `0xRRGGBB`.
    #[must_use]
    pub const fn rgb(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xff) as u8,
            g: ((hex >> 8) & 0xff) as u8,
            b: (hex & 0xff) as u8,
            a: 0xff,
        }
    }

    /// Constructs an `Rgba8` from `0xRRGGBBAA`.
    #[must_use]
    pub const fn rgba(hex: u32) -> Self {
        Self {
            r: ((hex >> 24) & 0xff) as u8,
            g: ((hex >> 16) & 0xff) as u8,
            b: ((hex >> 8) & 0xff) as u8,
            a: (hex & 0xff) as u8,
        }
    }

    /// Packs RGB channels as `0x00RRGGBB` for `cpui::Color::hex`.
    #[must_use]
    pub const fn to_rgb_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// Normalized alpha in `0.0..=1.0` for `cpui::Color::alpha`.
    #[must_use]
    pub fn alpha_f32(self) -> f32 {
        f32::from(self.a) / 255.0
    }

    /// Parses VS Code `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA` strings.
    #[must_use]
    pub fn parse_vscode_hex(input: &str) -> Option<Self> {
        let hex = input.trim().strip_prefix('#')?;
        match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
                Some(Self {
                    r: r * 17,
                    g: g * 17,
                    b: b * 17,
                    a: 0xff,
                })
            }
            4 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
                let a = u8::from_str_radix(&hex[3..4], 16).ok()?;
                Some(Self {
                    r: r * 17,
                    g: g * 17,
                    b: b * 17,
                    a: a * 17,
                })
            }
            6 => u32::from_str_radix(hex, 16).ok().map(Self::rgb),
            8 => u32::from_str_radix(hex, 16).ok().map(Self::rgba),
            _ => None,
        }
    }
}

/// Resolved per-token typography & color style indexed by `CaptureStyleId`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HighlightStyle {
    /// Foreground token color (`None` falls back to `editor_fg`).
    pub fg: Option<Rgba8>,
    /// Bold weight flag.
    pub bold: bool,
    /// Italic slant flag.
    pub italic: bool,
    /// Underline decoration flag.
    pub underline: bool,
}

/// Typed color palette covering all 6 VS Code Workbench zones, Editor/Diff canvas, chrome controls, and ANSI 16 colors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbenchColors {
    /// `titleBar.activeBackground`
    pub title_bar_bg: Rgba8,
    /// `titleBar.activeForeground`
    pub title_bar_fg: Rgba8,
    /// `titleBar.border`
    pub title_bar_border: Rgba8,
    /// `activityBar.background`
    pub activity_bar_bg: Rgba8,
    /// `activityBar.foreground`
    pub activity_bar_fg: Rgba8,
    /// `activityBar.inactiveForeground`
    pub activity_bar_inactive_fg: Rgba8,
    /// `activityBar.activeBorder`
    pub activity_bar_active_border: Rgba8,
    /// `sideBar.background`
    pub side_bar_bg: Rgba8,
    /// `sideBar.foreground`
    pub side_bar_fg: Rgba8,
    /// `sideBar.border`
    pub side_bar_border: Rgba8,
    /// `list.activeSelectionBackground`
    pub list_active_selection_bg: Rgba8,
    /// `list.hoverBackground`
    pub list_hover_bg: Rgba8,
    /// `editorGroupHeader.tabsBackground`
    pub tab_bar_bg: Rgba8,
    /// `tab.activeBackground`
    pub tab_active_bg: Rgba8,
    /// `tab.activeForeground`
    pub tab_active_fg: Rgba8,
    /// `tab.activeBorderTop`
    pub tab_active_border_top: Rgba8,
    /// `tab.inactiveBackground`
    pub tab_inactive_bg: Rgba8,
    /// `tab.inactiveForeground`
    pub tab_inactive_fg: Rgba8,
    /// `tab.border`
    pub tab_border: Rgba8,
    /// `editor.background`
    pub editor_bg: Rgba8,
    /// `editor.foreground`
    pub editor_fg: Rgba8,
    /// `editorLineNumber.foreground`
    pub editor_line_number_fg: Rgba8,
    /// `editorLineNumber.activeForeground`
    pub editor_line_number_active_fg: Rgba8,
    /// `editor.lineHighlightBackground`
    pub editor_line_highlight_bg: Rgba8,
    /// `editor.selectionBackground`
    pub editor_selection_bg: Rgba8,
    /// `editorCursor.foreground`
    pub editor_cursor_fg: Rgba8,
    /// `editorError.foreground`
    pub editor_error_fg: Rgba8,
    /// `editorWarning.foreground`
    pub editor_warning_fg: Rgba8,
    /// `diffEditor.insertedLineBackground`
    pub diff_inserted_line_bg: Rgba8,
    /// `diffEditor.removedLineBackground`
    pub diff_removed_line_bg: Rgba8,
    /// `diffEditor.insertedTextBackground`
    pub diff_inserted_char_bg: Rgba8,
    /// `diffEditor.removedTextBackground`
    pub diff_removed_char_bg: Rgba8,
    /// `panel.background`
    pub panel_bg: Rgba8,
    /// `panel.border`
    pub panel_border: Rgba8,
    /// `panelTitle.activeBorder`
    pub panel_title_active_border: Rgba8,
    /// `panelTitle.activeForeground`
    pub panel_title_active_fg: Rgba8,
    /// `panelTitle.inactiveForeground`
    pub panel_title_inactive_fg: Rgba8,
    /// `statusBar.background`
    pub status_bar_bg: Rgba8,
    /// `statusBar.foreground`
    pub status_bar_fg: Rgba8,
    /// `statusBar.border`
    pub status_bar_border: Rgba8,
    /// `quickInput.background`
    pub quick_input_bg: Rgba8,
    /// `quickInput.foreground`
    pub quick_input_fg: Rgba8,
    /// `quickInputList.focusBackground`
    pub quick_input_list_focus_bg: Rgba8,
    /// `quickInputList.focusForeground`
    pub quick_input_list_focus_fg: Rgba8,
    /// `input.background`
    pub input_bg: Rgba8,
    /// `input.foreground`
    pub input_fg: Rgba8,
    /// `input.border`
    pub input_border: Rgba8,
    /// `input.placeholderForeground`
    pub input_placeholder_fg: Rgba8,
    /// `focusBorder`
    pub focus_border: Rgba8,
    /// `badge.background`
    pub badge_bg: Rgba8,
    /// `badge.foreground`
    pub badge_fg: Rgba8,
    /// `terminal.ansi*` 16-color table.
    pub terminal_ansi: [Rgba8; 16],
}

impl WorkbenchColors {
    /// Standard VS Code dark workbench fallback defaults seeded before overlaying theme JSON keys.
    #[must_use]
    pub const fn vs_dark_defaults() -> Self {
        Self::dark_modern()
    }

    /// Standard VS Code light workbench fallback defaults seeded before overlaying theme JSON keys.
    #[must_use]
    pub const fn vs_light_defaults() -> Self {
        Self::light_modern()
    }

    /// Canonical VS Code `Dark Modern` baseline tokens (`microsoft/vscode` 1.151.1, MIT).
    #[must_use]
    pub const fn dark_modern() -> Self {
        Self {
            title_bar_bg: Rgba8::rgb(0x181818),
            title_bar_fg: Rgba8::rgb(0xCCCCCC),
            title_bar_border: Rgba8::rgb(0x2B2B2B),
            activity_bar_bg: Rgba8::rgb(0x181818),
            activity_bar_fg: Rgba8::rgb(0xD7D7D7),
            activity_bar_inactive_fg: Rgba8::rgb(0x868686),
            activity_bar_active_border: Rgba8::rgb(0x0078D4),
            side_bar_bg: Rgba8::rgb(0x181818),
            side_bar_fg: Rgba8::rgb(0xCCCCCC),
            side_bar_border: Rgba8::rgb(0x2B2B2B),
            list_active_selection_bg: Rgba8::rgb(0x04395E),
            list_hover_bg: Rgba8::rgb(0x2A2D2E),
            tab_bar_bg: Rgba8::rgb(0x181818),
            tab_active_bg: Rgba8::rgb(0x1F1F1F),
            tab_active_fg: Rgba8::rgb(0xFFFFFF),
            tab_active_border_top: Rgba8::rgb(0x0078D4),
            tab_inactive_bg: Rgba8::rgb(0x181818),
            tab_inactive_fg: Rgba8::rgb(0x9D9D9D),
            tab_border: Rgba8::rgb(0x2B2B2B),
            editor_bg: Rgba8::rgb(0x1F1F1F),
            editor_fg: Rgba8::rgb(0xCCCCCC),
            editor_line_number_fg: Rgba8::rgb(0x6E7681),
            editor_line_number_active_fg: Rgba8::rgb(0xCCCCCC),
            editor_line_highlight_bg: Rgba8::rgba(0xFFFFFF0A),
            editor_selection_bg: Rgba8::rgba(0x264F78CC),
            editor_cursor_fg: Rgba8::rgb(0xAEAFAD),
            editor_error_fg: Rgba8::rgb(0xF14C4C),
            editor_warning_fg: Rgba8::rgb(0xCCA700),
            diff_inserted_line_bg: Rgba8::rgba(0x9BB95533),
            diff_removed_line_bg: Rgba8::rgba(0xFF000033),
            diff_inserted_char_bg: Rgba8::rgba(0x9CCC2C33),
            diff_removed_char_bg: Rgba8::rgba(0xFF000033),
            panel_bg: Rgba8::rgb(0x181818),
            panel_border: Rgba8::rgb(0x2B2B2B),
            panel_title_active_border: Rgba8::rgb(0x0078D4),
            panel_title_active_fg: Rgba8::rgb(0xCCCCCC),
            panel_title_inactive_fg: Rgba8::rgb(0x9D9D9D),
            status_bar_bg: Rgba8::rgb(0x181818),
            status_bar_fg: Rgba8::rgb(0xCCCCCC),
            status_bar_border: Rgba8::rgb(0x2B2B2B),
            quick_input_bg: Rgba8::rgb(0x222222),
            quick_input_fg: Rgba8::rgb(0xCCCCCC),
            quick_input_list_focus_bg: Rgba8::rgb(0x04395E),
            quick_input_list_focus_fg: Rgba8::rgb(0xFFFFFF),
            input_bg: Rgba8::rgb(0x313131),
            input_fg: Rgba8::rgb(0xCCCCCC),
            input_border: Rgba8::rgb(0x3C3C3C),
            input_placeholder_fg: Rgba8::rgb(0x989898),
            focus_border: Rgba8::rgb(0x0078D4),
            badge_bg: Rgba8::rgb(0x616161),
            badge_fg: Rgba8::rgb(0xF8F8F8),
            terminal_ansi: [
                Rgba8::rgb(0x000000),
                Rgba8::rgb(0xCD3131),
                Rgba8::rgb(0x0DBC79),
                Rgba8::rgb(0xE5E510),
                Rgba8::rgb(0x2472C8),
                Rgba8::rgb(0xBC3FBC),
                Rgba8::rgb(0x11A8CD),
                Rgba8::rgb(0xE5E5E5),
                Rgba8::rgb(0x666666),
                Rgba8::rgb(0xF14C4C),
                Rgba8::rgb(0x23D18B),
                Rgba8::rgb(0xF5F543),
                Rgba8::rgb(0x3B8EEA),
                Rgba8::rgb(0xD670D6),
                Rgba8::rgb(0x29B8DB),
                Rgba8::rgb(0xE5E5E5),
            ],
        }
    }

    /// Canonical VS Code `Light Modern` baseline tokens (`microsoft/vscode` 1.151.1, MIT).
    #[must_use]
    pub const fn light_modern() -> Self {
        Self {
            title_bar_bg: Rgba8::rgb(0xF8F8F8),
            title_bar_fg: Rgba8::rgb(0x1E1E1E),
            title_bar_border: Rgba8::rgb(0xE5E5E5),
            activity_bar_bg: Rgba8::rgb(0xF8F8F8),
            activity_bar_fg: Rgba8::rgb(0x1F1F1F),
            activity_bar_inactive_fg: Rgba8::rgb(0x616161),
            activity_bar_active_border: Rgba8::rgb(0x005FB8),
            side_bar_bg: Rgba8::rgb(0xF8F8F8),
            side_bar_fg: Rgba8::rgb(0x3B3B3B),
            side_bar_border: Rgba8::rgb(0xE5E5E5),
            list_active_selection_bg: Rgba8::rgb(0xE8E8E8),
            list_hover_bg: Rgba8::rgb(0xF2F2F2),
            tab_bar_bg: Rgba8::rgb(0xF8F8F8),
            tab_active_bg: Rgba8::rgb(0xFFFFFF),
            tab_active_fg: Rgba8::rgb(0x3B3B3B),
            tab_active_border_top: Rgba8::rgb(0x005FB8),
            tab_inactive_bg: Rgba8::rgb(0xF8F8F8),
            tab_inactive_fg: Rgba8::rgb(0x616161),
            tab_border: Rgba8::rgb(0xE5E5E5),
            editor_bg: Rgba8::rgb(0xFFFFFF),
            editor_fg: Rgba8::rgb(0x3B3B3B),
            editor_line_number_fg: Rgba8::rgb(0x6E7681),
            editor_line_number_active_fg: Rgba8::rgb(0x171184),
            editor_line_highlight_bg: Rgba8::rgba(0x0000000A),
            editor_selection_bg: Rgba8::rgba(0xADD6FFCC),
            editor_cursor_fg: Rgba8::rgb(0x000000),
            editor_error_fg: Rgba8::rgb(0xE51400),
            editor_warning_fg: Rgba8::rgb(0xBF8803),
            diff_inserted_line_bg: Rgba8::rgba(0x9BB95533),
            diff_removed_line_bg: Rgba8::rgba(0xFF000033),
            diff_inserted_char_bg: Rgba8::rgba(0x9CCC2C66),
            diff_removed_char_bg: Rgba8::rgba(0xFF000033),
            panel_bg: Rgba8::rgb(0xF8F8F8),
            panel_border: Rgba8::rgb(0xE5E5E5),
            panel_title_active_border: Rgba8::rgb(0x005FB8),
            panel_title_active_fg: Rgba8::rgb(0x3B3B3B),
            panel_title_inactive_fg: Rgba8::rgb(0x3B3B3B),
            status_bar_bg: Rgba8::rgb(0xF8F8F8),
            status_bar_fg: Rgba8::rgb(0x3B3B3B),
            status_bar_border: Rgba8::rgb(0xE5E5E5),
            quick_input_bg: Rgba8::rgb(0xF8F8F8),
            quick_input_fg: Rgba8::rgb(0x3B3B3B),
            quick_input_list_focus_bg: Rgba8::rgb(0x005FB8),
            quick_input_list_focus_fg: Rgba8::rgb(0xFFFFFF),
            input_bg: Rgba8::rgb(0xFFFFFF),
            input_fg: Rgba8::rgb(0x3B3B3B),
            input_border: Rgba8::rgb(0xCECECE),
            input_placeholder_fg: Rgba8::rgb(0x767676),
            focus_border: Rgba8::rgb(0x005FB8),
            badge_bg: Rgba8::rgb(0xCCCCCC),
            badge_fg: Rgba8::rgb(0x3B3B3B),
            terminal_ansi: [
                Rgba8::rgb(0x000000),
                Rgba8::rgb(0xCD3131),
                Rgba8::rgb(0x107C10),
                Rgba8::rgb(0x949800),
                Rgba8::rgb(0x0451A5),
                Rgba8::rgb(0xBC05BC),
                Rgba8::rgb(0x0598BC),
                Rgba8::rgb(0x555555),
                Rgba8::rgb(0x666666),
                Rgba8::rgb(0xCD3131),
                Rgba8::rgb(0x14CE14),
                Rgba8::rgb(0xB5BA00),
                Rgba8::rgb(0x0451A5),
                Rgba8::rgb(0xBC05BC),
                Rgba8::rgb(0x0598BC),
                Rgba8::rgb(0xA5A5A5),
            ],
        }
    }
}

/// Complete loaded theme ready for zero-overhead frame rendering.
#[derive(Clone, Debug)]
pub struct ThemePackage {
    /// Theme identifier (`"dark-modern"`, `"light-modern"`, etc.).
    pub id: String,
    /// Display name in `Cmd/Ctrl+K Cmd/Ctrl+T` theme picker.
    pub label: String,
    /// Whether the theme uses a dark appearance base.
    pub is_dark: bool,
    /// Resolved workbench colors.
    pub colors: WorkbenchColors,
    /// Flat `O(1)` lookup table indexed by `CaptureStyleId.0`.
    pub syntax_table: Vec<HighlightStyle>,
}

/// Pure-CPU icon representation resolved for UI chrome, files, or folders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolvedFileIcon {
    /// Vector font glyph (`codicon.ttf` or `seti.ttf`) rasterized by `cpui-render`'s `skrifa`.
    FontGlyph {
        /// Registered font family name.
        font_family: &'static str,
        /// Unicode Private Use Area codepoint.
        codepoint: char,
        /// Glyph tint color.
        color: Rgba8,
    },
    /// Cached offscreen RGBA bitmap pre-rasterized on CPU via `zeno` from an SVG icon definition.
    CpuBitmap {
        /// Key into the icon bitmap cache pool.
        cache_key: u32,
        /// Logical pixel width.
        width: u16,
        /// Logical pixel height.
        height: u16,
    },
}

/// Provider interface for Codicons UI chrome and VS Code `*-icon-theme.json` file/folder icons.
pub trait IconThemeProvider: Send + Sync {
    /// Looks up a Codicon character by canonical name (e.g. `"files"`, `"search"`, `"chevron-right"`).
    fn codicon_char(&self, name: &str) -> Option<char>;

    /// Resolves the icon for a file given its basename, extension, and detected language.
    fn resolve_file_icon(
        &self,
        file_name: &str,
        ext: Option<&str>,
        lang: LanguageId,
    ) -> ResolvedFileIcon;

    /// Resolves the icon for a folder given its name and expansion state.
    fn resolve_folder_icon(&self, folder_name: &str, expanded: bool) -> ResolvedFileIcon;
}

/// Strips JSONC `//` line comments, `/* ... */` block comments, and trailing commas before `}` or `]`
/// while preserving string literals verbatim.
#[must_use]
pub fn strip_jsonc(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut no_comments = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            no_comments.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                no_comments.push(bytes[i + 1] as char);
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }

        if b == b'"' {
            in_string = true;
            no_comments.push('"');
            i += 1;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    no_comments.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else {
            let ch = input[i..].chars().next().unwrap_or('\0');
            no_comments.push(ch);
            i += ch.len_utf8();
        }
    }

    // Second pass: remove trailing commas outside string literals.
    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let mut idx = 0;
    let mut in_str = false;
    while idx < chars.len() {
        let c = chars[idx];
        if in_str {
            out.push(c);
            if c == '\\' && idx + 1 < chars.len() {
                out.push(chars[idx + 1]);
                idx += 2;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            idx += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
            idx += 1;
            continue;
        }
        if c == ',' {
            let mut look = idx + 1;
            while look < chars.len() && chars[look].is_whitespace() {
                look += 1;
            }
            if look < chars.len() && (chars[look] == '}' || chars[look] == ']') {
                idx += 1;
                continue;
            }
        }
        out.push(c);
        idx += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::{DrawSettings, OutlinePen};
    use skrifa::{FontRef, MetadataProvider};
    use zeno::{Command, Format, Mask, Origin, Point, Transform};

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock valid")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[derive(Default)]
    struct ZenoPen {
        commands: Vec<Command>,
        signed_area_twice: f64,
        last: Point,
        start: Point,
    }

    impl OutlinePen for ZenoPen {
        fn move_to(&mut self, x: f32, y: f32) {
            let p = Point::new(x, y);
            self.last = p;
            self.start = p;
            self.commands.push(Command::MoveTo(p));
        }

        fn line_to(&mut self, x: f32, y: f32) {
            let p = Point::new(x, y);
            self.signed_area_twice +=
                f64::from(self.last.x) * f64::from(p.y) - f64::from(p.x) * f64::from(self.last.y);
            self.last = p;
            self.commands.push(Command::LineTo(p));
        }

        fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
            let c = Point::new(cx0, cy0);
            let p = Point::new(x, y);
            self.signed_area_twice +=
                f64::from(self.last.x) * f64::from(p.y) - f64::from(p.x) * f64::from(self.last.y);
            self.last = p;
            self.commands.push(Command::QuadTo(c, p));
        }

        fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
            let c0 = Point::new(cx0, cy0);
            let c1 = Point::new(cx1, cy1);
            let p = Point::new(x, y);
            self.signed_area_twice +=
                f64::from(self.last.x) * f64::from(p.y) - f64::from(p.x) * f64::from(self.last.y);
            self.last = p;
            self.commands.push(Command::CurveTo(c0, c1, p));
        }

        fn close(&mut self) {
            self.signed_area_twice += f64::from(self.last.x) * f64::from(self.start.y)
                - f64::from(self.start.x) * f64::from(self.last.y);
            self.last = self.start;
            self.commands.push(Command::Close);
        }
    }

    fn verify_glyph_rasterizes(font_bytes: &[u8], codepoint: char, label: &str) {
        let font = FontRef::new(font_bytes).expect("valid embedded TTF");
        let gid = font
            .charmap()
            .map(codepoint)
            .unwrap_or_else(|| panic!("missing glyph for {label} (U+{:04X})", codepoint as u32));
        assert_ne!(gid.to_u32(), 0, "glyph id must be non-zero for {label}");

        let outlines = font.outline_glyphs();
        let glyph = outlines
            .get(gid)
            .unwrap_or_else(|| panic!("missing outline for {label}"));

        let mut pen = ZenoPen::default();
        glyph
            .draw(DrawSettings::unhinted(Size::new(24.0), LocationRef::default()), &mut pen)
            .unwrap_or_else(|e| panic!("failed to draw outline for {label}: {e:?}"));

        assert!(!pen.commands.is_empty(), "empty outline commands for {label}");
        assert!(
            pen.signed_area_twice.abs() > 1.0,
            "degenerate contour winding for {label}: area2={}",
            pen.signed_area_twice
        );

        let bounds = zeno::bounds(&pen.commands, zeno::Fill::NonZero, None);
        assert!(!bounds.is_empty(), "empty bounds for {label}");

        let transform = Transform::translation(-bounds.min.x + 2.0, -bounds.min.y + 2.0);
        let width = (bounds.width().ceil() as u32 + 4).max(1);
        let height = (bounds.height().ceil() as u32 + 4).max(1);
        let mut mask = vec![0u8; (width * height) as usize];
        Mask::new(&pen.commands)
            .format(Format::Alpha)
            .origin(Origin::TopLeft)
            .transform(Some(transform))
            .size(width, height)
            .render_into(&mut mask, None);

        let non_zero = mask.iter().filter(|&&a| a > 0).count();
        assert!(non_zero > 0, "empty rasterized alpha mask for {label}");
    }

    #[test]
    fn parses_vscode_hex_colors_and_dark_modern_tokens() {
        assert_eq!(Rgba8::parse_vscode_hex("#181818"), Some(Rgba8::rgb(0x181818)));
        assert_eq!(Rgba8::parse_vscode_hex("#0078D4"), Some(Rgba8::rgb(0x0078D4)));
        assert_eq!(Rgba8::parse_vscode_hex("#fff"), Some(Rgba8::rgb(0xFFFFFF)));
        assert_eq!(
            Rgba8::parse_vscode_hex("#264F78CC"),
            Some(Rgba8::rgba(0x264F78CC))
        );

        let dark = WorkbenchColors::dark_modern();
        assert_eq!(dark.title_bar_bg.to_rgb_u32(), 0x181818);
        assert_eq!(dark.editor_bg.to_rgb_u32(), 0x1F1F1F);
        assert_eq!(dark.activity_bar_active_border.to_rgb_u32(), 0x0078D4);
    }

    #[test]
    fn strips_jsonc_comments_and_trailing_commas_safely() {
        let raw = r#"{
            // Line comment with "quotes"
            "url": "https://example.com//not-a-comment/*still-string*/",
            /* Block comment
               across lines */
            "items": [1, 2, ],
        }"#;
        let cleaned = strip_jsonc(raw);
        assert!(cleaned.contains(r#""url": "https://example.com//not-a-comment/*still-string*/""#));
        assert!(cleaned.contains(r#""items": [1, 2 ]"#));
    }

    #[test]
    fn builtin_themes_match_merged_json_and_syntax_colors() {
        let dark = ThemePackage::dark_modern();
        assert_eq!(dark.id, "dark-modern");
        assert_eq!(dark.label, "Dark Modern");
        assert!(dark.is_dark);
        assert_eq!(dark.colors, WorkbenchColors::dark_modern());

        let light = ThemePackage::light_modern();
        assert_eq!(light.id, "light-modern");
        assert_eq!(light.label, "Light Modern");
        assert!(!light.is_dark);
        assert_eq!(light.colors.tab_inactive_fg, Rgba8::rgb(0x616161));
        assert_eq!(light.colors, WorkbenchColors::light_modern());

        // M1-AC1 exact Dark Modern syntax highlight assertions
        assert_eq!(
            dark.style_for(SyntaxCapture::from_capture_name("comment")).fg,
            Some(Rgba8::rgb(0x6A9955))
        );
        assert_eq!(
            dark.style_for(SyntaxCapture::from_capture_name("keyword")).fg,
            Some(Rgba8::rgb(0x569CD6))
        );
        assert_eq!(
            dark.style_for(SyntaxCapture::from_capture_name("keyword.control"))
                .fg,
            Some(Rgba8::rgb(0xC586C0))
        );
        assert_eq!(
            dark.style_for(SyntaxCapture::from_capture_name("function")).fg,
            Some(Rgba8::rgb(0xDCDCAA))
        );
        assert_eq!(
            dark.style_for(SyntaxCapture::from_capture_name("type")).fg,
            Some(Rgba8::rgb(0x4EC9B0))
        );
        assert_eq!(
            dark.style_for(SyntaxCapture::from_capture_name("string")).fg,
            Some(Rgba8::rgb(0xCE9178))
        );
        assert_eq!(
            dark.style_for(SyntaxCapture::from_capture_name("number")).fg,
            Some(Rgba8::rgb(0xB5CEA8))
        );
        assert_eq!(
            dark.style_for(SyntaxCapture::from_capture_name("variable")).fg,
            Some(Rgba8::rgb(0x9CDCFE))
        );
        assert_eq!(
            dark.style_for(SyntaxCapture::from_capture_name("constant")).fg,
            Some(Rgba8::rgb(0x4FC1FF))
        );

        let registry = ThemeRegistry::with_builtins();
        assert_eq!(registry.all().len(), 2);
        assert_eq!(registry.all()[0].id, "dark-modern");
        assert_eq!(registry.all()[1].id, "light-modern");
        assert!(registry.get("dark-modern").is_some());
        assert!(registry.get("light-modern").is_some());
    }

    #[test]
    fn theme_loader_handles_recursive_includes_cycles_and_user_dir() {
        let dir = unique_temp_dir("rscode_theme_loader");
        fs::write(
            dir.join("base.json"),
            r##"{
                "type": "light",
                "colors": { "editor.background": "#FAFAFA", "sideBar.border": "#DCDCDC" },
                "tokenColors": [
                    { "scope": "comment", "settings": { "foreground": "#777777", "fontStyle": "italic" } }
                ]
            }"##,
        )
        .unwrap();
        fs::write(
            dir.join("child.jsonc"),
            r##"{
                // Inherits light type from base
                "name": "Custom Light",
                "include": "./base.json",
                "colors": { "editor.background": "#FFFFFF", },
                "tokenColors": [
                    { "scope": "keyword", "settings": { "foreground": "#0000FF", "fontStyle": "bold" } },
                ],
                "semanticTokenColors": {
                    "function": "#AA00AA"
                }
            }"##,
        )
        .unwrap();

        let loaded = ThemePackage::load_from_path(&dir.join("child.jsonc")).unwrap();
        assert!(!loaded.is_dark);
        assert_eq!(loaded.label, "Custom Light");
        assert_eq!(loaded.colors.editor_bg, Rgba8::rgb(0xFFFFFF));
        assert_eq!(loaded.colors.side_bar_border, Rgba8::rgb(0xDCDCDC));
        let comment = loaded.style_for(SyntaxCapture::Comment.style_id());
        assert_eq!(comment.fg, Some(Rgba8::rgb(0x777777)));
        assert!(comment.italic);
        let keyword = loaded.style_for(SyntaxCapture::Keyword.style_id());
        assert_eq!(keyword.fg, Some(Rgba8::rgb(0x0000FF)));
        assert!(keyword.bold);
        assert_eq!(
            loaded.style_for(SyntaxCapture::Function.style_id()).fg,
            Some(Rgba8::rgb(0xAA00AA))
        );

        let mut registry = ThemeRegistry::with_builtins();
        let count = registry.load_user_themes_dir(&dir);
        assert_eq!(count, 2);
        assert!(registry.get("child").is_some());

        // Cycle detection
        fs::write(dir.join("a.json"), r#"{ "include": "./b.json" }"#).unwrap();
        fs::write(dir.join("b.json"), r#"{ "include": "./a.json" }"#).unwrap();
        assert!(matches!(
            ThemePackage::load_from_path(&dir.join("a.json")),
            Err(ThemeError::IncludeCycle(_))
        ));

        // Missing include
        fs::write(dir.join("broken.json"), r#"{ "include": "./nope.json" }"#).unwrap();
        assert!(matches!(
            ThemePackage::load_from_path(&dir.join("broken.json")),
            Err(ThemeError::IncludeNotFound(_))
        ));

        // In-memory include without resolver
        assert!(matches!(
            ThemeLoader::load_from_jsonc("mem", r#"{ "include": "./base.json" }"#),
            Err(ThemeError::MissingIncludeResolver(_))
        ));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn seti_and_codicon_fonts_rasterize_key_glyphs_via_skrifa_and_zeno() {
        let icons = VsCodeIconTheme::builtin();
        let codicon_names = [
            "files",
            "search",
            "source-control",
            "settings-gear",
            "chevron-right",
            "chevron-down",
            "close",
            "split-horizontal",
            "terminal",
            "error",
            "warning",
            "git-branch",
        ];
        for name in codicon_names {
            let ch = icons
                .codicon_char(name)
                .unwrap_or_else(|| panic!("missing codicon `{name}`"));
            verify_glyph_rasterizes(CODICON_TTF_BYTES, ch, name);
        }

        let file_cases = [
            ("main.rs", Some("rs"), LanguageId::Rust),
            ("app.ts", Some("ts"), LanguageId::TypeScript),
            ("config.json", Some("json"), LanguageId::Json),
            ("Cargo.toml", Some("toml"), LanguageId::Toml),
            ("README.md", Some("md"), LanguageId::Markdown),
        ];
        for (name, ext, lang) in file_cases {
            match icons.resolve_file_icon(name, ext, lang) {
                ResolvedFileIcon::FontGlyph {
                    font_family,
                    codepoint,
                    ..
                } => {
                    assert_eq!(font_family, SETI_FONT_FAMILY, "expected seti glyph for {name}");
                    verify_glyph_rasterizes(SETI_TTF_BYTES, codepoint, name);
                }
                other => panic!("expected FontGlyph for {name}, got {other:?}"),
            }
        }

        // Folder fallback to Codicons when Seti omits folder icons.
        assert_eq!(
            icons.resolve_folder_icon("src", false),
            ResolvedFileIcon::FontGlyph {
                font_family: CODICON_FONT_FAMILY,
                codepoint: icons.codicon_char("folder").unwrap(),
                color: Rgba8::rgb(0xC5C5C5),
            }
        );
        assert_eq!(
            icons.resolve_folder_icon("src", true),
            ResolvedFileIcon::FontGlyph {
                font_family: CODICON_FONT_FAMILY,
                codepoint: icons.codicon_char("folder-opened").unwrap(),
                color: Rgba8::rgb(0xC5C5C5),
            }
        );
    }

    #[test]
    fn custom_svg_icon_theme_rasterizes_and_caches_cpu_bitmaps() {
        let dir = unique_temp_dir("rscode_svg_icons");
        fs::write(
            dir.join("rust.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
                <rect x="1" y="1" width="22" height="22" rx="4" fill="#1E1E2E"/>
                <circle cx="12" cy="12" r="7" fill="#FAB387" opacity="0.9"/>
                <path d="M9 9 H15 V11 H11 V15 H9 Z" fill="#FFFFFF"/>
            </svg>"##,
        )
        .unwrap();
        fs::write(
            dir.join("rust-light.svg"),
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">
                <path d="M2 2 H14 V14 H2 Z" fill="#D20F39"/>
            </svg>"##,
        )
        .unwrap();

        let icon_theme_json = r#"{
            // Catppuccin/Material-style SVG icon theme fixture
            "iconDefinitions": {
                "rust_dark": { "iconPath": "./rust.svg" },
                "rust_light": { "iconPath": "./rust-light.svg" },
                "test_ts": { "iconPath": "./rust.svg" },
            },
            "fileExtensions": {
                "rs": "rust_dark",
                "test.ts": "test_ts",
            },
            "light": {
                "fileExtensions": {
                    "rs": "rust_light",
                }
            }
        }"#;

        let mut cache = SvgIconCache::new();
        let dark_icons = VsCodeIconTheme::from_icon_theme_jsonc(
            icon_theme_json,
            Some(&dir),
            true,
            Some(&mut cache),
        )
        .unwrap();

        let first = dark_icons.resolve_file_icon("lib.rs", Some("rs"), LanguageId::Rust);
        let compound = dark_icons.resolve_file_icon("math.test.ts", Some("ts"), LanguageId::TypeScript);
        let (key_dark, key_compound) = match (first, compound) {
            (
                ResolvedFileIcon::CpuBitmap {
                    cache_key: k1,
                    width,
                    height,
                },
                ResolvedFileIcon::CpuBitmap { cache_key: k2, .. },
            ) => {
                assert!(width > 0 && height > 0);
                (k1, k2)
            }
            other => panic!("expected CpuBitmap icons, got {other:?}"),
        };
        assert_eq!(
            key_dark, key_compound,
            "identical SVG iconPath should reuse cached bitmap key"
        );
        let bmp = cache.get(key_dark).expect("bitmap cached");
        assert!(
            bmp.rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0 && px[3] < 255),
            "expected anti-aliased edge pixels in rasterized SVG"
        );
        assert!(
            bmp.rgba.as_chunks::<4>().0.iter().any(|px| px[0] > 180 && px[1] > 120),
            "expected blended foreground pixels in multi-path SVG"
        );

        let light_icons = VsCodeIconTheme::from_icon_theme_jsonc(
            icon_theme_json,
            Some(&dir),
            false,
            Some(&mut cache),
        )
        .unwrap();
        match light_icons.resolve_file_icon("lib.rs", Some("rs"), LanguageId::Rust) {
            ResolvedFileIcon::CpuBitmap { cache_key, .. } => {
                assert_ne!(cache_key, key_dark, "light override should select rust-light.svg");
                assert!(cache.get(cache_key).is_some());
            }
            other => panic!("expected CpuBitmap for light override, got {other:?}"),
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
