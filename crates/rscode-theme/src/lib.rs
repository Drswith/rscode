//! VS Code color theme structures, JSONC preprocessor, and pure-CPU icon theme contracts.

#![forbid(unsafe_code)]

use rscode_syntax::LanguageId;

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

/// Typed color palette covering all 6 VS Code Workbench zones, Editor/Diff canvas, and ANSI 16 colors.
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
    /// `panel.background`
    pub panel_bg: Rgba8,
    /// `panel.border`
    pub panel_border: Rgba8,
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
    /// `terminal.ansi*` 16-color table.
    pub terminal_ansi: [Rgba8; 16],
}

impl WorkbenchColors {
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
            editor_bg: Rgba8::rgb(0x1F1F1F),
            editor_fg: Rgba8::rgb(0xCCCCCC),
            editor_line_number_fg: Rgba8::rgb(0x6E7681),
            editor_line_number_active_fg: Rgba8::rgb(0xCCCCCC),
            editor_line_highlight_bg: Rgba8::rgba(0xFFFFFF0A),
            editor_selection_bg: Rgba8::rgba(0x264F78CC),
            editor_cursor_fg: Rgba8::rgb(0xAEAFAD),
            panel_bg: Rgba8::rgb(0x181818),
            panel_border: Rgba8::rgb(0x2B2B2B),
            status_bar_bg: Rgba8::rgb(0x181818),
            status_bar_fg: Rgba8::rgb(0xCCCCCC),
            status_bar_border: Rgba8::rgb(0x2B2B2B),
            quick_input_bg: Rgba8::rgb(0x222222),
            quick_input_fg: Rgba8::rgb(0xCCCCCC),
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
            tab_inactive_fg: Rgba8::rgb(0x868686),
            editor_bg: Rgba8::rgb(0xFFFFFF),
            editor_fg: Rgba8::rgb(0x3B3B3B),
            editor_line_number_fg: Rgba8::rgb(0x6E7681),
            editor_line_number_active_fg: Rgba8::rgb(0x171184),
            editor_line_highlight_bg: Rgba8::rgba(0x0000000A),
            editor_selection_bg: Rgba8::rgba(0xADD6FFCC),
            editor_cursor_fg: Rgba8::rgb(0x000000),
            panel_bg: Rgba8::rgb(0xF8F8F8),
            panel_border: Rgba8::rgb(0xE5E5E5),
            status_bar_bg: Rgba8::rgb(0xF8F8F8),
            status_bar_fg: Rgba8::rgb(0x3B3B3B),
            status_bar_border: Rgba8::rgb(0xE5E5E5),
            quick_input_bg: Rgba8::rgb(0xF8F8F8),
            quick_input_fg: Rgba8::rgb(0x3B3B3B),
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
            // Preserve UTF-8 scalar intact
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
}
