//! Recursive VS Code JSONC theme loader and built-in theme registry.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;

use crate::syntax::{RawSemanticTokenStyle, RawTokenColorRule, compile_syntax_table};
use crate::{Rgba8, ThemePackage, WorkbenchColors, strip_jsonc};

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
        Ok(Self::finalize(id, merged))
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
        Ok(Self::finalize(id.into(), merged))
    }

    /// Loads a theme JSONC file from disk, resolving `"include"` paths relative to each file's directory.
    pub fn load_from_path(path: &Path) -> Result<ThemePackage, ThemeError> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom-theme")
            .to_ascii_lowercase()
            .replace([' ', '_'], "-");

        let mut visited = HashSet::new();
        let merged = Self::merge_from_path(&canonical, &mut visited)?;
        Ok(Self::finalize(id, merged))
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
            MergedTheme {
                label: None,
                theme_type: None,
                colors: HashMap::new(),
                token_colors: Vec::new(),
                semantic_token_colors: HashMap::new(),
            }
        };

        visited.remove(path);

        if raw.name.is_some() {
            merged.label = raw.name;
        }
        if raw.theme_type.is_some() {
            merged.theme_type = raw.theme_type;
        }
        merged.colors.extend(raw.colors);
        merged.token_colors.extend(raw.token_colors);
        merged.semantic_token_colors.extend(raw.semantic_token_colors);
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
            MergedTheme {
                label: None,
                theme_type: None,
                colors: HashMap::new(),
                token_colors: Vec::new(),
                semantic_token_colors: HashMap::new(),
            }
        };

        visited.remove(key);

        if raw.name.is_some() {
            merged.label = raw.name;
        }
        if raw.theme_type.is_some() {
            merged.theme_type = raw.theme_type;
        }
        merged.colors.extend(raw.colors);
        merged.token_colors.extend(raw.token_colors);
        merged.semantic_token_colors.extend(raw.semantic_token_colors);
        Ok(merged)
    }

    fn finalize(id: String, merged: MergedTheme) -> ThemePackage {
        let is_dark = match merged.theme_type.as_deref() {
            Some("light" | "hcLight") => false,
            Some(_) => true,
            None => !id.to_ascii_lowercase().contains("light")
                && !merged
                    .label
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .contains("light"),
        };

        let mut colors = if is_dark {
            WorkbenchColors::vs_dark_defaults()
        } else {
            WorkbenchColors::vs_light_defaults()
        };

        let get_color = |k: &str| -> Option<Rgba8> {
            merged
                .colors
                .get(k)
                .and_then(|v| Rgba8::parse_vscode_hex(v))
        };

        // Base foreground / border fallbacks
        let base_fg = get_color("foreground");
        let base_border = get_color("contrastBorder").or_else(|| get_color("sideBar.border"));

        if let Some(c) = get_color("titleBar.activeBackground") {
            colors.title_bar_bg = c;
        }
        if let Some(c) = get_color("titleBar.activeForeground").or(base_fg) {
            colors.title_bar_fg = c;
        }
        if let Some(c) = get_color("titleBar.border").or(base_border) {
            colors.title_bar_border = c;
        }

        if let Some(c) = get_color("activityBar.background") {
            colors.activity_bar_bg = c;
        }
        if let Some(c) = get_color("activityBar.foreground") {
            colors.activity_bar_fg = c;
        }
        if let Some(c) = get_color("activityBar.inactiveForeground") {
            colors.activity_bar_inactive_fg = c;
        }
        if let Some(c) = get_color("activityBar.activeBorder") {
            colors.activity_bar_active_border = c;
        }

        if let Some(c) = get_color("sideBar.background") {
            colors.side_bar_bg = c;
        }
        if let Some(c) = get_color("sideBar.foreground").or(base_fg) {
            colors.side_bar_fg = c;
        }
        if let Some(c) = get_color("sideBar.border").or(base_border) {
            colors.side_bar_border = c;
        }

        if let Some(c) = get_color("list.activeSelectionBackground") {
            colors.list_active_selection_bg = c;
        }
        if let Some(c) = get_color("list.hoverBackground") {
            colors.list_hover_bg = c;
        }

        if let Some(c) = get_color("editorGroupHeader.tabsBackground") {
            colors.tab_bar_bg = c;
        }
        if let Some(c) = get_color("tab.activeBackground") {
            colors.tab_active_bg = c;
        }
        if let Some(c) = get_color("tab.activeForeground") {
            colors.tab_active_fg = c;
        }
        if let Some(c) = get_color("tab.activeBorderTop") {
            colors.tab_active_border_top = c;
        }
        if let Some(c) = get_color("tab.inactiveBackground") {
            colors.tab_inactive_bg = c;
        }
        if let Some(c) = get_color("tab.inactiveForeground") {
            colors.tab_inactive_fg = c;
        }
        if let Some(c) = get_color("tab.border").or(base_border) {
            colors.tab_border = c;
        }

        if let Some(c) = get_color("editor.background") {
            colors.editor_bg = c;
        }
        if let Some(c) = get_color("editor.foreground").or(base_fg) {
            colors.editor_fg = c;
        }
        if let Some(c) = get_color("editorLineNumber.foreground") {
            colors.editor_line_number_fg = c;
        }
        if let Some(c) = get_color("editorLineNumber.activeForeground") {
            colors.editor_line_number_active_fg = c;
        }
        if let Some(c) = get_color("editor.lineHighlightBackground") {
            colors.editor_line_highlight_bg = c;
        }
        if let Some(c) = get_color("editor.selectionBackground") {
            colors.editor_selection_bg = c;
        }
        if let Some(c) = get_color("editorCursor.foreground") {
            colors.editor_cursor_fg = c;
        }
        if let Some(c) = get_color("editorError.foreground") {
            colors.editor_error_fg = c;
        }
        if let Some(c) = get_color("editorWarning.foreground") {
            colors.editor_warning_fg = c;
        }
        if let Some(c) = get_color("diffEditor.insertedLineBackground") {
            colors.diff_inserted_line_bg = c;
        }
        if let Some(c) = get_color("diffEditor.removedLineBackground") {
            colors.diff_removed_line_bg = c;
        }
        if let Some(c) = get_color("diffEditor.insertedTextBackground") {
            colors.diff_inserted_char_bg = c;
        }
        if let Some(c) = get_color("diffEditor.removedTextBackground") {
            colors.diff_removed_char_bg = c;
        }

        if let Some(c) = get_color("panel.background") {
            colors.panel_bg = c;
        }
        if let Some(c) = get_color("panel.border").or(base_border) {
            colors.panel_border = c;
        }
        if let Some(c) = get_color("panelTitle.activeBorder") {
            colors.panel_title_active_border = c;
        }
        if let Some(c) = get_color("panelTitle.activeForeground") {
            colors.panel_title_active_fg = c;
        }
        if let Some(c) = get_color("panelTitle.inactiveForeground") {
            colors.panel_title_inactive_fg = c;
        }

        if let Some(c) = get_color("statusBar.background") {
            colors.status_bar_bg = c;
        }
        if let Some(c) = get_color("statusBar.foreground") {
            colors.status_bar_fg = c;
        }
        if let Some(c) = get_color("statusBar.border").or(base_border) {
            colors.status_bar_border = c;
        }

        if let Some(c) =
            get_color("quickInput.background").or_else(|| get_color("editorWidget.background"))
        {
            colors.quick_input_bg = c;
        }
        if let Some(c) = get_color("quickInput.foreground").or(base_fg) {
            colors.quick_input_fg = c;
        }
        colors.quick_input_list_focus_bg = get_color("quickInputList.focusBackground")
            .or_else(|| get_color("list.activeSelectionBackground"))
            .unwrap_or_else(|| {
                if is_dark {
                    Rgba8::rgb(0x04395E)
                } else {
                    Rgba8::rgb(0x005FB8)
                }
            });
        colors.quick_input_list_focus_fg = get_color("quickInputList.focusForeground")
            .or_else(|| get_color("list.activeSelectionForeground"))
            .unwrap_or(Rgba8::rgb(0xFFFFFF));

        if let Some(c) = get_color("input.background") {
            colors.input_bg = c;
        }
        if let Some(c) = get_color("input.foreground").or(base_fg) {
            colors.input_fg = c;
        }
        if let Some(c) = get_color("input.border") {
            colors.input_border = c;
        }
        if let Some(c) = get_color("input.placeholderForeground") {
            colors.input_placeholder_fg = c;
        }
        if let Some(c) = get_color("focusBorder") {
            colors.focus_border = c;
        }
        if let Some(c) = get_color("badge.background") {
            colors.badge_bg = c;
        }
        if let Some(c) = get_color("badge.foreground") {
            colors.badge_fg = c;
        }

        const ANSI_KEYS: [&str; 16] = [
            "terminal.ansiBlack",
            "terminal.ansiRed",
            "terminal.ansiGreen",
            "terminal.ansiYellow",
            "terminal.ansiBlue",
            "terminal.ansiMagenta",
            "terminal.ansiCyan",
            "terminal.ansiWhite",
            "terminal.ansiBrightBlack",
            "terminal.ansiBrightRed",
            "terminal.ansiBrightGreen",
            "terminal.ansiBrightYellow",
            "terminal.ansiBrightBlue",
            "terminal.ansiBrightMagenta",
            "terminal.ansiBrightCyan",
            "terminal.ansiBrightWhite",
        ];
        for (slot, key) in colors.terminal_ansi.iter_mut().zip(ANSI_KEYS) {
            if let Some(c) = get_color(key) {
                *slot = c;
            }
        }

        let syntax_table =
            compile_syntax_table(colors.editor_fg, &merged.token_colors, &merged.semantic_token_colors);
        let label = merged.label.unwrap_or_else(|| id.clone());

        ThemePackage {
            id,
            label,
            is_dark,
            colors,
            syntax_table,
        }
    }
}

fn builtin_resolver(include: &str) -> Result<(String, String), ThemeError> {
    let normalized = include.trim_start_matches("./");
    let content = match normalized {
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

    /// Loads a VS Code JSONC theme file from disk, resolving `"include"` chains recursively.
    pub fn load_from_path(path: &Path) -> Result<Self, ThemeError> {
        ThemeLoader::load_from_path(path)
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
    /// Creates a registry pre-populated with `Dark Modern` and `Light Modern`.
    #[must_use]
    pub fn with_builtins() -> Self {
        Self {
            themes: vec![ThemePackage::dark_modern(), ThemePackage::light_modern()],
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

    /// Looks up a registered theme by its identifier.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&ThemePackage> {
        self.themes.iter().find(|t| t.id == id)
    }

    /// Returns all registered themes in display order.
    #[must_use]
    pub fn all(&self) -> &[ThemePackage] {
        &self.themes
    }
}
