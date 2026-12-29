//! VS Code color theme structures, JSONC preprocessor, recursive loader,
//! Modern UI contrast fallback derivation, runtime customization overlays,
//! and pure-CPU icon pipeline.

#![forbid(unsafe_code)]

mod color;
mod high_contrast;
mod icons;
mod loader;
mod overlay;
mod syntax;
mod tokens;

pub use color::{Rgba8, strip_jsonc};
pub use icons::{RgbaBitmap, SvgIconCache, VsCodeIconTheme};
pub use loader::{ThemeError, ThemeLoader, ThemeRegistry};
pub use syntax::SyntaxCapture;
pub use tokens::{
    BreadcrumbTokens, ButtonAndToolbarTokens, CommandCenterTokens, DropdownTokens, FallbackSources,
    HighlightStyle, InputTokens, KeybindingLabelTokens, MenuTokens, ModernUiInputs, NotificationTokens,
    WidgetAndSurfaceTokens, WorkbenchColors, derive_modern_ui_tokens,
};

use rscode_syntax::LanguageId;

/// Registered font family name for embedded VS Code Codicons.
pub const CODICON_FONT_FAMILY: &str = "codicon";
/// Registered font family name for embedded VS Code Seti file icons.
pub const SETI_FONT_FAMILY: &str = "seti";
/// Embedded TrueType bytes for `codicon.ttf` (`microsoft/vscode` 1.151.1, MIT).
pub const CODICON_TTF_BYTES: &[u8] = include_bytes!("../assets/icons/codicon.ttf");
/// Embedded TrueType bytes for `seti.ttf` unpacked from `seti.woff` (`microsoft/vscode` 1.151.1, MIT).
pub const SETI_TTF_BYTES: &[u8] = include_bytes!("../assets/icons/seti.ttf");

/// Complete loaded theme ready for zero-overhead frame rendering.
#[derive(Clone, Debug)]
pub struct ThemePackage {
    /// Theme identifier (`"dark-2026"`, `"light-2026"`, `"dark-modern"`, `"light-modern"`, etc.).
    pub id: String,
    /// Display name in `Cmd/Ctrl+K Cmd/Ctrl+T` theme picker.
    pub label: String,
    /// Whether the theme uses a dark appearance base.
    pub is_dark: bool,
    /// Resolved workbench colors.
    pub colors: WorkbenchColors,
    pub(crate) default_editor_bg: Rgba8,
    pub(crate) explicit_panel_bg: bool,
    pub(crate) connected_tabs_override: Option<Rgba8>,
    pub(crate) high_contrast: Option<high_contrast::HighContrast>,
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
    ///
    /// Returns `None` when the active icon theme defines no folder icon mapping
    /// (e.g. default `vs-seti-icon-theme.json`, where Explorer shows only `▸`/`▾` arrows).
    fn resolve_folder_icon(&self, folder_name: &str, expanded: bool) -> Option<ResolvedFileIcon>;

    /// Returns `true` when the active icon theme defines any folder icon mapping.
    fn has_folder_icons(&self) -> bool {
        false
    }

    /// Returns `true` when the active icon theme hides Explorer twistie arrows (`hidesExplorerArrows`).
    fn hides_explorer_arrows(&self) -> bool {
        false
    }
}
