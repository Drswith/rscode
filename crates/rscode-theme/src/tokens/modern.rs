//! Modern UI contrast fallback derivation and metadata inputs.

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

/// Derives contrast-safe Modern UI tokens for any theme omitting 2026 semantic keys.
///
/// Explicit values provided in `inputs` are always preserved verbatim. Missing fields
/// (`shell_bg`, `connected_tabs_bg`, `tab_divider`, `modern_activity_bar_active_bg`,
/// `card_border`, `sash_grip_fg`) are synthesized from `title_bar_bg`, `side_bar_bg`,
/// `editor_bg`, and `foreground` so floating cards remain legible across dark,
/// high-contrast black, and light legacy `.vsix` palettes without harsh borders or flat blobs.
pub fn derive_modern_ui_tokens(colors: &mut WorkbenchColors, inputs: &ModernUiInputs) {
    let base_fg = inputs.base_fg.unwrap_or(colors.editor_fg).opaque();
    let editor_bg = colors.editor_bg.opaque();
    let side_bar_bg = colors.side_bar_bg.opaque();
    let title_bar_bg = colors.title_bar_bg.opaque();

    let darkest_surface = [title_bar_bg, side_bar_bg, editor_bg]
        .into_iter()
        .min_by(|a, b| a.relative_luminance().total_cmp(&b.relative_luminance()))
        .unwrap_or(side_bar_bg);

    // Determine effective lightness polarity from actual surface luminance so mislabeled themes stay safe.
    let treat_dark = inputs.is_dark || editor_bg.relative_luminance() < 0.25;

    colors.shell_bg = inputs.shell_bg.unwrap_or_else(|| {
        if treat_dark {
            if darkest_surface.relative_luminance() <= 0.002 {
                // Ultra-dark / high-contrast black: nudge subtly lighter so cards never merge into void.
                darkest_surface.mix(base_fg, 0.07).opaque()
            } else {
                let candidate = darkest_surface.mix(Rgba8::rgb(0x000000), 0.28).opaque();
                if candidate == darkest_surface {
                    darkest_surface.mix(base_fg, 0.06).opaque()
                } else {
                    candidate
                }
            }
        } else {
            let candidate = darkest_surface.mix(Rgba8::rgb(0x000000), 0.055).opaque();
            if candidate == darkest_surface {
                darkest_surface.mix(base_fg, 0.06).opaque()
            } else {
                candidate
            }
        }
    });

    colors.connected_tabs_bg = inputs.connected_tabs_bg.unwrap_or_else(|| {
        let base_tab_bg = colors.tab_bar_bg.opaque();
        if treat_dark {
            let candidate = base_tab_bg.mix(base_fg, 0.065).opaque();
            if candidate == base_tab_bg {
                base_tab_bg.mix(Rgba8::rgb(0xFFFFFF), 0.08).opaque()
            } else {
                candidate
            }
        } else {
            let candidate = editor_bg.mix(Rgba8::rgb(0x000000), 0.05).opaque();
            if candidate == editor_bg {
                editor_bg.mix(base_fg, 0.06).opaque()
            } else {
                candidate
            }
        }
    });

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
