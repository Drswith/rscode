//! Runtime `workbench.colorCustomizations` and `editor.tokenColorCustomizations` overlay synthesis.
//!
//! Produces a fresh immutable [`ThemePackage`] snapshot without mutating any base theme file on disk.

use serde_json::Value;

use crate::syntax::{RawTokenColorRule, SyntaxCapture, apply_textmate_settings};
use crate::tokens::{
    ExplicitSubpaletteFlags, FallbackSources, ModernUiInputs, apply_color_key,
    derive_modern_ui_tokens, derive_ui_subpalettes,
};
use crate::{HighlightStyle, Rgba8, ThemePackage};

impl ThemePackage {
    /// Returns `true` if a VS Code customization scope key (e.g. `"Dark 2026"`, `"2026 Dark"`,
    /// `"dark-2026"`, `"Light Modern"`) matches this theme (case-insensitive with alias resolution).
    #[must_use]
    pub fn matches_theme_scope(&self, scope: &str) -> bool {
        let needle = normalize_theme_key(scope);
        if needle.is_empty() {
            return false;
        }
        if needle == normalize_theme_key(&self.id) || needle == normalize_theme_key(&self.label) {
            return true;
        }
        // Extension themes use publisher.extension.settings-id as their registry key.
        if self.id.splitn(3, '.').nth(2) == Some(needle.as_str()) {
            return true;
        }
        canonical_builtin_id(&needle).is_some_and(|canon| canon == normalize_theme_key(&self.id))
    }

    /// Returns a new [`ThemePackage`] with `workbench.colorCustomizations` overlaid.
    ///
    /// Global entries apply first; matching theme-scoped blocks (`"[Dark 2026]": { ... }`)
    /// override globals. `"default"` restores the registry fallback for the editor and panel backgrounds.
    /// Invalid hex strings or unknown keys are ignored gracefully.
    #[must_use]
    pub fn with_color_customizations(&self, customizations: &Value) -> Self {
        let Some(root) = customizations.as_object() else {
            return self.clone();
        };

        let mut next = self.clone();
        let mut modern = ModernUiInputs {
            is_dark: self.is_dark,
            base_fg: None,
            activity_bar_active_bg: None,
            surface_border: None,
            shell_bg: Some(next.colors.shell_bg),
            connected_tabs_bg: self.connected_tabs_override,
            tab_divider: Some(next.colors.tab_divider),
            modern_activity_bar_active_bg: Some(next.colors.modern_activity_bar_active_bg),
            card_border: Some(next.colors.card_border),
            sash_grip_fg: Some(next.colors.sash_grip_fg),
        };
        let mut base_surface_changed = false;
        let mut fg_changed = false;
        let mut explicit_modern = ExplicitModernFlags::default();
        let mut explicit_sub = ExplicitSubpaletteFlags::all_explicit();
        let mut sources = FallbackSources::default();

        let theme_scopes = root.iter().filter_map(|(key, value)| {
            let scope = unwrap_theme_scope_key(key)?;
            value
                .as_object()
                .filter(|_| self.matches_theme_scope(scope))
        });
        for (key, value) in std::iter::once(root).chain(theme_scopes).flatten() {
            let hex = match value.as_str() {
                Some("default") if key == "editor.background" => next.default_editor_bg,
                Some("default") if key == "editorGroupHeader.connectedTabsBackground" => {
                    modern.connected_tabs_bg = None;
                    continue;
                }
                Some("default") if key == "editorGroupHeader.tabsBackground" && !next.is_high_contrast() => {
                    crate::WorkbenchColors::default_tab_bar_bg(next.is_dark)
                }
                Some("default") if key == "panel.background" => {
                    next.explicit_panel_bg = false;
                    continue;
                }
                Some("default") if let Some(hc) = &mut next.high_contrast => {
                    hc.record(key, None);
                    match key.as_str() {
                        "sideBar.background" | "activityBar.background" | "titleBar.activeBackground"
                        | "statusBar.background" => next.default_editor_bg,
                        _ => continue,
                    }
                }
                Some(color) => {
                    let Some(hex) = Rgba8::parse_vscode_hex(color) else {
                        continue;
                    };
                    hex
                }
                None => continue,
            };
            next.explicit_panel_bg |= key == "panel.background";
            if let Some(hc) = &mut next.high_contrast {
                hc.record(key, Some(hex));
            }
            record_overlay_flags(
                key,
                &mut base_surface_changed,
                &mut fg_changed,
                &mut explicit_modern,
            );
            apply_color_key(
                &mut next.colors,
                &mut modern,
                &mut explicit_sub,
                &mut sources,
                key,
                hex,
            );
        }
        if !next.explicit_panel_bg {
            next.colors.panel_bg = next.colors.editor_bg;
        }

        // Re-derive non-overridden Modern UI tokens if the overlay changed core surfaces or foreground.
        next.connected_tabs_override = modern.connected_tabs_bg;
        if base_surface_changed || fg_changed || next.is_high_contrast() {
            if base_surface_changed {
                if !explicit_modern.shell_bg {
                    modern.shell_bg = None;
                }
                if !explicit_modern.tab_divider {
                    modern.tab_divider = None;
                }
                if !explicit_modern.modern_activity_bar_active_bg {
                    modern.modern_activity_bar_active_bg = None;
                }
                if !explicit_modern.card_border {
                    modern.card_border = None;
                }
            }
            if fg_changed && !explicit_modern.sash_grip_fg {
                modern.sash_grip_fg = None;
            }
            if let Some(hc) = next.high_contrast {
                hc.resolve(&mut next.colors, &mut modern, &mut explicit_sub);
            }
            derive_modern_ui_tokens(&mut next.colors, &modern);
            derive_ui_subpalettes(&mut next.colors, &modern, &explicit_sub, &sources);
        } else {
            next.colors.resolve_connected_tabs(modern.connected_tabs_bg);
        }

        next
    }

    /// Returns a new [`ThemePackage`] with `editor.tokenColorCustomizations` overlaid.
    ///
    /// Supports shorthand keys (`comments`, `strings`, `keywords`, `numbers`, `types`,
    /// `functions`, `variables`), `textMateRules`, and theme-scoped blocks (`"[Dark 2026]"`).
    #[must_use]
    pub fn with_token_color_customizations(&self, customizations: &Value) -> Self {
        let Some(root) = customizations.as_object() else {
            return self.clone();
        };

        let mut next = self.clone();

        // Pass 1: global rules.
        apply_token_customization_object(&mut next.syntax_table, root);

        // Pass 2: theme-scoped blocks (`"[Dark 2026]"`).
        for (key, value) in root {
            let Some(scope) = unwrap_theme_scope_key(key) else {
                continue;
            };
            if !self.matches_theme_scope(scope) {
                continue;
            }
            if let Some(scoped_obj) = value.as_object() {
                apply_token_customization_object(&mut next.syntax_table, scoped_obj);
            }
        }

        next
    }

    /// Returns a new [`ThemePackage`] with both optional workbench color and token color overlays applied.
    #[must_use]
    pub fn with_customizations(
        &self,
        color_customizations: Option<&Value>,
        token_color_customizations: Option<&Value>,
    ) -> Self {
        let mut next = match color_customizations {
            Some(v) => self.with_color_customizations(v),
            None => self.clone(),
        };
        if let Some(v) = token_color_customizations {
            next = next.with_token_color_customizations(v);
        }
        next
    }
}

#[derive(Default)]
struct ExplicitModernFlags {
    shell_bg: bool,
    tab_divider: bool,
    modern_activity_bar_active_bg: bool,
    card_border: bool,
    sash_grip_fg: bool,
}

fn record_overlay_flags(
    key: &str,
    base_surface_changed: &mut bool,
    fg_changed: &mut bool,
    explicit: &mut ExplicitModernFlags,
) {
    match key {
        "editor.background"
        | "sideBar.background"
        | "titleBar.activeBackground"
        | "activityBar.background" => *base_surface_changed = true,
        "foreground" | "editor.foreground" => *fg_changed = true,
        "modernUI.shellBackground" => explicit.shell_bg = true,
        "tab.divider" => explicit.tab_divider = true,
        "modernActivityBarItem.activeBackground" | "activityBar.activeBackground" => {
            explicit.modern_activity_bar_active_bg = true;
        }
        "surface.border" | "modernUI.cardBorder" => explicit.card_border = true,
        "modernUI.sashGripForeground" => explicit.sash_grip_fg = true,
        _ => {}
    }
}

fn unwrap_theme_scope_key(key: &str) -> Option<&str> {
    let trimmed = key.trim();
    trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
}

pub(crate) fn normalize_theme_key(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .replace('_', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
}

/// Resolves canonical built-in theme aliases (case- and separator-normalized).
pub(crate) fn canonical_builtin_id(normalized: &str) -> Option<&'static str> {
    match normalized {
        "dark-2026" | "2026-dark" | "default-dark-2026" => Some("dark-2026"),
        "light-2026" | "2026-light" | "default-light-2026" => Some("light-2026"),
        "dark-modern" | "default-dark-modern" => Some("dark-modern"),
        "light-modern" | "default-light-modern" => Some("light-modern"),
        "dark+" | "dark-plus" | "default-dark+" | "default-dark-plus" => Some("dark-plus"),
        "light+" | "light-plus" | "default-light+" | "default-light-plus" => Some("light-plus"),
        _ => None,
    }
}

fn apply_token_customization_object(
    table: &mut [HighlightStyle],
    obj: &serde_json::Map<String, Value>,
) {
    const SHORTHANDS: &[(&str, &[SyntaxCapture])] = &[
        ("comments", &[SyntaxCapture::Comment]),
        (
            "strings",
            &[SyntaxCapture::String, SyntaxCapture::StringEscape],
        ),
        (
            "keywords",
            &[
                SyntaxCapture::Keyword,
                SyntaxCapture::KeywordControl,
                SyntaxCapture::Operator,
            ],
        ),
        ("numbers", &[SyntaxCapture::Number]),
        (
            "types",
            &[
                SyntaxCapture::Type,
                SyntaxCapture::BuiltinType,
                SyntaxCapture::Interface,
                SyntaxCapture::Struct,
                SyntaxCapture::Enum,
            ],
        ),
        (
            "functions",
            &[
                SyntaxCapture::Function,
                SyntaxCapture::Method,
                SyntaxCapture::Macro,
            ],
        ),
        (
            "variables",
            &[
                SyntaxCapture::Variable,
                SyntaxCapture::Parameter,
                SyntaxCapture::Property,
            ],
        ),
    ];

    for (key, captures) in SHORTHANDS {
        if let Some(val) = obj.get(*key) {
            for capture in *captures {
                if let Some(slot) = table.get_mut(*capture as usize) {
                    apply_shorthand_value(slot, val);
                }
            }
        }
    }

    if let Some(Value::Array(rules)) = obj.get("textMateRules") {
        for raw_rule in rules {
            let Ok(rule) = serde_json::from_value::<RawTokenColorRule>(raw_rule.clone()) else {
                continue;
            };
            apply_textmate_rule_overlay(table, &rule);
        }
    }
}

fn apply_shorthand_value(style: &mut HighlightStyle, value: &Value) {
    match value {
        Value::String(hex_str) => {
            if let Some(color) = Rgba8::parse_vscode_hex(hex_str) {
                style.fg = Some(color);
            }
        }
        Value::Object(map) => {
            if let Some(color) = map
                .get("foreground")
                .and_then(Value::as_str)
                .and_then(Rgba8::parse_vscode_hex)
            {
                style.fg = Some(color);
            }
            if let Some(fs) = map.get("fontStyle").and_then(Value::as_str) {
                if fs.trim().is_empty() {
                    style.bold = false;
                    style.italic = false;
                    style.underline = false;
                } else {
                    let (b, i, u) = crate::syntax::parse_font_style(fs);
                    style.bold = b;
                    style.italic = i;
                    style.underline = u;
                }
            }
        }
        _ => {}
    }
}

fn apply_textmate_rule_overlay(table: &mut [HighlightStyle], rule: &RawTokenColorRule) {
    let Some(scope) = &rule.scope else {
        for slot in table.iter_mut() {
            apply_textmate_settings(slot, &rule.settings);
        }
        return;
    };

    for (id, _, targets) in SyntaxCapture::style_slots() {
        let mut matched = false;
        scope.for_each_selector(|sel| {
            if matched {
                return;
            }
            for target in targets {
                if sel == *target
                    || (target.starts_with(sel) && target.as_bytes().get(sel.len()) == Some(&b'.'))
                {
                    matched = true;
                    break;
                }
            }
        });
        if matched && let Some(slot) = table.get_mut(usize::from(id.0)) {
            apply_textmate_settings(slot, &rule.settings);
        }
    }
}
