//! Pure-CPU Codicon/Seti icon theme resolver and `zeno`-backed SVG raster cache.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use rscode_syntax::LanguageId;
use serde::Deserialize;
use zeno::{Fill, Format, Mask, Origin, Style, Transform};

use crate::{
    CODICON_FONT_FAMILY, IconThemeProvider, ResolvedFileIcon, Rgba8, SETI_FONT_FAMILY, ThemeError,
    strip_jsonc,
};

const CODICON_MAPPING_JSON: &str = include_str!("../assets/icons/codicon_mapping.json");
const SETI_ICON_THEME_JSON: &str = include_str!("../assets/icons/vs-seti-icon-theme.json");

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
        let bitmap = rasterize_svg(svg, size)?;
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

        if !is_dark && let Some(light) = raw.light {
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

    fn resolve_folder_icon(&self, folder_name: &str, expanded: bool) -> ResolvedFileIcon {
        with_ascii_lowercase(folder_name, |lower| {
            if expanded {
                if let Some(def_id) = self.folder_names_expanded.get(lower)
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return icon;
                }
                if let Some(def_id) = &self.default_folder_expanded
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return icon;
                }
                if let Some(def_id) = self.folder_names.get(lower)
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return icon;
                }
                if let Some(def_id) = &self.default_folder
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return icon;
                }
                self.fallback_codicon("folder-opened")
            } else {
                if let Some(def_id) = self.folder_names.get(lower)
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return icon;
                }
                if let Some(def_id) = &self.default_folder
                    && let Some(icon) = self.lookup_def(def_id)
                {
                    return icon;
                }
                self.fallback_codicon("folder")
            }
        })
    }
}

fn load_codicon_mapping() -> HashMap<String, char> {
    let raw: HashMap<String, u32> =
        serde_json::from_str(CODICON_MAPPING_JSON).expect("embedded codicon_mapping.json valid");
    raw.into_iter()
        .filter_map(|(k, cp)| char::from_u32(cp).map(|c| (k, c)))
        .collect()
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

// ---------------------------------------------------------------------------
// Minimal pure-CPU SVG rasterizer backed by `zeno`
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct SvgPaint {
    fill: Rgba8,
    opacity: f32,
    fill_rule: Fill,
}

impl Default for SvgPaint {
    fn default() -> Self {
        Self {
            fill: Rgba8::rgb(0x000000),
            opacity: 1.0,
            fill_rule: Fill::NonZero,
        }
    }
}

/// Rasterizes simple icon SVGs (`<path>`, `<circle>`, `<ellipse>`, `<rect>`, `<polygon>`, `<polyline>`, `<g>`)
/// onto a `size x size` non-premultiplied RGBA8 bitmap using `zeno::Mask`.
fn rasterize_svg(svg: &str, size: u16) -> Option<RgbaBitmap> {
    if size == 0 {
        return None;
    }
    let px_size = u32::from(size);
    let mut canvas = vec![0u8; (px_size * px_size * 4) as usize];
    let mut alpha_buf = vec![0u8; (px_size * px_size) as usize];

    let mut view_box = (0.0f32, 0.0f32, px_size as f32, px_size as f32);
    let mut paint_stack = vec![SvgPaint::default()];
    let mut rendered_any = false;

    let mut pos = 0usize;
    let bytes = svg.as_bytes();
    while pos < bytes.len() {
        let Some(rel_lt) = svg[pos..].find('<') else {
            break;
        };
        let lt = pos + rel_lt;
        if svg[lt..].starts_with("<!--") {
            pos = svg[lt + 4..].find("-->").map_or(bytes.len(), |i| lt + 4 + i + 3);
            continue;
        }
        if svg[lt..].starts_with("<?") || svg[lt..].starts_with("<!") {
            pos = svg[lt..].find('>').map_or(bytes.len(), |i| lt + i + 1);
            continue;
        }
        let Some(rel_gt) = svg[lt..].find('>') else {
            break;
        };
        let gt = lt + rel_gt;
        let inner = svg[lt + 1..gt].trim();
        pos = gt + 1;

        if let Some(closing) = inner.strip_prefix('/') {
            let tag = closing.trim().to_ascii_lowercase();
            if tag == "g" && paint_stack.len() > 1 {
                paint_stack.pop();
            }
            continue;
        }

        let (self_closing, content) = if let Some(stripped) = inner.strip_suffix('/') {
            (true, stripped.trim())
        } else {
            (false, inner)
        };

        let (tag_raw, attrs_str) = split_tag_and_attrs(content);
        let tag = tag_raw.to_ascii_lowercase();
        let attrs = parse_xml_attrs(attrs_str);

        if tag == "svg" {
            if let Some(vb) = attrs.get("viewbox").and_then(|s| parse_view_box(s)) {
                view_box = vb;
            } else if let (Some(w), Some(h)) = (
                attrs.get("width").and_then(|s| parse_svg_len(s)),
                attrs.get("height").and_then(|s| parse_svg_len(s)),
            ) && w > 0.0
                && h > 0.0
            {
                view_box = (0.0, 0.0, w, h);
            }
            if let Some(next_paint) = derive_paint(paint_stack.last().copied().unwrap_or_default(), &attrs)
                && let Some(top) = paint_stack.last_mut()
            {
                *top = next_paint;
            }
            continue;
        }

        if tag == "g" {
            let inherited = paint_stack.last().copied().unwrap_or_default();
            let next = derive_paint(inherited, &attrs).unwrap_or(inherited);
            if !self_closing {
                paint_stack.push(next);
            }
            continue;
        }

        let inherited = paint_stack.last().copied().unwrap_or_default();
        let Some(shape_paint) = derive_paint(inherited, &attrs) else {
            continue;
        };

        let path_data = match tag.as_str() {
            "path" => attrs.get("d").map(String::as_str).map(str::to_owned),
            "circle" => circle_to_path(&attrs),
            "ellipse" => ellipse_to_path(&attrs),
            "rect" => rect_to_path(&attrs),
            "polygon" => points_to_path(&attrs, true),
            "polyline" => points_to_path(&attrs, false),
            _ => None,
        };
        let Some(d) = path_data else {
            continue;
        };
        if d.trim().is_empty() {
            continue;
        }

        let (vb_x, vb_y, vb_w, vb_h) = view_box;
        if vb_w <= 0.0 || vb_h <= 0.0 {
            continue;
        }
        let sx = px_size as f32 / vb_w;
        let sy = px_size as f32 / vb_h;
        let transform = Transform::translation(-vb_x, -vb_y).then_scale(sx, sy);

        alpha_buf.fill(0);
        Mask::new(d.as_str())
            .style(Style::Fill(shape_paint.fill_rule))
            .format(Format::Alpha)
            .origin(Origin::TopLeft)
            .transform(Some(transform))
            .size(px_size, px_size)
            .render_into(&mut alpha_buf, None);

        blend_mask_non_premultiplied(
            &mut canvas,
            &alpha_buf,
            shape_paint.fill,
            shape_paint.opacity,
        );
        rendered_any = true;
    }

    if !rendered_any {
        return None;
    }

    Some(RgbaBitmap {
        width: size,
        height: size,
        rgba: Arc::from(canvas),
    })
}

fn blend_mask_non_premultiplied(dst: &mut [u8], mask: &[u8], color: Rgba8, opacity: f32) {
    let base_a = (f32::from(color.a) / 255.0) * opacity.clamp(0.0, 1.0);
    let sr = f32::from(color.r);
    let sg = f32::from(color.g);
    let sb = f32::from(color.b);

    for (pixel, &cov) in dst.as_chunks_mut::<4>().0.iter_mut().zip(mask.iter()) {
        if cov == 0 {
            continue;
        }
        let sa = (f32::from(cov) / 255.0) * base_a;
        if sa <= 0.0 {
            continue;
        }
        let da = f32::from(pixel[3]) / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.0 {
            continue;
        }
        let dr = f32::from(pixel[0]);
        let dg = f32::from(pixel[1]);
        let db = f32::from(pixel[2]);

        pixel[0] = ((sr * sa + dr * da * (1.0 - sa)) / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        pixel[1] = ((sg * sa + dg * da * (1.0 - sa)) / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        pixel[2] = ((sb * sa + db * da * (1.0 - sa)) / out_a)
            .round()
            .clamp(0.0, 255.0) as u8;
        pixel[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

fn derive_paint(base: SvgPaint, attrs: &HashMap<String, String>) -> Option<SvgPaint> {
    let mut paint = base;
    if let Some(fill_str) = attrs.get("fill") {
        let f = fill_str.trim();
        if f.eq_ignore_ascii_case("none") || f.eq_ignore_ascii_case("transparent") {
            return None;
        }
        if let Some(color) = parse_svg_color(f) {
            paint.fill = color;
        }
    }
    if let Some(op) = attrs.get("opacity").and_then(|s| s.parse::<f32>().ok()) {
        paint.opacity *= op.clamp(0.0, 1.0);
    }
    if let Some(fop) = attrs
        .get("fill-opacity")
        .and_then(|s| s.parse::<f32>().ok())
    {
        paint.opacity *= fop.clamp(0.0, 1.0);
    }
    if let Some(rule) = attrs.get("fill-rule") {
        paint.fill_rule = if rule.eq_ignore_ascii_case("evenodd") {
            Fill::EvenOdd
        } else {
            Fill::NonZero
        };
    }
    Some(paint)
}

fn parse_svg_color(raw: &str) -> Option<Rgba8> {
    let trimmed = raw.trim();
    if trimmed.starts_with('#') {
        return Rgba8::parse_vscode_hex(trimmed);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "black" => Some(Rgba8::rgb(0x000000)),
        "white" => Some(Rgba8::rgb(0xFFFFFF)),
        "red" => Some(Rgba8::rgb(0xFF0000)),
        "green" => Some(Rgba8::rgb(0x008000)),
        "blue" => Some(Rgba8::rgb(0x0000FF)),
        "yellow" => Some(Rgba8::rgb(0xFFFF00)),
        "cyan" => Some(Rgba8::rgb(0x00FFFF)),
        "magenta" => Some(Rgba8::rgb(0xFF00FF)),
        "orange" => Some(Rgba8::rgb(0xFFA500)),
        "gray" | "grey" => Some(Rgba8::rgb(0x808080)),
        "currentcolor" => Some(Rgba8::rgb(0xCCCCCC)),
        _ => None,
    }
}

fn split_tag_and_attrs(s: &str) -> (&str, &str) {
    match s.find(char::is_whitespace) {
        Some(idx) => (&s[..idx], s[idx..].trim()),
        None => (s, ""),
    }
}

fn parse_xml_attrs(mut input: &str) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    while !input.is_empty() {
        input = input.trim_start();
        if input.is_empty() {
            break;
        }
        let Some(eq) = input.find('=') else {
            break;
        };
        let key = input[..eq].trim().to_ascii_lowercase();
        input = input[eq + 1..].trim_start();
        let Some(quote) = input.chars().next() else {
            break;
        };
        if quote != '"' && quote != '\'' {
            break;
        }
        input = &input[quote.len_utf8()..];
        let Some(end_q) = input.find(quote) else {
            break;
        };
        let val = input[..end_q].to_string();
        attrs.insert(key, val);
        input = &input[end_q + quote.len_utf8()..];
    }
    attrs
}

fn parse_svg_len(s: &str) -> Option<f32> {
    let trimmed = s.trim().trim_end_matches("px");
    trimmed.parse::<f32>().ok()
}

fn parse_view_box(s: &str) -> Option<(f32, f32, f32, f32)> {
    let nums: Vec<f32> = s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f32>().ok())
        .collect();
    if nums.len() == 4 {
        Some((nums[0], nums[1], nums[2], nums[3]))
    } else {
        None
    }
}

fn circle_to_path(attrs: &HashMap<String, String>) -> Option<String> {
    let cx = attrs.get("cx").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let cy = attrs.get("cy").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let r = attrs.get("r").and_then(|s| parse_svg_len(s))?;
    if r <= 0.0 {
        return None;
    }
    Some(format!(
        "M {} {} A {} {} 0 1 0 {} {} A {} {} 0 1 0 {} {} Z",
        cx - r,
        cy,
        r,
        r,
        cx + r,
        cy,
        r,
        r,
        cx - r,
        cy
    ))
}

fn ellipse_to_path(attrs: &HashMap<String, String>) -> Option<String> {
    let cx = attrs.get("cx").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let cy = attrs.get("cy").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let rx = attrs.get("rx").and_then(|s| parse_svg_len(s))?;
    let ry = attrs.get("ry").and_then(|s| parse_svg_len(s))?;
    if rx <= 0.0 || ry <= 0.0 {
        return None;
    }
    Some(format!(
        "M {} {} A {} {} 0 1 0 {} {} A {} {} 0 1 0 {} {} Z",
        cx - rx,
        cy,
        rx,
        ry,
        cx + rx,
        cy,
        rx,
        ry,
        cx - rx,
        cy
    ))
}

fn rect_to_path(attrs: &HashMap<String, String>) -> Option<String> {
    let x = attrs.get("x").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let y = attrs.get("y").and_then(|s| parse_svg_len(s)).unwrap_or(0.0);
    let w = attrs.get("width").and_then(|s| parse_svg_len(s))?;
    let h = attrs.get("height").and_then(|s| parse_svg_len(s))?;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let rx = attrs
        .get("rx")
        .and_then(|s| parse_svg_len(s))
        .unwrap_or(0.0)
        .min(w * 0.5);
    let ry = attrs
        .get("ry")
        .and_then(|s| parse_svg_len(s))
        .unwrap_or(rx)
        .min(h * 0.5);
    if rx > 0.0 && ry > 0.0 {
        Some(format!(
            "M {} {} H {} A {} {} 0 0 1 {} {} V {} A {} {} 0 0 1 {} {} H {} A {} {} 0 0 1 {} {} V {} A {} {} 0 0 1 {} {} Z",
            x + rx,
            y,
            x + w - rx,
            rx,
            ry,
            x + w,
            y + ry,
            y + h - ry,
            rx,
            ry,
            x + w - rx,
            y + h,
            x + rx,
            rx,
            ry,
            x,
            y + h - ry,
            y + ry,
            rx,
            ry,
            x + rx,
            y
        ))
    } else {
        Some(format!("M {} {} h {} v {} h {} Z", x, y, w, h, -w))
    }
}

fn points_to_path(attrs: &HashMap<String, String>, close: bool) -> Option<String> {
    let raw = attrs.get("points")?;
    let nums: Vec<f32> = raw
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f32>().ok())
        .collect();
    if nums.len() < 4 {
        return None;
    }
    let mut out = format!("M {} {}", nums[0], nums[1]);
    for pair in nums[2..].as_chunks::<2>().0 {
        out.push_str(&format!(" L {} {}", pair[0], pair[1]));
    }
    if close {
        out.push_str(" Z");
    }
    Some(out)
}
