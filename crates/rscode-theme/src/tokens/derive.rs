//! Upstream `Code - OSS 1.151.1` `theme.ts` / `titlebarPart.ts` fallback derivation rules
//! for all 7 typed UI sub-palettes (zero hardcoded `#454545`).

use crate::Rgba8;

use super::WorkbenchColors;
use super::modern::ModernUiInputs;
use super::subpalettes::ExplicitSubpaletteFlags;

/// Auxiliary theme colors referenced only during fallback derivation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FallbackSources {
    /// `titleBar.inactiveForeground`
    pub title_bar_inactive_fg: Option<Rgba8>,
    /// `dropdown.background`
    pub dropdown_bg: Option<Rgba8>,
    /// `dropdown.foreground`
    pub dropdown_fg: Option<Rgba8>,
    /// `list.activeSelectionForeground`
    pub list_active_selection_fg: Option<Rgba8>,
    /// `list.dropBackground`
    pub list_drop_bg: Option<Rgba8>,
    /// `widget.border`
    pub widget_border: Option<Rgba8>,
}

/// Derives unset sub-palette tokens following upstream `Code - OSS 1.151.1` fallback chains
/// while preserving every key explicitly declared in the theme or customization overlay.
pub(crate) fn derive_ui_subpalettes(
    colors: &mut WorkbenchColors,
    inputs: &ModernUiInputs,
    explicit: &ExplicitSubpaletteFlags,
    sources: &FallbackSources,
) {
    let is_dark = inputs.is_dark || colors.editor_bg.opaque().relative_luminance() < 0.25;
    let base_fg = inputs.base_fg.unwrap_or(colors.editor_fg).opaque();
    let transparent = Rgba8::rgba(0x00000000);

    // 1. Widget & Surface tokens first (menus/borders reference surface.border & editorWidget.*).
    if !explicit.surface_bg {
        colors.widget_surface.surface_background = colors.side_bar_bg;
    }
    if !explicit.surface_border {
        colors.widget_surface.surface_border = colors.card_border;
    }
    let surface_border = colors.widget_surface.surface_border;

    if !explicit.editor_widget_bg {
        colors.widget_surface.editor_widget_background = colors.side_bar_bg;
    }
    if !explicit.editor_widget_fg {
        colors.widget_surface.editor_widget_foreground = base_fg;
    }
    if !explicit.editor_widget_border {
        let fg = colors.widget_surface.editor_widget_foreground;
        colors.widget_surface.editor_widget_border =
            super::WidgetAndSurfaceTokens::default_editor_border(fg);
    }
    if !explicit.widget_shadow {
        colors.widget_surface.widget_shadow = if is_dark {
            Rgba8::rgba(0x0000005C)
        } else {
            Rgba8::rgba(0x00000029)
        };
    }
    if !explicit.editor_hover_widget_bg {
        colors.widget_surface.editor_hover_widget_background =
            colors.widget_surface.editor_widget_background;
    }
    if !explicit.editor_hover_widget_fg {
        colors.widget_surface.editor_hover_widget_foreground =
            colors.widget_surface.editor_widget_foreground;
    }
    if !explicit.editor_hover_widget_border {
        colors.widget_surface.editor_hover_widget_border =
            colors.widget_surface.editor_widget_border;
    }
    // Keep flat badge_* and sub-palette badge_* synchronized.
    colors.widget_surface.badge_background = colors.badge_bg;
    colors.widget_surface.badge_foreground = colors.badge_fg;
    if !explicit.scrollbar_bg {
        colors.widget_surface.scrollbar_slider_background = if is_dark {
            Rgba8::rgba(0x79797966)
        } else {
            Rgba8::rgba(0x64646466)
        };
    }
    if !explicit.scrollbar_hover_bg {
        colors.widget_surface.scrollbar_slider_hover_background = Rgba8::rgba(0x646464B3);
    }
    if !explicit.scrollbar_active_bg {
        colors.widget_surface.scrollbar_slider_active_background = if is_dark {
            Rgba8::rgba(0xBFBFBF66)
        } else {
            Rgba8::rgba(0x00000099)
        };
    }
    if !explicit.sash_hover_border {
        colors.widget_surface.sash_hover_border = colors.focus_border;
    }
    if !explicit.side_bar_drop_bg {
        colors.widget_surface.side_bar_drop_background =
            sources.list_drop_bg.unwrap_or(Rgba8::rgba(0x53595D80));
    }

    // 2. Button & Toolbar tokens.
    if !explicit.btn_bg {
        colors.button.background = if is_dark {
            Rgba8::rgb(0x0E639C)
        } else {
            Rgba8::rgb(0x007ACC)
        };
    }
    if !explicit.btn_fg {
        colors.button.foreground = Rgba8::rgb(0xFFFFFF);
    }
    if !explicit.btn_hover_bg {
        let base = colors.button.background.opaque();
        colors.button.hover_background = if is_dark {
            base.mix(Rgba8::rgb(0xFFFFFF), 0.12)
        } else {
            base.mix(Rgba8::rgb(0x000000), 0.12)
        };
    }
    if !explicit.btn_border {
        colors.button.border = transparent;
    }
    if !explicit.btn_separator {
        // `inputColors.ts:117`: `transparent(buttonForeground, 0.4)`
        colors.button.separator = colors.button.foreground.with_alpha(0x66);
    }
    if !explicit.btn_secondary_bg {
        colors.button.secondary_background = if is_dark {
            Rgba8::rgb(0x3A3D41)
        } else {
            Rgba8::rgb(0x5F6A79)
        };
    }
    if !explicit.btn_secondary_fg {
        colors.button.secondary_foreground = Rgba8::rgb(0xFFFFFF);
    }
    if !explicit.btn_secondary_hover_bg {
        let sec = colors.button.secondary_background;
        colors.button.secondary_hover_background = if sec.a == 0 {
            if is_dark {
                Rgba8::rgba(0xFFFFFF14)
            } else {
                Rgba8::rgba(0x00000014)
            }
        } else if is_dark {
            sec.opaque().mix(Rgba8::rgb(0xFFFFFF), 0.14)
        } else {
            sec.opaque().mix(Rgba8::rgb(0x000000), 0.10)
        };
    }
    if !explicit.toolbar_hover_bg {
        colors.button.toolbar_hover_background = if is_dark {
            Rgba8::rgba(0x5A5D5E4F)
        } else {
            Rgba8::rgba(0xB8B8B84F)
        };
    }
    if !explicit.toolbar_hover_outline {
        colors.button.toolbar_hover_outline = transparent;
    }
    if !explicit.toolbar_active_bg {
        colors.button.toolbar_active_background = if is_dark {
            Rgba8::rgba(0x5A5D5E70)
        } else {
            Rgba8::rgba(0x9999994F)
        };
    }

    // 3. Command Center tokens (`titlebarPart.ts`: rgba(255,255,255,0.05) dark / 0.08 hover).
    if !explicit.cmd_fg {
        colors.command_center.foreground = colors.title_bar_fg;
    }
    if !explicit.cmd_active_fg {
        colors.command_center.active_foreground = colors.command_center.foreground;
    }
    if !explicit.cmd_bg {
        colors.command_center.background = if is_dark {
            Rgba8::rgba(0xFFFFFF0D) // ~rgba(255,255,255,0.05)
        } else {
            Rgba8::rgba(0x0000000D) // ~rgba(0,0,0,0.05)
        };
    }
    if !explicit.cmd_active_bg {
        colors.command_center.active_background = if is_dark {
            Rgba8::rgba(0xFFFFFF14) // ~rgba(255,255,255,0.08)
        } else {
            Rgba8::rgba(0x00000014) // ~rgba(0,0,0,0.08)
        };
    }
    if !explicit.cmd_border {
        colors.command_center.border = colors.command_center.foreground.with_alpha(0x33);
    }
    if !explicit.cmd_active_border {
        colors.command_center.active_border =
            colors.command_center.active_foreground.with_alpha(0x4D);
    }
    if !explicit.cmd_inactive_fg {
        colors.command_center.inactive_foreground = sources
            .title_bar_inactive_fg
            .unwrap_or_else(|| colors.title_bar_fg.with_alpha(0x99));
    }
    if !explicit.cmd_inactive_border {
        colors.command_center.inactive_border =
            colors.command_center.inactive_foreground.with_alpha(0x40);
    }

    // 4. Menu & Menubar tokens (ZERO hardcoded #454545; inherits surface.border / widget.border).
    if !explicit.menu_bg {
        colors.menu.background = sources
            .dropdown_bg
            .unwrap_or(colors.widget_surface.editor_widget_background);
    }
    if !explicit.menu_fg {
        colors.menu.foreground = sources.dropdown_fg.unwrap_or(base_fg);
    }
    if !explicit.menu_sel_bg {
        colors.menu.selection_background = colors.list_active_selection_bg;
    }
    if !explicit.menu_sel_fg {
        colors.menu.selection_foreground = sources
            .list_active_selection_fg
            .unwrap_or_else(|| Rgba8::rgb(0xFFFFFF));
    }
    if !explicit.menu_sel_border {
        colors.menu.selection_border = transparent;
    }
    if !explicit.menu_border {
        colors.menu.border = surface_border;
    }
    if !explicit.menu_sep_bg {
        colors.menu.separator_background = colors.menu.border;
    }
    if !explicit.menubar_sel_bg {
        colors.menu.menubar_selection_background = colors.button.toolbar_hover_background;
    }
    if !explicit.menubar_sel_fg {
        colors.menu.menubar_selection_foreground = colors.title_bar_fg;
    }
    if !explicit.menubar_sel_border {
        colors.menu.menubar_selection_border = transparent;
    }

    // 5. Input & InputOption tokens (sync flat mirrors).
    colors.input.background = colors.input_bg;
    colors.input.foreground = colors.input_fg;
    colors.input.border = colors.input_border;
    if !explicit.input_placeholder_fg {
        colors.input_placeholder_fg = colors.input_fg.with_alpha(0x80);
    }
    colors.input.placeholder_foreground = colors.input_placeholder_fg;
    colors.input.focus_border = colors.focus_border;
    if !explicit.input_opt_active_bg {
        colors.input.option_active_background = colors.focus_border.with_alpha(0x66);
    }
    if !explicit.input_opt_active_border {
        colors.input.option_active_border = colors.focus_border;
    }
    if !explicit.input_opt_active_fg {
        colors.input.option_active_foreground = if is_dark {
            Rgba8::rgb(0xFFFFFF)
        } else {
            Rgba8::rgb(0x000000)
        };
    }
    if !explicit.input_opt_hover_bg {
        colors.input.option_hover_background = if is_dark {
            Rgba8::rgba(0x5A5D5E80)
        } else {
            Rgba8::rgba(0xB8B8B850)
        };
    }

    // 6. Breadcrumb tokens.
    if !explicit.breadcrumb_bg {
        colors.breadcrumb.background = colors.editor_bg;
    }
    if !explicit.breadcrumb_fg {
        colors.breadcrumb.foreground = base_fg.with_alpha(0xCC);
    }
    if !explicit.breadcrumb_focus_fg {
        colors.breadcrumb.focus_foreground = base_fg;
    }
    if !explicit.breadcrumb_active_sel_fg {
        colors.breadcrumb.active_selection_foreground = base_fg;
    }

    // 7. KeybindingLabel tokens.
    if !explicit.kbd_bg {
        colors.keybinding_label.background = if is_dark {
            Rgba8::rgba(0x8080802B)
        } else {
            Rgba8::rgba(0xDDDDDD66)
        };
    }
    if !explicit.kbd_fg {
        colors.keybinding_label.foreground = if is_dark {
            Rgba8::rgb(0xCCCCCC)
        } else {
            Rgba8::rgb(0x555555)
        };
    }
    if !explicit.kbd_border {
        colors.keybinding_label.border = if is_dark {
            Rgba8::rgba(0x33333399)
        } else {
            Rgba8::rgba(0xCCCCCC66)
        };
    }
    if !explicit.kbd_bottom_border {
        colors.keybinding_label.bottom_border = if is_dark {
            Rgba8::rgba(0x44444499)
        } else {
            Rgba8::rgba(0xBBBBBB66)
        };
    }

    // 8. Tab hover tokens (`src/vs/workbench/common/theme.ts:81-158, 751-753`).
    if !explicit.tab_hover_bg {
        colors.tab_hover_bg = colors.tab_inactive_bg;
    }
    if !explicit.tab_unfocused_hover_bg {
        let factor = if is_dark { 0.5 } else { 0.7 };
        let alpha = (f32::from(colors.tab_hover_bg.a) * factor).round() as u8;
        colors.tab_unfocused_hover_bg = colors.tab_hover_bg.with_alpha(alpha);
    }
    if !explicit.tab_hover_fg {
        colors.tab_hover_fg = colors.tab_inactive_fg;
    }
    if !explicit.tab_hover_border {
        colors.tab_hover_border = transparent;
    }
}
