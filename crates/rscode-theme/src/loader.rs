//! Recursive VS Code JSONC theme loader and built-in theme registry.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

use crate::high_contrast::HighContrast;
use crate::overlay::{canonical_builtin_id, normalize_theme_key};
use crate::syntax::{RawSemanticTokenStyle, RawTokenColorRule, compile_syntax_table};
use crate::tokens::{
    ExplicitSubpaletteFlags, FallbackSources, ModernUiInputs, apply_color_key,
    derive_modern_ui_tokens, derive_ui_subpalettes,
};
use crate::{Rgba8, ThemePackage, strip_jsonc};

const DARK_2026_JSON: &str = include_str!("../assets/themes/2026-dark.json");
const LIGHT_2026_JSON: &str = include_str!("../assets/themes/2026-light.json");
const DARK_MODERN_JSON: &str = include_str!("../assets/themes/dark_modern.json");
const DARK_PLUS_JSON: &str = include_str!("../assets/themes/dark_plus.json");
const DARK_VS_JSON: &str = include_str!("../assets/themes/dark_vs.json");
const LIGHT_MODERN_JSON: &str = include_str!("../assets/themes/light_modern.json");
const LIGHT_PLUS_JSON: &str = include_str!("../assets/themes/light_plus.json");
const LIGHT_VS_JSON: &str = include_str!("../assets/themes/light_vs.json");

/// Errors produced when loading or parsing a VS Code JSONC color or icon theme.
#[derive(Debug, Error)]
pub enum ThemeError {
    /// Filesystem I/O failure while reading a theme or icon file.
    #[error("theme I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON parsing failure after JSONC comment and trailing-comma stripping.
    #[error("theme JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    /// Circular `"include"` chain detected during recursive theme loading.
    #[error("theme include cycle detected: {0}")]
    IncludeCycle(String),
    /// Referenced `"include"` theme could not be found.
    #[error("theme include not found: {0}")]
    IncludeNotFound(String),
    /// An in-memory theme contained `"include"` without a resolver closure.
    #[error("theme specifies include `{0}` but no include resolver was provided")]
    MissingIncludeResolver(String),
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawThemeFile {
    name: Option<String>,
    #[serde(rename = "type")]
    theme_type: Option<String>,
    include: Option<String>,
    #[serde(default)]
    colors: HashMap<String, String>,
    #[serde(default)]
    token_colors: Vec<RawTokenColorRule>,
    #[serde(default)]
    semantic_token_colors: HashMap<String, RawSemanticTokenStyle>,
}

struct MergedTheme {
    label: Option<String>,
    theme_type: Option<String>,
    colors: HashMap<String, String>,
    token_colors: Vec<RawTokenColorRule>,
    semantic_token_colors: HashMap<String, RawSemanticTokenStyle>,
}

/// Stateless recursive loader for VS Code JSONC color themes.
#[derive(Debug, Default)]
pub struct ThemeLoader;

impl ThemeLoader {
    /// Parses a JSONC theme string without an include resolver.
    ///
    /// Returns [`ThemeError::MissingIncludeResolver`] if the JSON declares an `"include"` target.
    pub fn load_from_jsonc(
        id: impl Into<String>,
        jsonc: &str,
    ) -> Result<ThemePackage, ThemeError> {
        let mut visited = HashSet::new();
        let id = id.into();
        let merged = Self::merge_recursive(&id, jsonc, &mut visited, None)?;
        Ok(Self::finalize(id, merged, ""))
    }

    /// Parses a JSONC theme string using a custom include resolver `(include_spec) -> Result<(resolved_key, jsonc), ThemeError>`.
    pub fn load_with_resolver<F>(
        id: impl Into<String>,
        root_key: &str,
        jsonc: &str,
        resolver: &F,
    ) -> Result<ThemePackage, ThemeError>
    where
        F: Fn(&str) -> Result<(String, String), ThemeError>,
    {
        let mut visited = HashSet::new();
        let merged = Self::merge_recursive(root_key, jsonc, &mut visited, Some(resolver))?;
        Ok(Self::finalize(id.into(), merged, ""))
    }

    /// Loads a theme JSONC file from disk, resolving `"include"` paths relative to each file's directory.
    pub fn load_from_path(path: &Path) -> Result<ThemePackage, ThemeError> {
        Self::load_from_path_with_ui_theme(path, "")
    }

    /// Loads a contributed theme using its manifest `uiTheme` to resolve scheme defaults.
    pub fn load_from_path_with_ui_theme(
        path: &Path,
        ui_theme: &str,
    ) -> Result<ThemePackage, ThemeError> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom-theme")
            .to_ascii_lowercase()
            .replace([' ', '_'], "-");

        let mut visited = HashSet::new();
        let merged = Self::merge_from_path(&canonical, &mut visited)?;
        Ok(Self::finalize(id, merged, ui_theme))
    }

    fn merge_from_path(
        path: &Path,
        visited: &mut HashSet<PathBuf>,
    ) -> Result<MergedTheme, ThemeError> {
        if !visited.insert(path.to_path_buf()) {
            return Err(ThemeError::IncludeCycle(path.display().to_string()));
        }

        let jsonc = fs::read_to_string(path)?;
        let stripped = strip_jsonc(&jsonc);
        let raw: RawThemeFile = serde_json::from_str(&stripped)?;

        let mut merged = if let Some(include) = &raw.include {
            let parent_dir = path.parent().unwrap_or_else(|| Path::new("."));
            let candidate = parent_dir.join(include);
            if !candidate.is_file() {
                visited.remove(path);
                return Err(ThemeError::IncludeNotFound(candidate.display().to_string()));
            }
            let canonical_parent = fs::canonicalize(&candidate).unwrap_or(candidate);
            Self::merge_from_path(&canonical_parent, visited)?
        } else {
            empty_merged_theme()
        };

        visited.remove(path);
        apply_raw_layer(&mut merged, raw);
        Ok(merged)
    }

    #[allow(clippy::type_complexity)]
    fn merge_recursive(
        key: &str,
        jsonc: &str,
        visited: &mut HashSet<String>,
        resolver: Option<&dyn Fn(&str) -> Result<(String, String), ThemeError>>,
    ) -> Result<MergedTheme, ThemeError> {
        if !visited.insert(key.to_string()) {
            return Err(ThemeError::IncludeCycle(key.to_string()));
        }

        let stripped = strip_jsonc(jsonc);
        let raw: RawThemeFile = serde_json::from_str(&stripped)?;

        let mut merged = if let Some(include) = &raw.include {
            let Some(resolve) = resolver else {
                visited.remove(key);
                return Err(ThemeError::MissingIncludeResolver(include.clone()));
            };
            let (parent_key, parent_jsonc) = resolve(include)?;
            Self::merge_recursive(&parent_key, &parent_jsonc, visited, Some(resolve))?
        } else {
            empty_merged_theme()
        };

        visited.remove(key);
        apply_raw_layer(&mut merged, raw);
        Ok(merged)
    }

    fn finalize(id: String, merged: MergedTheme, ui_theme: &str) -> ThemePackage {
        let theme_type = match ui_theme {
            "vs" => Some("light"),
            "vs-dark" => Some("dark"),
            "hc-light" => Some("hcLight"),
            "hc-black" => Some("hcDark"),
            _ => merged.theme_type.as_deref(),
        };
        let is_dark = match theme_type {
            Some("light" | "hcLight" | "hc-light") => false,
            Some(_) => true,
            None => !id.to_ascii_lowercase().contains("light")
                && !merged
                    .label
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains("light"),
        };

        let (mut colors, mut high_contrast) = HighContrast::defaults(theme_type, is_dark);
        let default_editor_bg = colors.editor_bg;

        let get_color = |k: &str| -> Option<Rgba8> {
            merged
                .colors
                .get(k)
                .and_then(|v| Rgba8::parse_vscode_hex(v))
        };

        let base_fg = get_color("foreground").or(high_contrast.map(|_| colors.foreground));
        let base_border = get_color("contrastBorder")
            .or_else(|| get_color("sideBar.border").filter(|_| high_contrast.is_none()));

        let mut modern = ModernUiInputs { is_dark, base_fg, ..ModernUiInputs::default() };
        let mut explicit = ExplicitSubpaletteFlags::default();
        let mut sources = FallbackSources::default();
        for (key, raw_val) in &merged.colors {
            if let Some(val) = Rgba8::parse_vscode_hex(raw_val) {
                if let Some(hc) = &mut high_contrast { hc.record(key, Some(val)); }
                apply_color_key(&mut colors, &mut modern, &mut explicit, &mut sources, key, val);
            }
        }
        // The VS Code color registry resolves an unspecified panel background through editor.background.
        let explicit_panel_bg = get_color("panel.background").is_some();
        if !explicit_panel_bg {
            colors.panel_bg = colors.editor_bg;
        }
        if !is_dark && !merged.colors.contains_key("dropdown.foreground") {
            colors.dropdown.foreground = colors.foreground;
        }
        let has = |k: &str| merged.colors.contains_key(k);
        if !has("titleBar.activeForeground") && let Some(c) = base_fg { colors.title_bar_fg = c; }
        if !has("titleBar.border") && let Some(c) = base_border { colors.title_bar_border = c; }
        if !has("sideBar.foreground") && let Some(c) = base_fg { colors.side_bar_fg = c; }
        if !has("sideBar.border") && let Some(c) = base_border { colors.side_bar_border = c; }
        if let Some(hc) = high_contrast {
            hc.resolve(&mut colors, &mut modern, &mut explicit);
        }
        // platform/theme/common/colors/listColors.ts and base/browser/ui/list/listWidget.ts
        let inactive_fg = get_color("list.inactiveSelectionForeground");
        if inactive_fg.is_none() { colors.list_inactive_selection_fg = colors.side_bar_fg; }
        if !has("list.focusOutline") { colors.list_focus_outline = colors.focus_border; }
        if !has("list.focusAndSelectionOutline") {
            colors.list_focus_and_selection_outline = get_color("list.selectionOutline").unwrap_or(colors.list_focus_outline);
        }
        if !has("quickInputList.focusHighlightForeground") {
            colors.quick_input_focus_highlight_fg = get_color("list.focusHighlightForeground").unwrap_or(colors.list_highlight_fg);
        }

        // workbench/common/theme.ts: modernEditorTab inherits modernTab, which inherits list.
        let fg = base_fg.unwrap_or_else(|| Rgba8::rgb(if is_dark { 0xCCCCCC } else { 0x616161 }));
        if !has("modernTab.activeForeground") { colors.modern_tab_active_fg = inactive_fg.unwrap_or(fg); }
        if !has("modernTab.hoverForeground") {
            colors.modern_tab_hover_fg = get_color("list.hoverForeground").unwrap_or(fg);
        }
        if !has("modernEditorTab.activeBackground") {
            colors.modern_editor_tab_active_bg = get_color("modernTab.activeBackground").unwrap_or(colors.list_inactive_selection_bg);
        }
        if !has("modernTab.hoverBackground") {
            colors.modern_tab_hover_bg = colors.inherited_pill_hover(modern.connected_tabs_bg.unwrap_or(colors.tab_bar_bg));
        }
        if !has("modernEditorTab.activeForeground") { colors.modern_editor_tab_active_fg = colors.modern_tab_active_fg; }
        if !has("modernEditorTab.hoverBackground") { colors.modern_editor_tab_hover_bg = colors.modern_tab_hover_bg; }
        if !has("modernEditorTab.hoverForeground") { colors.modern_editor_tab_hover_fg = colors.modern_tab_hover_fg; }
        if !has("modernActivityBarItem.hoverForeground") {
            colors.modern_activity_bar_hover_fg = get_color("modernActivityBar.hoverForeground").unwrap_or(colors.modern_tab_hover_fg);
        }
        if !has("modernActivityBarItem.hoverBackground") {
            colors.modern_activity_bar_hover_bg = get_color("modernActivityBar.hoverBackground").unwrap_or(colors.modern_tab_hover_bg);
        }
        if !has("tab.border") && let Some(c) = base_border { colors.tab_border = c; }
        if !has("editor.foreground") && let Some(c) = base_fg { colors.editor_fg = c; }
        if !has("panel.border") && let Some(c) = base_border { colors.panel_border = c; }
        if !has("statusBar.border") && let Some(c) = base_border { colors.status_bar_border = c; }
        if !has("statusBarItem.hoverForeground") {
            colors.status_bar_item_hover_fg = colors.status_bar_fg;
        }
        if !has("statusBarItem.remoteForeground") { colors.status_bar_remote_fg = colors.status_bar_fg; }
        if !has("statusBarItem.remoteHoverForeground") {
            colors.status_bar_remote_hover_fg = colors.status_bar_item_hover_fg;
        }
        if !has("statusBarItem.remoteHoverBackground") { colors.status_bar_remote_hover_bg = colors.status_bar_item_hover_bg; }
        if !has("statusBarItem.prominentHoverForeground") {
            colors.status_bar_prominent_hover_fg = colors.status_bar_item_hover_fg;
        }
        if !has("statusBarItem.prominentHoverBackground") { colors.status_bar_prominent_hover_bg = colors.status_bar_item_hover_bg; }
        if !has("statusBar.debuggingForeground") { colors.status_bar_debugging_fg = colors.status_bar_fg; }
        if !has("quickInput.background") && let Some(c) = get_color("editorWidget.background") {
            colors.quick_input_bg = c;
        }
        if !has("quickInput.foreground") && let Some(c) = base_fg { colors.quick_input_fg = c; }
        colors.quick_input_list_focus_bg = get_color("quickInputList.focusBackground")
            .or_else(|| get_color("list.activeSelectionBackground"))
            .unwrap_or_else(|| Rgba8::rgb(if is_dark { 0x04395E } else { 0x005FB8 }));
        colors.quick_input_list_focus_fg = get_color("quickInputList.focusForeground")
            .or_else(|| get_color("list.activeSelectionForeground"))
            .unwrap_or(Rgba8::rgb(0xFFFFFF));
        if !has("input.foreground") && let Some(c) = base_fg { colors.input_fg = c; }
        derive_modern_ui_tokens(&mut colors, &modern);
        derive_ui_subpalettes(&mut colors, &modern, &explicit, &sources);

        // connectedEditorTabs.css:113–118 and modernTabColorCustomizations.ts.
        colors.connected_tab_active_bg = get_color("modernEditorTab.activeBackground")
            .or_else(|| get_color("modernTab.activeBackground")).unwrap_or(colors.editor_bg);

        let syntax_table = compile_syntax_table(
            colors.editor_fg,
            &merged.token_colors,
            &merged.semantic_token_colors,
        );
        let label = merged.label.unwrap_or_else(|| id.clone());

        ThemePackage {
            id,
            label,
            is_dark,
            colors,
            default_editor_bg,
            explicit_panel_bg,
            connected_tabs_override: modern.connected_tabs_bg,
            high_contrast,
            syntax_table,
        }
    }
}

fn empty_merged_theme() -> MergedTheme {
    MergedTheme {
        label: None,
        theme_type: None,
        colors: HashMap::new(),
        token_colors: Vec::new(),
        semantic_token_colors: HashMap::new(),
    }
}

fn apply_raw_layer(merged: &mut MergedTheme, raw: RawThemeFile) {
    if raw.name.is_some() {
        merged.label = raw.name;
    }
    if raw.theme_type.is_some() {
        merged.theme_type = raw.theme_type;
    }
    merged.colors.extend(raw.colors);
    merged.token_colors.extend(raw.token_colors);
    merged
        .semantic_token_colors
        .extend(raw.semantic_token_colors);
}

fn builtin_resolver(include: &str) -> Result<(String, String), ThemeError> {
    let normalized = include.trim_start_matches("./");
    let content = match normalized {
        "2026-dark.json" => DARK_2026_JSON,
        "2026-light.json" => LIGHT_2026_JSON,
        "dark_modern.json" => DARK_MODERN_JSON,
        "dark_plus.json" => DARK_PLUS_JSON,
        "dark_vs.json" => DARK_VS_JSON,
        "light_modern.json" => LIGHT_MODERN_JSON,
        "light_plus.json" => LIGHT_PLUS_JSON,
        "light_vs.json" => LIGHT_VS_JSON,
        other => return Err(ThemeError::IncludeNotFound(other.to_string())),
    };
    Ok((normalized.to_string(), content.to_string()))
}

impl ThemePackage {
    /// Loads the embedded VS Code `Dark 2026` theme (`2026-dark` -> `dark_modern` -> `dark_plus` -> `dark_vs`).
    #[must_use]
    pub fn dark_2026() -> Self {
        let mut pkg = ThemeLoader::load_with_resolver(
            "dark-2026",
            "2026-dark.json",
            DARK_2026_JSON,
            &builtin_resolver,
        )
        .expect("embedded 2026-dark.json must always parse cleanly");
        pkg.label = "Dark 2026".to_string();
        pkg.is_dark = true;
        pkg
    }

    /// Loads the embedded VS Code `Light 2026` theme (`2026-light` -> `light_modern` -> `light_plus` -> `light_vs`).
    #[must_use]
    pub fn light_2026() -> Self {
        let mut pkg = ThemeLoader::load_with_resolver(
            "light-2026",
            "2026-light.json",
            LIGHT_2026_JSON,
            &builtin_resolver,
        )
        .expect("embedded 2026-light.json must always parse cleanly");
        pkg.label = "Light 2026".to_string();
        pkg.is_dark = false;
        pkg
    }

    /// Loads the embedded VS Code `Dark Modern` theme (3-level merge: `dark_modern` -> `dark_plus` -> `dark_vs`).
    #[must_use]
    pub fn dark_modern() -> Self {
        let mut pkg = ThemeLoader::load_with_resolver(
            "dark-modern",
            "dark_modern.json",
            DARK_MODERN_JSON,
            &builtin_resolver,
        )
        .expect("embedded dark_modern.json must always parse cleanly");
        pkg.label = "Dark Modern".to_string();
        pkg.is_dark = true;
        pkg
    }

    /// Loads the embedded VS Code `Light Modern` theme (3-level merge: `light_modern` -> `light_plus` -> `light_vs`).
    #[must_use]
    pub fn light_modern() -> Self {
        let mut pkg = ThemeLoader::load_with_resolver(
            "light-modern",
            "light_modern.json",
            LIGHT_MODERN_JSON,
            &builtin_resolver,
        )
        .expect("embedded light_modern.json must always parse cleanly");
        pkg.label = "Light Modern".to_string();
        pkg.is_dark = false;
        pkg
    }

    /// Loads the embedded VS Code `Dark+` theme (`dark_plus` -> `dark_vs`).
    #[must_use]
    pub fn dark_plus() -> Self {
        let mut pkg = ThemeLoader::load_with_resolver(
            "dark-plus",
            "dark_plus.json",
            DARK_PLUS_JSON,
            &builtin_resolver,
        )
        .expect("embedded dark_plus.json must always parse cleanly");
        pkg.label = "Dark+".to_string();
        pkg.is_dark = true;
        pkg
    }

    /// Loads the embedded VS Code `Light+` theme (`light_plus` -> `light_vs`).
    #[must_use]
    pub fn light_plus() -> Self {
        let mut pkg = ThemeLoader::load_with_resolver(
            "light-plus",
            "light_plus.json",
            LIGHT_PLUS_JSON,
            &builtin_resolver,
        )
        .expect("embedded light_plus.json must always parse cleanly");
        pkg.label = "Light+".to_string();
        pkg.is_dark = false;
        pkg
    }

    /// Loads a VS Code JSONC theme file from disk, resolving `"include"` chains recursively.
    pub fn load_from_path(path: &Path) -> Result<Self, ThemeError> {
        ThemeLoader::load_from_path(path)
    }

    /// Apply bracket decorations after syntax styling, preserving font attributes.
    #[must_use]
    pub fn style_for_span(&self, span: &rscode_syntax::HighlightSpan, colorize: bool) -> crate::HighlightStyle {
        let mut style = self.style_for(span.style_id);
        if colorize && let Some(class) = span.bracket_class {
            style.fg = self.colors.bracket_foreground(usize::from(class)).or(style.fg);
        }
        style
    }

    /// Returns the pre-resolved [`crate::HighlightStyle`] for `id` in `O(1)` time.
    #[must_use]
    pub fn style_for(&self, id: rscode_syntax::CaptureStyleId) -> crate::HighlightStyle {
        self.syntax_table
            .get(usize::from(id.0))
            .copied()
            .unwrap_or_else(|| {
                self.syntax_table
                    .first()
                    .copied()
                    .unwrap_or(crate::HighlightStyle {
                        fg: Some(self.colors.editor_fg),
                        bold: false,
                        italic: false,
                        underline: false,
                    })
            })
    }
}

/// Ordered registry of built-in and user-loaded color themes.
#[derive(Clone, Debug)]
pub struct ThemeRegistry {
    themes: Vec<ThemePackage>,
}

impl ThemeRegistry {
    /// Creates a registry pre-populated with built-in VS Code themes:
    /// `Dark Modern`, `Light Modern`, `Dark 2026`, `Light 2026`, `Dark+`, and `Light+`.
    #[must_use]
    pub fn with_builtins() -> Self {
        Self {
            themes: vec![
                ThemePackage::dark_modern(),
                ThemePackage::light_modern(),
                ThemePackage::dark_2026(),
                ThemePackage::light_2026(),
                ThemePackage::dark_plus(),
                ThemePackage::light_plus(),
            ],
        }
    }

    /// Scans `dir` for `.json` / `.jsonc` theme files, appending valid themes in sorted filename order.
    ///
    /// Invalid or unreadable files are skipped so a single broken theme cannot block startup.
    pub fn load_user_themes_dir(&mut self, dir: &Path) -> usize {
        let Ok(read_dir) = fs::read_dir(dir) else {
            return 0;
        };
        let mut paths: Vec<PathBuf> = read_dir
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|p| {
                p.is_file()
                    && matches!(
                        p.extension().and_then(|e| e.to_str()),
                        Some("json" | "jsonc")
                    )
            })
            .collect();
        paths.sort();

        let mut loaded = 0usize;
        for path in paths {
            if let Ok(theme) = ThemePackage::load_from_path(&path) {
                if let Some(existing) = self.themes.iter_mut().find(|t| t.id == theme.id) {
                    *existing = theme;
                } else {
                    self.themes.push(theme);
                }
                loaded += 1;
            }
        }
        loaded
    }

    /// Inserts or replaces `theme` in the registry by its `id`.
    pub fn register(&mut self, theme: ThemePackage) {
        if let Some(existing) = self.themes.iter_mut().find(|t| t.id == theme.id) {
            *existing = theme;
        } else {
            self.themes.push(theme);
        }
    }

    /// Removes the theme matching `id` from the registry, returning it if present.
    pub fn remove(&mut self, id: &str) -> Option<ThemePackage> {
        let pos = self.themes.iter().position(|t| t.id == id)?;
        Some(self.themes.remove(pos))
    }

    /// Looks up a registered theme by its identifier, display label, or built-in alias
    /// (e.g. `"Dark 2026"`, `"2026 Dark"`, `"dark-2026"`, `"Light 2026"`, `"2026 Light"`).
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&ThemePackage> {
        if let Some(exact) = self.themes.iter().find(|t| t.id == id) {
            return Some(exact);
        }
        let normalized = normalize_theme_key(id);
        if let Some(canon) = canonical_builtin_id(&normalized)
            && let Some(found) = self.themes.iter().find(|t| t.id == canon)
        {
            return Some(found);
        }
        self.themes
            .iter()
            .find(|t| normalize_theme_key(&t.id) == normalized || normalize_theme_key(&t.label) == normalized)
    }

    /// Returns all registered themes in display order.
    #[must_use]
    pub fn all(&self) -> &[ThemePackage] {
        &self.themes
    }
}
