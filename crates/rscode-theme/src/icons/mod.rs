//! Pure-CPU Codicon/Seti icon theme resolver and `zeno`-backed SVG raster cache.

mod svg;

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use rscode_syntax::LanguageId;
use serde::Deserialize;

use crate::{
    CODICON_FONT_FAMILY, IconThemeProvider, ResolvedFileIcon, Rgba8, SETI_FONT_FAMILY, ThemeError,
    strip_jsonc,
};
use svg::rasterize_svg;

const CODICON_MAPPING_JSON: &str = include_str!("../../assets/icons/codicon_mapping.json");
const SETI_ICON_THEME_JSON: &str = include_str!("../../assets/icons/vs-seti-icon-theme.json");

const DEFAULT_SVG_RASTER_SIZE: u16 = 32;

/// Non-premultiplied RGBA bitmap rasterized once on CPU from an SVG icon definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaBitmap {
    /// Pixel width.
    pub width: u16,
    /// Pixel height.
    pub height: u16,
    /// Row-major non-premultiplied RGBA8 pixels (`width * height * 4` bytes).
    pub rgba: Arc<[u8]>,
}

/// CPU-side cache mapping `ResolvedFileIcon::CpuBitmap::cache_key` to pre-rasterized RGBA bitmaps.
#[derive(Clone, Debug, Default)]
pub struct SvgIconCache {
    bitmaps: HashMap<u32, RgbaBitmap>,
    key_by_source: HashMap<String, u32>,
    next_key: u32,
}

impl SvgIconCache {
    /// Creates an empty SVG bitmap cache.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bitmaps: HashMap::new(),
            key_by_source: HashMap::new(),
            next_key: 1,
        }
    }

    /// Returns a cached bitmap by `cache_key` in `O(1)` time without any parsing or rasterization.
    #[must_use]
    pub fn get(&self, cache_key: u32) -> Option<&RgbaBitmap> {
        self.bitmaps.get(&cache_key)
    }

    /// Returns the number of cached SVG bitmaps.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bitmaps.len()
    }

    /// Returns `true` if no bitmaps have been cached yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bitmaps.is_empty()
    }

    /// Rasterizes `svg` into a `size x size` non-premultiplied RGBA bitmap and caches it under `source_id`.
    ///
    /// Repeated calls with the same `source_id` reuse the existing `cache_key` without re-rasterizing.
    pub fn insert_svg(&mut self, source_id: &str, svg: &str, size: u16) -> Option<u32> {
        if let Some(&existing) = self.key_by_source.get(source_id) {
            return Some(existing);
        }
        let bitmap = rasterize_svg(svg, size, false)?;
        let key = self.next_key;
        self.next_key = self.next_key.checked_add(1)?;
        self.bitmaps.insert(key, bitmap);
        self.key_by_source.insert(source_id.to_string(), key);
        Some(key)
    }

    /// Inserts a pre-rasterized RGBA bitmap produced on a background worker under `key`.
    pub fn insert_cached(&mut self, key: u32, bitmap: RgbaBitmap) {
        self.bitmaps.insert(key, bitmap);
        if key >= self.next_key {
            self.next_key = key.saturating_add(1);
        }
    }

    /// Loads `path` from disk and caches its rasterized RGBA bitmap.
    pub fn insert_svg_path(&mut self, path: &Path, size: u16) -> Option<u32> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let key_str = format!("{}@{size}", canonical.display());
        if let Some(&existing) = self.key_by_source.get(&key_str) {
            return Some(existing);
        }
        let svg = fs::read_to_string(&canonical).ok()?;
        self.insert_svg(&key_str, &svg, size)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIconTheme {
    #[serde(default)]
    icon_definitions: HashMap<String, RawIconDefinition>,
    file: Option<String>,
    folder: Option<String>,
    folder_expanded: Option<String>,
    #[serde(default)]
    file_extensions: HashMap<String, String>,
    #[serde(default)]
    file_names: HashMap<String, String>,
    #[serde(default)]
    language_ids: HashMap<String, String>,
    #[serde(default)]
    folder_names: HashMap<String, String>,
    #[serde(default)]
    folder_names_expanded: HashMap<String, String>,
    #[serde(default)]
    hides_explorer_arrows: bool,
    light: Option<RawIconOverrides>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIconOverrides {
    file: Option<String>,
    folder: Option<String>,
    folder_expanded: Option<String>,
    #[serde(default)]
    file_extensions: HashMap<String, String>,
    #[serde(default)]
    file_names: HashMap<String, String>,
    #[serde(default)]
    language_ids: HashMap<String, String>,
    #[serde(default)]
    folder_names: HashMap<String, String>,
    #[serde(default)]
    folder_names_expanded: HashMap<String, String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIconDefinition {
    font_character: Option<String>,
    font_color: Option<String>,
    icon_path: Option<String>,
}

/// VS Code `*-icon-theme.json` implementation backed by embedded Codicons, Seti, and optional SVG bitmaps.
#[derive(Clone, Debug)]
pub struct VsCodeIconTheme {
    codicons: HashMap<String, char>,
    icon_definitions: HashMap<String, ResolvedFileIcon>,
    default_file: Option<String>,
    default_folder: Option<String>,
    default_folder_expanded: Option<String>,
    file_extensions: HashMap<String, String>,
    file_names: HashMap<String, String>,
    language_ids: HashMap<String, String>,
    folder_names: HashMap<String, String>,
    folder_names_expanded: HashMap<String, String>,
    hides_explorer_arrows: bool,
    is_dark: bool,
}

impl VsCodeIconTheme {
    /// Loads the built-in Codicon + Seti icon theme configured for dark appearance.
    #[must_use]
    pub fn builtin() -> Self {
        Self::builtin_for_appearance(true)
    }

    /// Loads the built-in Codicon + Seti icon theme for dark (`true`) or light (`false`) appearance.
    #[must_use]
    pub fn builtin_for_appearance(is_dark: bool) -> Self {
        Self::from_icon_theme_jsonc(SETI_ICON_THEME_JSON, None, is_dark, None)
            .expect("embedded vs-seti-icon-theme.json must always parse cleanly")
    }

    /// Parses a VS Code `*-icon-theme.json` JSONC document into a ready-to-query icon provider.
    ///
    /// When `svg_cache` and `base_dir` are provided, any `iconPath` SVG entries are rasterized once
    /// into `svg_cache` and stored as [`ResolvedFileIcon::CpuBitmap`].
    pub fn from_icon_theme_jsonc(
        jsonc: &str,
        base_dir: Option<&Path>,
        is_dark: bool,
        mut svg_cache: Option<&mut SvgIconCache>,
    ) -> Result<Self, ThemeError> {
        let stripped = strip_jsonc(jsonc);
        let raw: RawIconTheme = serde_json::from_str(&stripped)?;
        let codicons = load_codicon_mapping();

        let fallback_fg = if is_dark {
            Rgba8::rgb(0xCCCCCC)
        } else {
            Rgba8::rgb(0x424242)
        };

        let mut icon_definitions = HashMap::with_capacity(raw.icon_definitions.len());
        for (def_id, def) in raw.icon_definitions {
            if let Some(ch_str) = def.font_character
                && let Some(codepoint) = parse_font_character(&ch_str)
            {
                let color = def
                    .font_color
                    .as_deref()
                    .and_then(Rgba8::parse_vscode_hex)
                    .unwrap_or(fallback_fg);
                icon_definitions.insert(
                    def_id,
                    ResolvedFileIcon::FontGlyph {
                        font_family: SETI_FONT_FAMILY,
                        codepoint,
                        color,
                    },
                );
            } else if let Some(rel_path) = def.icon_path
                && let Some(dir) = base_dir
                && let Some(cache) = svg_cache.as_deref_mut()
            {
                let full_path = dir.join(&rel_path);
                if let Some(cache_key) = cache.insert_svg_path(&full_path, DEFAULT_SVG_RASTER_SIZE)
                {
                    icon_definitions.insert(
                        def_id,
                        ResolvedFileIcon::CpuBitmap {
                            cache_key,
                            width: DEFAULT_SVG_RASTER_SIZE,
                            height: DEFAULT_SVG_RASTER_SIZE,
                        },
                    );
                }
            }
        }

        let mut default_file = raw.file;
        let mut default_folder = raw.folder;
        let mut default_folder_expanded = raw.folder_expanded;
        let mut file_extensions: HashMap<String, String> = raw
            .file_extensions
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect();
        let mut file_names: HashMap<String, String> = raw
            .file_names
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect();
        let mut language_ids: HashMap<String, String> = raw
            .language_ids
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect();
        let mut folder_names: HashMap<String, String> = raw
            .folder_names
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect();
        let mut folder_names_expanded: HashMap<String, String> = raw
            .folder_names_expanded
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect();

        if !is_dark
            && let Some(light) = raw.light
        {
            if light.file.is_some() {
                default_file = light.file;
            }
            if light.folder.is_some() {
                default_folder = light.folder;
            }
            if light.folder_expanded.is_some() {
                default_folder_expanded = light.folder_expanded;
            }
            for (k, v) in light.file_extensions {
                file_extensions.insert(k.to_ascii_lowercase(), v);
            }
            for (k, v) in light.file_names {
                file_names.insert(k.to_ascii_lowercase(), v);
            }
            for (k, v) in light.language_ids {
                language_ids.insert(k.to_ascii_lowercase(), v);
            }
            for (k, v) in light.folder_names {
                folder_names.insert(k.to_ascii_lowercase(), v);
            }
            for (k, v) in light.folder_names_expanded {
                folder_names_expanded.insert(k.to_ascii_lowercase(), v);
            }
        }

        Ok(Self {
            codicons,
            icon_definitions,
            default_file,
            default_folder,
            default_folder_expanded,
            file_extensions,
            file_names,
            language_ids,
            folder_names,
            folder_names_expanded,
            hides_explorer_arrows: raw.hides_explorer_arrows,
            is_dark,
        })
    }

    fn fallback_codicon(&self, name: &str) -> ResolvedFileIcon {
        let codepoint = self.codicon_char(name).unwrap_or('\u{ea7b}');
        let color = if self.is_dark {
            Rgba8::rgb(0xC5C5C5)
        } else {
            Rgba8::rgb(0x424242)
        };
        ResolvedFileIcon::FontGlyph {
            font_family: CODICON_FONT_FAMILY,
            codepoint,
            color,
        }
    }

    fn lookup_def(&self, def_id: &str) -> Option<ResolvedFileIcon> {
        self.icon_definitions.get(def_id).copied()
    }
}

fn with_ascii_lowercase<R>(s: &str, f: impl FnOnce(&str) -> R) -> R {
    if !s.bytes().any(|b| b.is_ascii_uppercase()) {
        return f(s);
    }
    if s.len() <= 128 {
        let mut buf = [0_u8; 128];
        buf[..s.len()].copy_from_slice(s.as_bytes());
        buf[..s.len()].make_ascii_lowercase();
        let lowered = std::str::from_utf8(&buf[..s.len()]).expect("ASCII lower preserves UTF-8");
        f(lowered)
    } else {
        let owned = s.to_ascii_lowercase();
        f(&owned)
    }
}

impl IconThemeProvider for VsCodeIconTheme {
    fn codicon_char(&self, name: &str) -> Option<char> {
        self.codicons.get(name).copied()
    }

    fn resolve_file_icon(
        &self,
        file_name: &str,
        ext: Option<&str>,
        lang: LanguageId,
    ) -> ResolvedFileIcon {
        with_ascii_lowercase(file_name, |lower_name| {
            // 1. Exact file name (case-insensitive).
            if let Some(def_id) = self.file_names.get(lower_name)
                && let Some(icon) = self.lookup_def(def_id)
            {
                return icon;
            }

            // 2. Longest compound or single file extension from `file_name`.
            let mut search_from = 0usize;
            while let Some(dot_rel) = lower_name[search_from..].find('.') {
                let dot_idx = search_from + dot_rel;
                let candidate = &lower_name[dot_idx + 1..];
                if !candidate.is_empty()
                    && let Some(def_id) = self.file_extensions.get(candidate)
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return icon;
                }
                search_from = dot_idx + 1;
            }

            // Explicit `ext` fallback if caller passed it separately from `file_name`.
            if let Some(ext_str) = ext {
                let trimmed = ext_str.trim_start_matches('.');
                let found = with_ascii_lowercase(trimmed, |normalized| {
                    self.file_extensions
                        .get(normalized)
                        .and_then(|def_id| self.lookup_def(def_id))
                });
                if let Some(icon) = found {
                    return icon;
                }
            }

            // 3. VS Code languageId mapping.
            if let Some(def_id) = self.language_ids.get(lang.vscode_id())
                && let Some(icon) = self.lookup_def(def_id)
            {
                return icon;
            }

            // 4. Default file definition or Codicon fallback.
            if let Some(def_id) = &self.default_file
                && let Some(icon) = self.lookup_def(def_id)
            {
                return icon;
            }

            self.fallback_codicon("file")
        })
    }

    fn resolve_folder_icon(&self, folder_name: &str, expanded: bool) -> Option<ResolvedFileIcon> {
        with_ascii_lowercase(folder_name, |lower| {
            if expanded {
                if let Some(def_id) = self.folder_names_expanded.get(lower)
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return Some(icon);
                }
                if let Some(def_id) = &self.default_folder_expanded
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return Some(icon);
                }
                if let Some(def_id) = self.folder_names.get(lower)
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return Some(icon);
                }
                if let Some(def_id) = &self.default_folder
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return Some(icon);
                }
                None
            } else {
                if let Some(def_id) = self.folder_names.get(lower)
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return Some(icon);
                }
                if let Some(def_id) = &self.default_folder
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return Some(icon);
                }
                None
            }
        })
    }

    fn has_folder_icons(&self) -> bool {
        self.default_folder.is_some()
            || self.default_folder_expanded.is_some()
            || !self.folder_names.is_empty()
            || !self.folder_names_expanded.is_empty()
    }

    fn hides_explorer_arrows(&self) -> bool {
        self.hides_explorer_arrows
    }
}

fn load_codicon_mapping() -> HashMap<String, char> {
    static CACHED: std::sync::OnceLock<HashMap<String, char>> = std::sync::OnceLock::new();
    CACHED
        .get_or_init(|| {
            let raw: HashMap<String, u32> =
                serde_json::from_str(CODICON_MAPPING_JSON).expect("embedded codicon_mapping.json valid");
            raw.into_iter()
                .filter_map(|(k, cp)| char::from_u32(cp).map(|c| (k, c)))
                .collect()
        })
        .clone()
}

fn parse_font_character(raw: &str) -> Option<char> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed
        .strip_prefix("\\u")
        .or_else(|| trimmed.strip_prefix("\\U"))
        .or_else(|| trimmed.strip_prefix('\\'))
    {
        let cp = u32::from_str_radix(hex, 16).ok()?;
        char::from_u32(cp)
    } else {
        let mut chars = trimmed.chars();
        let ch = chars.next()?;
        if chars.next().is_none() {
            Some(ch)
        } else {
            None
        }
    }
}
