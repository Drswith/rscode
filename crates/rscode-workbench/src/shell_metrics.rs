//! 3-state Modern UI shell geometry (`Modern default`, `Modern compact`, `Classic`).
//!
//! Resolved strictly when settings change so settled frames perform zero heap allocations.

use cpui::{Color, Style};
use rscode_workspace::ResolvedSettings;
use serde_json::{Map, Value};

// Keep behavioral preferences separate from geometry so changes never invalidate the grid.
pub(crate) struct ShellPreferences {
    pub hover_delay_ms: Option<u64>,
    pub show_tips: bool,
    pub git_sync: bool,
    pub debug_color: bool,
    pub show_blame: bool,
    pub screen_reader: bool,
    pub native_title_bar: bool,
}

impl ShellPreferences {
    pub fn from_resolved(settings: &ResolvedSettings) -> Self {
        let enabled = |key| settings.effective_value(key, None).and_then(|v| v.as_bool()).unwrap_or(true);
        Self {
            hover_delay_ms: settings.effective_value("workbench.hover.delay", None).and_then(|v| v.as_u64()),
            show_tips: enabled("workbench.tips.enabled"),
            git_sync: enabled("git.enableStatusBarSync"),
            debug_color: enabled("debug.enableStatusBarColor"),
            show_blame: enabled("git.blame.statusBarItem.enabled"),
            native_title_bar: settings.effective_value("window.titleBarStyle", None)
                .as_ref().and_then(Value::as_str) == Some("native"),
            screen_reader: settings.effective_value("editor.accessibilitySupport", None)
                .as_ref().and_then(Value::as_str) == Some("on"),
        }
    }
}

/// High-level workbench chrome mode (`ADR-0004` Decision C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShellMode {
    /// `workbench.experimental.modernUI = false`: legacy `1px` hard borders, flush panes, uppercase headers.
    Classic,
    /// `workbench.experimental.modernUI = true`, `window.density.layout = "compact"`: zero gap/radius, 2026 tokens.
    ModernCompact,
    /// `workbench.experimental.modernUI = true`, `window.density.layout = "default"`: floating rounded cards.
    #[default]
    ModernDefault,
}

/// Editor tab bar rendering style inside Modern UI modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorTabStyle {
    /// Active tab merges seamlessly into `editor.background`; inactive tabs sit in connected trough.
    Connected,
    /// Active tab rendered as a rounded capsule pill.
    #[default]
    Pill,
}

/// Default rounded corner radius (logical px) for floating Modern UI cards.
pub const DEFAULT_CARD_RADIUS: f32 = 8.0;
/// Default spacing gap (logical px) between floating Modern UI cards.
pub const DEFAULT_CARD_SPACING: f32 = 4.0;
/// Standard Classic Activity Bar width in logical pixels.
pub const ACTIVITY_BAR_WIDTH: f32 = 48.0;
/// Modern UI Activity Bar width in logical pixels (`specs/vscode-1.151.1-ref/ref-dom-boxes.json`).
pub const ACTIVITY_BAR_MODERN_WIDTH: f32 = 44.0;
/// Compact Activity Bar width in logical pixels (`workbench.activityBar.compact = true`).
pub const COMPACT_ACTIVITY_BAR_WIDTH: f32 = 36.0;
/// Classic Status Bar height in logical pixels.
pub const STATUS_BAR_CLASSIC_HEIGHT: f32 = 22.0;
/// Modern UI Status Bar height in logical pixels (`specs/vscode-1.151.1-ref/ref-dom-boxes.json`).
pub const STATUS_BAR_MODERN_HEIGHT: f32 = 28.0;

/// Copyable shell geometry and chrome configuration snapshot consumed on every frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellMetrics {
    /// Active chrome mode (`ModernDefault`, `ModernCompact`, or `Classic`).
    pub mode: ShellMode,
    /// Floating card corner radius (`0.0..=8.0`).
    pub corner_radius: f32,
    /// Gap between floating cards (`0.0..=16.0`).
    pub spacing: f32,
    /// Active tab style (`connected` or `pill`).
    pub tab_style: EditorTabStyle,
    /// Whether ordinary tabs use the 400px fit limit.
    pub fit_tabs: bool,
    /// Whether pinned tabs use fixed 80px slots.
    pub shrink_pinned_tabs: bool,
    /// Whether inactive tabs reserve trailing space for close `×`.
    pub tab_action_reserve_space: bool,
    /// Whether sidebar/panel view headers render in uppercase.
    pub uppercase_view_headers: bool,
    /// Whether the Activity Bar uses compact width and icon sizing.
    pub activity_bar_compact: bool,
}

impl Default for ShellMetrics {
    fn default() -> Self {
        Self::modern_default()
    }
}

impl ShellMetrics {
    /// Default VS Code 1.151.1 `Modern default` card shell metrics.
    #[must_use]
    pub const fn modern_default() -> Self {
        Self {
            mode: ShellMode::ModernDefault,
            corner_radius: DEFAULT_CARD_RADIUS,
            spacing: DEFAULT_CARD_SPACING,
            tab_style: EditorTabStyle::Pill,
            fit_tabs: true,
            shrink_pinned_tabs: false,
            tab_action_reserve_space: false,
            uppercase_view_headers: false,
            activity_bar_compact: false,
        }
    }

    /// Seamless flush `Modern compact` shell preserving 2026 palette, modern tabs, and sentence-case headers.
    #[must_use]
    pub const fn modern_compact() -> Self {
        Self {
            mode: ShellMode::ModernCompact,
            corner_radius: 0.0,
            spacing: 0.0,
            tab_style: EditorTabStyle::Pill,
            fit_tabs: true,
            shrink_pinned_tabs: false,
            tab_action_reserve_space: false,
            uppercase_view_headers: false,
            activity_bar_compact: false,
        }
    }

    /// Legacy 2023 `Classic` shell (`1px` hard borders, flush edges, uppercase headers, always-reserved tab close slot).
    #[must_use]
    pub const fn classic() -> Self {
        Self {
            mode: ShellMode::Classic,
            corner_radius: 0.0,
            spacing: 0.0,
            tab_style: EditorTabStyle::Connected,
            fit_tabs: true,
            shrink_pinned_tabs: false,
            tab_action_reserve_space: true,
            uppercase_view_headers: true,
            activity_bar_compact: false,
        }
    }

    /// Resolves [`ShellMetrics`] from an immutable [`ResolvedSettings`] snapshot.
    #[must_use]
    pub fn from_resolved(resolved: &ResolvedSettings) -> Self {
        let fit_tabs = !matches!(resolved.effective_value("workbench.editor.tabSizing", None)
            .as_ref().and_then(Value::as_str), Some("shrink" | "fixed"));
        let shrink_pinned_tabs = resolved.effective_value("workbench.editor.pinnedTabSizing", None)
            .as_ref().and_then(Value::as_str) == Some("shrink");
        if !resolved.workbench_modern_ui() {
            return Self { fit_tabs, shrink_pinned_tabs, ..Self::classic() };
        }
        let density = resolved.window_density_layout();
        let is_compact = density.trim().eq_ignore_ascii_case("compact");
        let sizes = resolved.workbench_size_customizations();
        let (mode, corner_radius, spacing) = if is_compact {
            (ShellMode::ModernCompact, 0.0, 0.0)
        } else {
            let radius = read_size_customization(&sizes, "panels", "cornerRadius")
                .unwrap_or(DEFAULT_CARD_RADIUS)
                .clamp(0.0, 8.0);
            let gap = read_size_customization(&sizes, "panels", "spacing")
                .unwrap_or(DEFAULT_CARD_SPACING)
                .clamp(0.0, 16.0);
            (ShellMode::ModernDefault, radius, gap)
        };
        Self {
            mode,
            corner_radius,
            spacing,
            // Legacy "connected" settings use the same capsule as "pill".
            tab_style: EditorTabStyle::Pill,
            fit_tabs,
            shrink_pinned_tabs,
            tab_action_reserve_space: resolved.workbench_tab_action_reserve_space(),
            uppercase_view_headers: resolved.workbench_modern_ui_uppercase_view_headers(),
            activity_bar_compact: resolved.workbench_activity_bar_compact(),
        }
    }

    /// Returns `true` when either `Modern default` or `Modern compact` is active.
    #[must_use]
    pub const fn is_modern(&self) -> bool {
        !matches!(self.mode, ShellMode::Classic)
    }

    /// Returns `true` when floating rounded cards and inter-card gaps are active.
    #[must_use]
    pub const fn is_floating_cards(&self) -> bool {
        matches!(self.mode, ShellMode::ModernDefault)
    }

    /// Returns `true` when legacy `1px` hard chrome borders should be drawn.
    #[must_use]
    pub const fn has_hard_chrome_borders(&self) -> bool {
        matches!(self.mode, ShellMode::Classic)
    }

    /// activitybarPart.ts:153-161 halves the lane padding at compact window density.
    #[must_use]
    pub const fn activity_bar_width(&self) -> f32 {
        if !self.is_modern() {
            return ACTIVITY_BAR_WIDTH;
        }
        let width = if self.activity_bar_compact {
            COMPACT_ACTIVITY_BAR_WIDTH
        } else {
            ACTIVITY_BAR_MODERN_WIDTH
        };
        if matches!(self.mode, ShellMode::ModernCompact) { width - 4.0 } else { width }
    }

    /// `statusbarPart.ts` adds 6px to the 22px base in Modern UI, 4px in Compact.
    #[must_use]
    pub const fn status_bar_height(&self) -> f32 {
        match self.mode {
            ShellMode::ModernDefault => STATUS_BAR_MODERN_HEIGHT,
            ShellMode::ModernCompact => STATUS_BAR_CLASSIC_HEIGHT + 4.0,
            ShellMode::Classic => STATUS_BAR_CLASSIC_HEIGHT,
        }
    }

    /// Top and bottom padding from `floatingPanels.css` for the shell-colored status bar.
    pub(crate) const fn status_bar_padding(&self) -> (f32, f32) {
        match self.mode {
            ShellMode::ModernDefault => (0.0, 4.0),
            ShellMode::ModernCompact => (2.0, 2.0),
            ShellMode::Classic => (0.0, 0.0),
        }
    }

    /// Height shared by the painted items and their hit targets.
    #[must_use]
    pub const fn status_bar_item_height(&self) -> f32 {
        let (top, bottom) = self.status_bar_padding();
        self.status_bar_height() - top - bottom
    }

    /// Returns the effective Pane/Accordion header height (`28px` Modern, `22px` Classic).
    #[must_use]
    pub const fn pane_header_height(&self) -> f32 {
        if self.is_modern() { 28.0 } else { 22.0 }
    }

    /// Returns the effective Editor Tab Bar height (`32px` Modern, `24px` compact, `35px` Classic).
    #[must_use]
    pub const fn editor_tab_bar_height(&self) -> f32 {
        match self.mode {
            ShellMode::ModernDefault => 32.0,
            ShellMode::ModernCompact => 24.0,
            ShellMode::Classic => 35.0,
        }
    }

    /// Returns the effective Editor Tab height (`25px` Modern, `20px` compact, `35px` Classic).
    #[must_use]
    pub const fn editor_tab_height(&self) -> f32 {
        match self.mode {
            ShellMode::ModernDefault => 25.0,
            ShellMode::ModernCompact => 20.0,
            ShellMode::Classic => 35.0,
        }
    }

    // Horizontal view drag targets keep their pitch independently of panel density.
    pub(crate) const fn activity_bar_row_height(&self) -> f32 {
        if self.is_modern() { crate::layout::ACTIVITY_BAR_ROW_HEIGHT } else { 35.0 }
    }

    /// Returns the effective Panel Header / Tab height (`32px` Modern, `26px` compact, `35px` Classic).
    #[must_use]
    pub const fn panel_header_height(&self) -> f32 {
        match self.mode {
            ShellMode::ModernDefault => 32.0,
            ShellMode::ModernCompact => 26.0,
            ShellMode::Classic => 35.0,
        }
    }

    /// Selects between uppercase (`Classic` or explicit opt-in) and sentence-case view headers.
    #[must_use]
    pub const fn header_label<'a>(
        &self,
        upper: &'a str,
        sentence: &'a str,
    ) -> &'a str {
        if self.uppercase_view_headers {
            upper
        } else {
            sentence
        }
    }

    /// Applies floating card styling (`rounded(radius).border(1, border)`) in `Modern default`,
    /// or plain background fill in `Modern compact` / `Classic`.
    #[must_use]
    pub fn apply_card_style(&self, base: Style, bg: Color, border: Color) -> Style {
        let styled = base.bg(bg).overflow_hidden();
        if self.is_floating_cards() {
            if self.corner_radius > 0.0 {
                styled.rounded(self.corner_radius).border(1, border)
            } else {
                styled.border(1, border)
            }
        } else {
            styled
        }
    }
}

/// Reads a numeric override from `workbench.sizeCustomizations`, accepting both nested
/// (`{ "panels": { "spacing": 8 } }`) and dotted (`{ "panels.spacing": 8 }`) forms.
fn read_size_customization(map: &Map<String, Value>, section: &str, field: &str) -> Option<f32> {
    let dotted = format!("{section}.{field}");
    if let Some(v) = map.get(&dotted).and_then(Value::as_f64) {
        return Some(v as f32);
    }
    map.get(section)
        .and_then(Value::as_object)
        .and_then(|sub| sub.get(field))
        .and_then(Value::as_f64)
        .map(|v| v as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_refresh_independently_of_grid_geometry() {
        use crate::{Platform, WorkbenchApp, vsc_ui::VscHoverTooltip};

        let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
        let before = app.shell_metrics;
        let settings = r#"{
            "workbench.hover.delay": 42,
            "workbench.tips.enabled": false,
            "git.enableStatusBarSync": false,
            "debug.enableStatusBarColor": false,
            "git.blame.statusBarItem.enabled": false,
            "editor.accessibilitySupport": "on"
        }"#;
        app.apply_resolved_settings(ResolvedSettings::from_jsonc_layers(Some(settings), None).unwrap());
        let prefs = &app.shell_preferences;
        assert_eq!(VscHoverTooltip::managed_delay(&app).as_millis(), 42);
        assert!(!prefs.git_sync && !prefs.show_blame && !prefs.debug_color && !prefs.show_tips);
        assert!(prefs.screen_reader);
        assert_eq!(app.shell_metrics, before);

        app.apply_resolved_settings(ResolvedSettings::from_jsonc_layers(None, None).unwrap());
        assert_eq!(VscHoverTooltip::managed_delay(&app).as_millis(), 1500);
        assert!(app.shell_preferences.git_sync && app.shell_preferences.show_tips);
        assert!(!app.shell_preferences.screen_reader);
    }

    #[test]
    fn resolves_all_three_shell_modes_and_clamps_size_customizations() {
        let default_res = ResolvedSettings::from_jsonc_layers(None, None).unwrap();
        let m_def = ShellMetrics::from_resolved(&default_res);
        assert_eq!(m_def.mode, ShellMode::ModernDefault);
        assert_eq!(m_def.corner_radius, 8.0);
        assert_eq!(m_def.spacing, 4.0);
        assert_eq!(m_def.tab_style, EditorTabStyle::Pill);
        assert!(!m_def.uppercase_view_headers);
        assert!(!m_def.tab_action_reserve_space);
        assert!(!m_def.activity_bar_compact);
        assert_eq!(m_def.activity_bar_width(), 44.0);
        assert_eq!(m_def.status_bar_height(), 28.0);
        assert_eq!(m_def.status_bar_item_height(), 24.0);
        assert_eq!(m_def.pane_header_height(), 28.0);
        assert_eq!(m_def.editor_tab_height(), 25.0);
        assert_eq!(m_def.header_label("EXPLORER", "Explorer"), "Explorer");

        let custom = ResolvedSettings::from_jsonc_layers(
            Some(
                r#"{
                    "workbench.sizeCustomizations": {
                        "panels": { "cornerRadius": 12, "spacing": 24 }
                    },
                    "workbench.experimental.modernUIEditorTabStyle": "pill",
                    "workbench.editor.tabActionReserveSpace": true,
                    "workbench.experimental.modernUIUppercaseViewHeaders": true,
                    "workbench.activityBar.compact": true
                }"#,
            ),
            None,
        )
        .unwrap();
        let m_cust = ShellMetrics::from_resolved(&custom);
        assert_eq!(m_cust.corner_radius, 8.0);
        assert_eq!(m_cust.spacing, 16.0);
        assert_eq!(m_cust.tab_style, EditorTabStyle::Pill);
        assert!(m_cust.tab_action_reserve_space);
        assert!(m_cust.uppercase_view_headers);
        assert!(m_cust.activity_bar_compact);
        assert_eq!(m_cust.activity_bar_width(), 36.0);
        assert_eq!(m_cust.header_label("EXPLORER", "Explorer"), "EXPLORER");

        let compact = ResolvedSettings::from_jsonc_layers(
            Some(
                r#"{
                    "window.density.layout": "compact",
                    "workbench.sizeCustomizations": { "panels.cornerRadius": 6, "panels.spacing": 8 }
                }"#,
            ),
            None,
        )
        .unwrap();
        let m_cmp = ShellMetrics::from_resolved(&compact);
        assert_eq!(m_cmp.mode, ShellMode::ModernCompact);
        assert_eq!(m_cmp.corner_radius, 0.0);
        assert_eq!(m_cmp.spacing, 0.0);
        assert_eq!(m_cmp.activity_bar_width(), 40.0);
        assert_eq!(m_cmp.status_bar_height(), 26.0);
        assert_eq!(m_cmp.status_bar_item_height(), 22.0);
        assert_eq!(ShellMetrics { activity_bar_compact: true, ..m_cmp }.activity_bar_width(), 32.0);
        assert!(m_cmp.is_modern());
        assert!(!m_cmp.is_floating_cards());

        let classic = ResolvedSettings::from_jsonc_layers(
            Some(r#"{ "workbench.experimental.modernUI": false }"#),
            None,
        )
        .unwrap();
        let m_cls = ShellMetrics::from_resolved(&classic);
        assert_eq!(m_cls.mode, ShellMode::Classic);
        assert_eq!(m_cls.corner_radius, 0.0);
        assert_eq!(m_cls.spacing, 0.0);
        assert!(m_cls.has_hard_chrome_borders());
        assert!(m_cls.uppercase_view_headers);
        assert_eq!(m_cls.header_label("PROBLEMS", "Problems"), "PROBLEMS");
        assert_eq!(m_cls.activity_bar_width(), 48.0);
        assert_eq!(m_cls.status_bar_height(), 22.0);
        assert_eq!(m_cls.status_bar_item_height(), 22.0);
        assert_eq!(m_cls.pane_header_height(), 22.0);
        assert_eq!(m_cls.editor_tab_height(), 35.0);
    }
}
