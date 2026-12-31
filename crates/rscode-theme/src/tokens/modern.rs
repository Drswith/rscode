//! Modern UI contrast fallback derivation and metadata inputs.
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `extensions/theme-defaults/themes/{2026-dark,2026-light,dark_modern,light_modern}.json`
//! - `src/vs/workbench/common/theme.ts`
//! - `src/vs/platform/theme/common/colorRegistry.ts`

use crate::Rgba8;

use super::WorkbenchColors;

/// Optional explicit Modern UI and supporting colors collected from a theme JSON or overlay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModernUiInputs {
    /// Whether the base theme is dark.
    pub is_dark: bool,
    /// Global `"foreground"` color if declared.
    pub base_fg: Option<Rgba8>,
    /// `"activityBar.activeBackground"` if declared.
    pub activity_bar_active_bg: Option<Rgba8>,
    /// `"surface.border"` if declared.
    pub surface_border: Option<Rgba8>,
    /// `"modernUI.shellBackground"` if explicitly declared.
    pub shell_bg: Option<Rgba8>,
    /// `"editorGroupHeader.connectedTabsBackground"` if explicitly declared.
    pub connected_tabs_bg: Option<Rgba8>,
    /// `"tab.divider"` if explicitly declared.
    pub tab_divider: Option<Rgba8>,
    /// `"modernActivityBarItem.activeBackground"` if explicitly declared.
    pub modern_activity_bar_active_bg: Option<Rgba8>,
    /// Explicit card border override (e.g. from `colorCustomizations`).
    pub card_border: Option<Rgba8>,
    /// Explicit sash grip foreground override (e.g. from `colorCustomizations`).
    pub sash_grip_fg: Option<Rgba8>,
}

impl WorkbenchColors {
    // workbench/common/theme.ts:221–228. High contrast leaves the header transparent.
    pub(crate) fn default_tab_bar_bg(dark: bool) -> Rgba8 {
        Rgba8::rgb(if dark { 0x252526 } else { 0xf3f3f3 })
    }

    pub(crate) fn inherited_pill_hover(&self, strip: Rgba8) -> Rgba8 {
        let active = self.modern_editor_tab_active_bg.blend_over(strip);
        let separation = |fill: Rgba8| fill.contrast_ratio(strip).min(fill.contrast_ratio(active));
        let inherited = separation(self.list_hover_bg.blend_over(strip));
        // A translucent list hover can disappear over the tab strip. Keep the theme's hue.
        let midpoint = strip.mix(active, 0.5);
        if inherited < 1.2 && separation(midpoint) >= 1.2 {
            midpoint
        } else {
            self.list_hover_bg
        }
    }

    pub(crate) fn resolve_connected_tabs(&mut self, background: Option<Rgba8>) {
        self.connected_tabs_bg = background.unwrap_or(self.tab_bar_bg);
        // connectedEditorTabs.css derives the hover fill from the resolved strip.
        self.connected_tab_hover_bg = self.connected_tabs_bg.mix(self.foreground, 0.06);
    }
}

/// Derives contrast-safe Modern UI tokens for any theme omitting 2026 semantic keys.
///
/// Explicit values provided in `inputs` are always preserved verbatim (`Dark 2026 = #191A1B`,
/// `Light 2026 = #FAFAFD`). When `"modernUI.shellBackground"` is omitted, `shell_bg` strictly
/// equals `sideBar.background` with zero pure-black darkening blend (`ADR-0012`). Missing
/// fields (`tab_divider`, `modern_activity_bar_active_bg`, `card_border`,
/// `sash_grip_fg`) are synthesized from `side_bar_bg`, `editor_bg`, and `foreground` so
/// floating cards remain legible across dark, high-contrast black, and light legacy `.vsix`
/// palettes without harsh borders or flat blobs.
pub fn derive_modern_ui_tokens(colors: &mut WorkbenchColors, inputs: &ModernUiInputs) {
    let base_fg = inputs.base_fg.unwrap_or(colors.editor_fg).opaque();
    let editor_bg = colors.editor_bg.opaque();
    let side_bar_bg = colors.side_bar_bg.opaque();

    // Determine effective lightness polarity from actual surface luminance so mislabeled themes stay safe.
    let treat_dark = inputs.is_dark || editor_bg.relative_luminance() < 0.25;

    // `ADR-0012`: never synthesize a recessed pure-black tray behind cards. Pass explicit
    // `modernUI.shellBackground` verbatim; otherwise match `sideBar.background` directly.
    colors.shell_bg = inputs.shell_bg.unwrap_or(side_bar_bg);

    colors.resolve_connected_tabs(inputs.connected_tabs_bg);
    colors.tab_divider = inputs.tab_divider.unwrap_or_else(|| {
        let well = colors.connected_tabs_bg.opaque();
        ensure_separation(well, well.mix(base_fg, 0.20).opaque(), base_fg, 1.15)
    });

    // `menuActivityBar.css:26`: `activityBar.activeBackground` takes precedence over `modernActivityBarItem.activeBackground`.
    colors.modern_activity_bar_active_bg = inputs
        .activity_bar_active_bg
        .or(inputs.modern_activity_bar_active_bg)
        .unwrap_or_else(|| {
            let ab_bg = colors.activity_bar_bg.opaque();
            let ratio = if treat_dark { 0.14 } else { 0.12 };
            ensure_separation(ab_bg, ab_bg.mix(base_fg, ratio).opaque(), base_fg, 1.12)
        });

    colors.card_border = inputs
        .card_border
        .or(inputs.surface_border)
        .unwrap_or_else(|| {
            let sb_border = colors.side_bar_border.blend_over(side_bar_bg);
            let vs_side = sb_border.contrast_ratio(side_bar_bg);
            let vs_shell = sb_border.contrast_ratio(colors.shell_bg.opaque());
            if vs_side >= 1.12 && vs_shell >= 1.12 && vs_side <= 3.5 {
                sb_border
            } else if treat_dark {
                let ratio = if side_bar_bg.relative_luminance() <= 0.002 {
                    0.22
                } else {
                    0.16
                };
                ensure_separation(
                    side_bar_bg,
                    side_bar_bg.mix(base_fg, ratio).opaque(),
                    base_fg,
                    1.15,
                )
            } else {
                ensure_separation(
                    side_bar_bg,
                    side_bar_bg.mix(base_fg, 0.12).opaque(),
                    base_fg,
                    1.12,
                )
            }
        });

    colors.sash_grip_fg = inputs
        .sash_grip_fg
        .unwrap_or_else(|| base_fg.with_alpha(0x66));
}

fn ensure_separation(bg: Rgba8, initial: Rgba8, toward: Rgba8, min_ratio: f32) -> Rgba8 {
    if initial.contrast_ratio(bg) >= min_ratio {
        return initial;
    }
    for step in 1..=8 {
        let t = (step as f32) * 0.06 + 0.15;
        let candidate = bg.mix(toward, t).opaque();
        if candidate.contrast_ratio(bg) >= min_ratio {
            return candidate;
        }
    }
    initial
}
