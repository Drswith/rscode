//! Typed VS Code workbench color tokens, syntax highlight style, and Modern UI contrast fallback derivation.

use crate::Rgba8;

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

/// Typed color palette covering all 6 VS Code Workbench zones, Editor/Diff canvas,
/// Modern UI floating shell tokens, chrome controls, and ANSI 16 colors.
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
    /// `tab.border`
    pub tab_border: Rgba8,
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
    /// `editorError.foreground`
    pub editor_error_fg: Rgba8,
    /// `editorWarning.foreground`
    pub editor_warning_fg: Rgba8,
    /// `diffEditor.insertedLineBackground`
    pub diff_inserted_line_bg: Rgba8,
    /// `diffEditor.removedLineBackground`
    pub diff_removed_line_bg: Rgba8,
    /// `diffEditor.insertedTextBackground`
    pub diff_inserted_char_bg: Rgba8,
    /// `diffEditor.removedTextBackground`
    pub diff_removed_char_bg: Rgba8,
    /// `panel.background`
    pub panel_bg: Rgba8,
    /// `panel.border`
    pub panel_border: Rgba8,
    /// `panelTitle.activeBorder`
    pub panel_title_active_border: Rgba8,
    /// `panelTitle.activeForeground`
    pub panel_title_active_fg: Rgba8,
    /// `panelTitle.inactiveForeground`
    pub panel_title_inactive_fg: Rgba8,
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
    /// `quickInputList.focusBackground`
    pub quick_input_list_focus_bg: Rgba8,
    /// `quickInputList.focusForeground`
    pub quick_input_list_focus_fg: Rgba8,
    /// `input.background`
    pub input_bg: Rgba8,
    /// `input.foreground`
    pub input_fg: Rgba8,
    /// `input.border`
    pub input_border: Rgba8,
    /// `input.placeholderForeground`
    pub input_placeholder_fg: Rgba8,
    /// `focusBorder`
    pub focus_border: Rgba8,
    /// `badge.background`
    pub badge_bg: Rgba8,
    /// `badge.foreground`
    pub badge_fg: Rgba8,
    /// `modernUI.shellBackground` (recessed tray behind floating Modern UI cards).
    pub shell_bg: Rgba8,
    /// `editorGroupHeader.connectedTabsBackground` (connected tab well backdrop).
    pub connected_tabs_bg: Rgba8,
    /// `tab.divider` (subtle vertical divider between inactive tabs).
    pub tab_divider: Rgba8,
    /// `modernActivityBarItem.activeBackground` (pill fill behind active activity bar icon).
    pub modern_activity_bar_active_bg: Rgba8,
    /// Card outline for floating Modern UI panels (`surface.border` or contrast-derived).
    pub card_border: Rgba8,
    /// Sash grip indicator foreground (`foreground` at 40% alpha / `0x66`).
    pub sash_grip_fg: Rgba8,
    /// `terminal.ansi*` 16-color table.
    pub terminal_ansi: [Rgba8; 16],
}

impl WorkbenchColors {
    /// Standard VS Code dark workbench fallback defaults seeded before overlaying theme JSON keys.
    #[must_use]
    pub const fn vs_dark_defaults() -> Self {
        Self::dark_modern()
    }

    /// Standard VS Code light workbench fallback defaults seeded before overlaying theme JSON keys.
    #[must_use]
    pub const fn vs_light_defaults() -> Self {
        Self::light_modern()
    }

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
            tab_border: Rgba8::rgb(0x2B2B2B),
            editor_bg: Rgba8::rgb(0x1F1F1F),
            editor_fg: Rgba8::rgb(0xCCCCCC),
            editor_line_number_fg: Rgba8::rgb(0x6E7681),
            editor_line_number_active_fg: Rgba8::rgb(0xCCCCCC),
            editor_line_highlight_bg: Rgba8::rgba(0xFFFFFF0A),
            editor_selection_bg: Rgba8::rgba(0x264F78CC),
            editor_cursor_fg: Rgba8::rgb(0xAEAFAD),
            editor_error_fg: Rgba8::rgb(0xF14C4C),
            editor_warning_fg: Rgba8::rgb(0xCCA700),
            diff_inserted_line_bg: Rgba8::rgba(0x9BB95533),
            diff_removed_line_bg: Rgba8::rgba(0xFF000033),
            diff_inserted_char_bg: Rgba8::rgba(0x9CCC2C33),
            diff_removed_char_bg: Rgba8::rgba(0xFF000033),
            panel_bg: Rgba8::rgb(0x181818),
            panel_border: Rgba8::rgb(0x2B2B2B),
            panel_title_active_border: Rgba8::rgb(0x0078D4),
            panel_title_active_fg: Rgba8::rgb(0xCCCCCC),
            panel_title_inactive_fg: Rgba8::rgb(0x9D9D9D),
            status_bar_bg: Rgba8::rgb(0x181818),
            status_bar_fg: Rgba8::rgb(0xCCCCCC),
            status_bar_border: Rgba8::rgb(0x2B2B2B),
            quick_input_bg: Rgba8::rgb(0x222222),
            quick_input_fg: Rgba8::rgb(0xCCCCCC),
            quick_input_list_focus_bg: Rgba8::rgb(0x04395E),
            quick_input_list_focus_fg: Rgba8::rgb(0xFFFFFF),
            input_bg: Rgba8::rgb(0x313131),
            input_fg: Rgba8::rgb(0xCCCCCC),
            input_border: Rgba8::rgb(0x3C3C3C),
            input_placeholder_fg: Rgba8::rgb(0x989898),
            focus_border: Rgba8::rgb(0x0078D4),
            badge_bg: Rgba8::rgb(0x616161),
            badge_fg: Rgba8::rgb(0xF8F8F8),
            shell_bg: Rgba8::rgb(0x121212),
            connected_tabs_bg: Rgba8::rgb(0x212121),
            tab_divider: Rgba8::rgb(0x383838),
            modern_activity_bar_active_bg: Rgba8::rgb(0x313131),
            card_border: Rgba8::rgb(0x2B2B2B),
            sash_grip_fg: Rgba8::rgba(0xCCCCCC66),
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
            tab_inactive_fg: Rgba8::rgb(0x616161),
            tab_border: Rgba8::rgb(0xE5E5E5),
            editor_bg: Rgba8::rgb(0xFFFFFF),
            editor_fg: Rgba8::rgb(0x3B3B3B),
            editor_line_number_fg: Rgba8::rgb(0x6E7681),
            editor_line_number_active_fg: Rgba8::rgb(0x171184),
            editor_line_highlight_bg: Rgba8::rgba(0x0000000A),
            editor_selection_bg: Rgba8::rgba(0xADD6FFCC),
            editor_cursor_fg: Rgba8::rgb(0x000000),
            editor_error_fg: Rgba8::rgb(0xE51400),
            editor_warning_fg: Rgba8::rgb(0xBF8803),
            diff_inserted_line_bg: Rgba8::rgba(0x9BB95533),
            diff_removed_line_bg: Rgba8::rgba(0xFF000033),
            diff_inserted_char_bg: Rgba8::rgba(0x9CCC2C66),
            diff_removed_char_bg: Rgba8::rgba(0xFF000033),
            panel_bg: Rgba8::rgb(0xF8F8F8),
            panel_border: Rgba8::rgb(0xE5E5E5),
            panel_title_active_border: Rgba8::rgb(0x005FB8),
            panel_title_active_fg: Rgba8::rgb(0x3B3B3B),
            panel_title_inactive_fg: Rgba8::rgb(0x3B3B3B),
            status_bar_bg: Rgba8::rgb(0xF8F8F8),
            status_bar_fg: Rgba8::rgb(0x3B3B3B),
            status_bar_border: Rgba8::rgb(0xE5E5E5),
            quick_input_bg: Rgba8::rgb(0xF8F8F8),
            quick_input_fg: Rgba8::rgb(0x3B3B3B),
            quick_input_list_focus_bg: Rgba8::rgb(0x005FB8),
            quick_input_list_focus_fg: Rgba8::rgb(0xFFFFFF),
            input_bg: Rgba8::rgb(0xFFFFFF),
            input_fg: Rgba8::rgb(0x3B3B3B),
            input_border: Rgba8::rgb(0xCECECE),
            input_placeholder_fg: Rgba8::rgb(0x767676),
            focus_border: Rgba8::rgb(0x005FB8),
            badge_bg: Rgba8::rgb(0xCCCCCC),
            badge_fg: Rgba8::rgb(0x3B3B3B),
            shell_bg: Rgba8::rgb(0xECECEF),
            connected_tabs_bg: Rgba8::rgb(0xEFEFF2),
            tab_divider: Rgba8::rgb(0xCECECE),
            modern_activity_bar_active_bg: Rgba8::rgb(0xD6D6D6),
            card_border: Rgba8::rgb(0xE5E5E5),
            sash_grip_fg: Rgba8::rgba(0x3B3B3B66),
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

/// Applies a single VS Code workbench color key onto `colors` and captures any Modern UI metadata.
///
/// Shared by both `ThemeLoader` and runtime `workbench.colorCustomizations` overlays.
pub(crate) fn apply_color_key(
    colors: &mut WorkbenchColors,
    modern: &mut ModernUiInputs,
    key: &str,
    value: Rgba8,
) {
    match key {
        "foreground" => modern.base_fg = Some(value),
        "titleBar.activeBackground" => colors.title_bar_bg = value,
        "titleBar.activeForeground" => colors.title_bar_fg = value,
        "titleBar.border" => colors.title_bar_border = value,
        "activityBar.background" => colors.activity_bar_bg = value,
        "activityBar.foreground" => colors.activity_bar_fg = value,
        "activityBar.inactiveForeground" => colors.activity_bar_inactive_fg = value,
        "activityBar.activeBackground" => modern.activity_bar_active_bg = Some(value),
        "activityBar.activeBorder" => colors.activity_bar_active_border = value,
        "sideBar.background" => colors.side_bar_bg = value,
        "sideBar.foreground" => colors.side_bar_fg = value,
        "sideBar.border" => colors.side_bar_border = value,
        "list.activeSelectionBackground" => colors.list_active_selection_bg = value,
        "list.hoverBackground" => colors.list_hover_bg = value,
        "editorGroupHeader.tabsBackground" => colors.tab_bar_bg = value,
        "editorGroupHeader.connectedTabsBackground" => {
            modern.connected_tabs_bg = Some(value);
            colors.connected_tabs_bg = value;
        }
        "tab.activeBackground" => colors.tab_active_bg = value,
        "tab.activeForeground" => colors.tab_active_fg = value,
        "tab.activeBorderTop" => colors.tab_active_border_top = value,
        "tab.inactiveBackground" => colors.tab_inactive_bg = value,
        "tab.inactiveForeground" => colors.tab_inactive_fg = value,
        "tab.border" => colors.tab_border = value,
        "tab.divider" => {
            modern.tab_divider = Some(value);
            colors.tab_divider = value;
        }
        "editor.background" => colors.editor_bg = value,
        "editor.foreground" => colors.editor_fg = value,
        "editorLineNumber.foreground" => colors.editor_line_number_fg = value,
        "editorLineNumber.activeForeground" => colors.editor_line_number_active_fg = value,
        "editor.lineHighlightBackground" => colors.editor_line_highlight_bg = value,
        "editor.selectionBackground" => colors.editor_selection_bg = value,
        "editorCursor.foreground" => colors.editor_cursor_fg = value,
        "editorError.foreground" => colors.editor_error_fg = value,
        "editorWarning.foreground" => colors.editor_warning_fg = value,
        "diffEditor.insertedLineBackground" => colors.diff_inserted_line_bg = value,
        "diffEditor.removedLineBackground" => colors.diff_removed_line_bg = value,
        "diffEditor.insertedTextBackground" => colors.diff_inserted_char_bg = value,
        "diffEditor.removedTextBackground" => colors.diff_removed_char_bg = value,
        "panel.background" => colors.panel_bg = value,
        "panel.border" => colors.panel_border = value,
        "panelTitle.activeBorder" => colors.panel_title_active_border = value,
        "panelTitle.activeForeground" => colors.panel_title_active_fg = value,
        "panelTitle.inactiveForeground" => colors.panel_title_inactive_fg = value,
        "statusBar.background" => colors.status_bar_bg = value,
        "statusBar.foreground" => colors.status_bar_fg = value,
        "statusBar.border" => colors.status_bar_border = value,
        "quickInput.background" => colors.quick_input_bg = value,
        "quickInput.foreground" => colors.quick_input_fg = value,
        "quickInputList.focusBackground" => colors.quick_input_list_focus_bg = value,
        "quickInputList.focusForeground" => colors.quick_input_list_focus_fg = value,
        "input.background" => colors.input_bg = value,
        "input.foreground" => colors.input_fg = value,
        "input.border" => colors.input_border = value,
        "input.placeholderForeground" => colors.input_placeholder_fg = value,
        "focusBorder" => colors.focus_border = value,
        "badge.background" => colors.badge_bg = value,
        "badge.foreground" => colors.badge_fg = value,
        "modernUI.shellBackground" => {
            modern.shell_bg = Some(value);
            colors.shell_bg = value;
        }
        "modernActivityBarItem.activeBackground" => {
            modern.modern_activity_bar_active_bg = Some(value);
            colors.modern_activity_bar_active_bg = value;
        }
        "surface.border" => {
            modern.surface_border = Some(value);
            colors.card_border = value;
        }
        "modernUI.cardBorder" => {
            modern.card_border = Some(value);
            colors.card_border = value;
        }
        "modernUI.sashGripForeground" => {
            modern.sash_grip_fg = Some(value);
            colors.sash_grip_fg = value;
        }
        _ => {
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
            if let Some(idx) = ANSI_KEYS.iter().position(|&k| k == key) {
                colors.terminal_ansi[idx] = value;
            }
        }
    }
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

    colors.modern_activity_bar_active_bg = inputs
        .modern_activity_bar_active_bg
        .or(inputs.activity_bar_active_bg)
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
