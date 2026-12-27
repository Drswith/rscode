//! Typed VS Code sub-palettes for Command Center, Menus, Inputs, Buttons/Toolbars,
//! Breadcrumbs, Keybinding Labels, and Widgets/Surfaces (`ADR-0006` Hard Lock 2).

use crate::Rgba8;

/// Title bar Command Center capsule color tokens (`commandCenter.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandCenterTokens {
    /// `commandCenter.background`
    pub background: Rgba8,
    /// `commandCenter.foreground`
    pub foreground: Rgba8,
    /// `commandCenter.activeBackground`
    pub active_background: Rgba8,
    /// `commandCenter.activeForeground`
    pub active_foreground: Rgba8,
    /// `commandCenter.border`
    pub border: Rgba8,
    /// `commandCenter.activeBorder`
    pub active_border: Rgba8,
    /// `commandCenter.inactiveForeground`
    pub inactive_foreground: Rgba8,
    /// `commandCenter.inactiveBorder`
    pub inactive_border: Rgba8,
}

/// Floating context menu, dropdown menu, and menubar color tokens (`menu.*`, `menubar.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuTokens {
    /// `menu.background`
    pub background: Rgba8,
    /// `menu.foreground`
    pub foreground: Rgba8,
    /// `menu.selectionBackground`
    pub selection_background: Rgba8,
    /// `menu.selectionForeground`
    pub selection_foreground: Rgba8,
    /// `menu.selectionBorder`
    pub selection_border: Rgba8,
    /// `menu.separatorBackground`
    pub separator_background: Rgba8,
    /// `menu.border`
    pub border: Rgba8,
    /// `menubar.selectionBackground`
    pub menubar_selection_background: Rgba8,
    /// `menubar.selectionForeground`
    pub menubar_selection_foreground: Rgba8,
    /// `menubar.selectionBorder`
    pub menubar_selection_border: Rgba8,
}

/// Single-line input box, focus border, and inline option toggle tokens (`input.*`, `inputOption.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputTokens {
    /// `input.background`
    pub background: Rgba8,
    /// `input.foreground`
    pub foreground: Rgba8,
    /// `input.border`
    pub border: Rgba8,
    /// `input.placeholderForeground`
    pub placeholder_foreground: Rgba8,
    /// `focusBorder`
    pub focus_border: Rgba8,
    /// `inputOption.activeBackground`
    pub option_active_background: Rgba8,
    /// `inputOption.activeBorder`
    pub option_active_border: Rgba8,
    /// `inputOption.activeForeground`
    pub option_active_foreground: Rgba8,
    /// `inputOption.hoverBackground`
    pub option_hover_background: Rgba8,
}

/// Primary/secondary button and icon toolbar tokens (`button.*`, `toolbar.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonAndToolbarTokens {
    /// `button.background`
    pub background: Rgba8,
    /// `button.foreground`
    pub foreground: Rgba8,
    /// `button.hoverBackground`
    pub hover_background: Rgba8,
    /// `button.border`
    pub border: Rgba8,
    /// `button.separator` (`transparent(buttonForeground, 0.4)` per `inputColors.ts:117`).
    pub separator: Rgba8,
    /// `button.secondaryBackground`
    pub secondary_background: Rgba8,
    /// `button.secondaryForeground`
    pub secondary_foreground: Rgba8,
    /// `button.secondaryHoverBackground`
    pub secondary_hover_background: Rgba8,
    /// `toolbar.hoverBackground`
    pub toolbar_hover_background: Rgba8,
    /// `toolbar.hoverOutline`
    pub toolbar_hover_outline: Rgba8,
    /// `toolbar.activeBackground`
    pub toolbar_active_background: Rgba8,
}

/// Editor breadcrumb navigation strip tokens (`breadcrumb.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BreadcrumbTokens {
    /// `breadcrumb.background`
    pub background: Rgba8,
    /// `breadcrumb.foreground`
    pub foreground: Rgba8,
    /// `breadcrumb.focusForeground`
    pub focus_foreground: Rgba8,
    /// `breadcrumb.activeSelectionForeground`
    pub active_selection_foreground: Rgba8,
}

/// Keyboard shortcut keycap tokens (`keybindingLabel.*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeybindingLabelTokens {
    /// `keybindingLabel.background`
    pub background: Rgba8,
    /// `keybindingLabel.foreground`
    pub foreground: Rgba8,
    /// `keybindingLabel.border`
    pub border: Rgba8,
    /// `keybindingLabel.bottomBorder`
    pub bottom_border: Rgba8,
}

/// Surface cards, floating widgets, hover cards, badges, scrollbars, sash, and drop tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetAndSurfaceTokens {
    /// `surface.background`
    pub surface_background: Rgba8,
    /// `surface.border`
    pub surface_border: Rgba8,
    /// `editorWidget.background`
    pub editor_widget_background: Rgba8,
    /// `editorWidget.foreground`
    pub editor_widget_foreground: Rgba8,
    /// `editorWidget.border`
    pub editor_widget_border: Rgba8,
    /// `widget.shadow`
    pub widget_shadow: Rgba8,
    /// `editorHoverWidget.background`
    pub editor_hover_widget_background: Rgba8,
    /// `editorHoverWidget.foreground`
    pub editor_hover_widget_foreground: Rgba8,
    /// `editorHoverWidget.border`
    pub editor_hover_widget_border: Rgba8,
    /// `badge.background`
    pub badge_background: Rgba8,
    /// `badge.foreground`
    pub badge_foreground: Rgba8,
    /// `scrollbar.shadow` (miscColors.ts:52).
    pub scrollbar_shadow: Rgba8,
    /// `scrollbarSlider.background`
    pub scrollbar_slider_background: Rgba8,
    /// `scrollbarSlider.hoverBackground`
    pub scrollbar_slider_hover_background: Rgba8,
    /// `scrollbarSlider.activeBackground`
    pub scrollbar_slider_active_background: Rgba8,
    /// `sash.hoverBorder`
    pub sash_hover_border: Rgba8,
    /// `sideBar.dropBackground`
    pub side_bar_drop_background: Rgba8,
}

/// Tracks which fine-grained keys were explicitly provided by the theme JSON or overlay
/// so fallback derivation never clobbers explicit theme declarations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct ExplicitSubpaletteFlags {
    pub(crate) title_bar_inactive_fg: bool, pub(crate) dropdown_bg: bool, pub(crate) dropdown_fg: bool,
    pub(crate) list_active_selection_fg: bool, pub(crate) list_drop_bg: bool, pub(crate) widget_border: bool,
    pub(crate) cmd_bg: bool, pub(crate) cmd_fg: bool, pub(crate) cmd_active_bg: bool, pub(crate) cmd_active_fg: bool,
    pub(crate) cmd_border: bool, pub(crate) cmd_active_border: bool, pub(crate) cmd_inactive_fg: bool, pub(crate) cmd_inactive_border: bool,
    pub(crate) menu_bg: bool, pub(crate) menu_fg: bool, pub(crate) menu_sel_bg: bool, pub(crate) menu_sel_fg: bool,
    pub(crate) menu_sel_border: bool, pub(crate) menu_sep_bg: bool, pub(crate) menu_border: bool,
    pub(crate) menubar_sel_bg: bool, pub(crate) menubar_sel_fg: bool, pub(crate) menubar_sel_border: bool,
    pub(crate) input_bg: bool, pub(crate) input_fg: bool, pub(crate) input_border: bool, pub(crate) input_placeholder_fg: bool,
    pub(crate) focus_border: bool, pub(crate) input_opt_active_bg: bool, pub(crate) input_opt_active_border: bool,
    pub(crate) input_opt_active_fg: bool, pub(crate) input_opt_hover_bg: bool,
    pub(crate) btn_bg: bool, pub(crate) btn_fg: bool, pub(crate) btn_hover_bg: bool, pub(crate) btn_border: bool, pub(crate) btn_separator: bool,
    pub(crate) btn_secondary_bg: bool, pub(crate) btn_secondary_fg: bool, pub(crate) btn_secondary_hover_bg: bool,
    pub(crate) toolbar_hover_bg: bool, pub(crate) toolbar_hover_outline: bool, pub(crate) toolbar_active_bg: bool,
    pub(crate) tab_hover_bg: bool, pub(crate) tab_unfocused_hover_bg: bool, pub(crate) tab_hover_fg: bool, pub(crate) tab_hover_border: bool,
    pub(crate) breadcrumb_bg: bool, pub(crate) breadcrumb_fg: bool, pub(crate) breadcrumb_focus_fg: bool, pub(crate) breadcrumb_active_sel_fg: bool,
    pub(crate) kbd_bg: bool, pub(crate) kbd_fg: bool, pub(crate) kbd_border: bool, pub(crate) kbd_bottom_border: bool,
    pub(crate) surface_bg: bool, pub(crate) surface_border: bool, pub(crate) editor_widget_bg: bool, pub(crate) editor_widget_fg: bool,
    pub(crate) editor_widget_border: bool, pub(crate) widget_shadow: bool, pub(crate) editor_hover_widget_bg: bool,
    pub(crate) editor_hover_widget_fg: bool, pub(crate) editor_hover_widget_border: bool, pub(crate) badge_bg: bool,
    pub(crate) badge_fg: bool, pub(crate) scrollbar_bg: bool, pub(crate) scrollbar_hover_bg: bool,
    pub(crate) scrollbar_active_bg: bool, pub(crate) sash_hover_border: bool, pub(crate) side_bar_drop_bg: bool,
}

impl ExplicitSubpaletteFlags {
    /// Returns a flag set where every token is marked explicit (preserves base theme values during overlays).
    #[must_use]
    pub(crate) const fn all_explicit() -> Self {
        Self {
            title_bar_inactive_fg: true, dropdown_bg: true, dropdown_fg: true,
            list_active_selection_fg: true, list_drop_bg: true, widget_border: true,
            cmd_bg: true, cmd_fg: true, cmd_active_bg: true, cmd_active_fg: true,
            cmd_border: true, cmd_active_border: true, cmd_inactive_fg: true, cmd_inactive_border: true,
            menu_bg: true, menu_fg: true, menu_sel_bg: true, menu_sel_fg: true,
            menu_sel_border: true, menu_sep_bg: true, menu_border: true,
            menubar_sel_bg: true, menubar_sel_fg: true, menubar_sel_border: true,
            input_bg: true, input_fg: true, input_border: true, input_placeholder_fg: true,
            focus_border: true, input_opt_active_bg: true, input_opt_active_border: true,
            input_opt_active_fg: true, input_opt_hover_bg: true,
            btn_bg: true, btn_fg: true, btn_hover_bg: true, btn_border: true, btn_separator: true,
            btn_secondary_bg: true, btn_secondary_fg: true, btn_secondary_hover_bg: true,
            toolbar_hover_bg: true, toolbar_hover_outline: true, toolbar_active_bg: true,
            tab_hover_bg: true, tab_unfocused_hover_bg: true, tab_hover_fg: true, tab_hover_border: true,
            breadcrumb_bg: true, breadcrumb_fg: true, breadcrumb_focus_fg: true, breadcrumb_active_sel_fg: true,
            kbd_bg: true, kbd_fg: true, kbd_border: true, kbd_bottom_border: true,
            surface_bg: true, surface_border: true, editor_widget_bg: true, editor_widget_fg: true,
            editor_widget_border: true, widget_shadow: true, editor_hover_widget_bg: true,
            editor_hover_widget_fg: true, editor_hover_widget_border: true, badge_bg: true,
            badge_fg: true, scrollbar_bg: true, scrollbar_hover_bg: true,
            scrollbar_active_bg: true, sash_hover_border: true, side_bar_drop_bg: true,
        }
    }
}

impl CommandCenterTokens {
    pub(crate) const fn dark_modern() -> Self {
        Self {
            background: Rgba8::rgba(0xFFFFFF0D), foreground: Rgba8::rgb(0xCCCCCC),
            active_background: Rgba8::rgba(0xFFFFFF14), active_foreground: Rgba8::rgb(0xCCCCCC),
            border: Rgba8::rgba(0xCCCCCC33), active_border: Rgba8::rgba(0xCCCCCC4D),
            inactive_foreground: Rgba8::rgb(0x9D9D9D), inactive_border: Rgba8::rgba(0x9D9D9D40),
        }
    }
    pub(crate) const fn light_modern() -> Self {
        Self {
            background: Rgba8::rgba(0x0000000D), foreground: Rgba8::rgb(0x1E1E1E),
            active_background: Rgba8::rgba(0x00000014), active_foreground: Rgba8::rgb(0x1E1E1E),
            border: Rgba8::rgba(0x1E1E1E33), active_border: Rgba8::rgba(0x1E1E1E4D),
            inactive_foreground: Rgba8::rgb(0x8B949E), inactive_border: Rgba8::rgba(0x8B949E40),
        }
    }
}

impl MenuTokens {
    pub(crate) const fn dark_modern() -> Self {
        Self {
            background: Rgba8::rgb(0x1F1F1F), foreground: Rgba8::rgb(0xCCCCCC),
            selection_background: Rgba8::rgb(0x0078D4), selection_foreground: Rgba8::rgb(0xFFFFFF),
            selection_border: Rgba8::rgba(0x00000000), separator_background: Rgba8::rgb(0x2B2B2B),
            border: Rgba8::rgb(0x2B2B2B), menubar_selection_background: Rgba8::rgba(0x5A5D5E4F),
            menubar_selection_foreground: Rgba8::rgb(0xCCCCCC), menubar_selection_border: Rgba8::rgba(0x00000000),
        }
    }
    pub(crate) const fn light_modern() -> Self {
        Self {
            background: Rgba8::rgb(0xFFFFFF), foreground: Rgba8::rgb(0x3B3B3B),
            selection_background: Rgba8::rgb(0x005FB8), selection_foreground: Rgba8::rgb(0xFFFFFF),
            selection_border: Rgba8::rgba(0x00000000), separator_background: Rgba8::rgb(0xE5E5E5),
            border: Rgba8::rgb(0xCECECE), menubar_selection_background: Rgba8::rgba(0xB8B8B84F),
            menubar_selection_foreground: Rgba8::rgb(0x1E1E1E), menubar_selection_border: Rgba8::rgba(0x00000000),
        }
    }
}

impl InputTokens {
    pub(crate) const fn dark_modern() -> Self {
        Self {
            background: Rgba8::rgb(0x313131), foreground: Rgba8::rgb(0xCCCCCC),
            border: Rgba8::rgb(0x3C3C3C), placeholder_foreground: Rgba8::rgb(0x989898),
            focus_border: Rgba8::rgb(0x0078D4), option_active_background: Rgba8::rgba(0x2489DB82),
            option_active_border: Rgba8::rgb(0x2488DB), option_active_foreground: Rgba8::rgb(0xFFFFFF),
            option_hover_background: Rgba8::rgba(0x5A5D5E80),
        }
    }
    pub(crate) const fn light_modern() -> Self {
        Self {
            background: Rgba8::rgb(0xFFFFFF), foreground: Rgba8::rgb(0x3B3B3B),
            border: Rgba8::rgb(0xCECECE), placeholder_foreground: Rgba8::rgb(0x767676),
            focus_border: Rgba8::rgb(0x005FB8), option_active_background: Rgba8::rgb(0xBED6ED),
            option_active_border: Rgba8::rgb(0x005FB8), option_active_foreground: Rgba8::rgb(0x000000),
            option_hover_background: Rgba8::rgba(0xB8B8B850),
        }
    }
}

impl ButtonAndToolbarTokens {
    pub(crate) const fn dark_modern() -> Self {
        Self {
            background: Rgba8::rgb(0x0078D4), foreground: Rgba8::rgb(0xFFFFFF),
            hover_background: Rgba8::rgb(0x026EC1), border: Rgba8::rgba(0xFFFFFF1A),
            separator: Rgba8::rgba(0xFFFFFF66),
            secondary_background: Rgba8::rgba(0x00000000), secondary_foreground: Rgba8::rgb(0xCCCCCC),
            secondary_hover_background: Rgba8::rgb(0x2B2B2B),
            toolbar_hover_background: Rgba8::rgba(0x5A5D5E4F),
            toolbar_hover_outline: Rgba8::rgba(0x00000000), toolbar_active_background: Rgba8::rgba(0x5A5D5E70),
        }
    }
    pub(crate) const fn light_modern() -> Self {
        Self {
            background: Rgba8::rgb(0x005FB8), foreground: Rgba8::rgb(0xFFFFFF),
            hover_background: Rgba8::rgb(0x0258A8), border: Rgba8::rgba(0x0000001A),
            separator: Rgba8::rgba(0xFFFFFF66),
            secondary_background: Rgba8::rgb(0xE5E5E5), secondary_foreground: Rgba8::rgb(0x3B3B3B),
            secondary_hover_background: Rgba8::rgb(0xCCCCCC),
            toolbar_hover_background: Rgba8::rgba(0xB8B8B84F),
            toolbar_hover_outline: Rgba8::rgba(0x00000000), toolbar_active_background: Rgba8::rgba(0x9999994F),
        }
    }
}

impl BreadcrumbTokens {
    pub(crate) const fn dark_modern() -> Self {
        Self {
            background: Rgba8::rgb(0x1F1F1F), foreground: Rgba8::rgba(0xCCCCCCB3),
            focus_foreground: Rgba8::rgb(0xCCCCCC), active_selection_foreground: Rgba8::rgb(0xCCCCCC),
        }
    }
    pub(crate) const fn light_modern() -> Self {
        Self {
            background: Rgba8::rgb(0xFFFFFF), foreground: Rgba8::rgba(0x3B3B3BCC),
            focus_foreground: Rgba8::rgb(0x3B3B3B), active_selection_foreground: Rgba8::rgb(0x3B3B3B),
        }
    }
}

impl KeybindingLabelTokens {
    pub(crate) const fn dark_modern() -> Self {
        Self {
            background: Rgba8::rgba(0x8080802B), foreground: Rgba8::rgb(0xCCCCCC),
            border: Rgba8::rgba(0x33333399), bottom_border: Rgba8::rgba(0x44444499),
        }
    }
    pub(crate) const fn light_modern() -> Self {
        Self {
            background: Rgba8::rgba(0xDDDDDD66), foreground: Rgba8::rgb(0x3B3B3B),
            border: Rgba8::rgba(0xCCCCCC66), bottom_border: Rgba8::rgba(0xBBBBBB66),
        }
    }
}

impl WidgetAndSurfaceTokens {
    // editorColors.ts:57 — transparent(editorWidgetForeground, 0.2).
    pub(super) const fn default_editor_border(fg: Rgba8) -> Rgba8 {
        fg.with_alpha(((fg.a as u16 + 2) / 5) as u8)
    }

    pub(crate) const fn dark_modern() -> Self {
        let fg = Rgba8::rgb(0xCCCCCC);
        Self {
            surface_background: Rgba8::rgb(0x181818), surface_border: Rgba8::rgb(0x2B2B2B),
            editor_widget_background: Rgba8::rgb(0x202020), editor_widget_foreground: fg,
            editor_widget_border: Self::default_editor_border(fg), widget_shadow: Rgba8::rgba(0x0000005C),
            editor_hover_widget_background: Rgba8::rgb(0x202020), editor_hover_widget_foreground: fg,
            editor_hover_widget_border: Self::default_editor_border(fg), badge_background: Rgba8::rgb(0x616161),
            scrollbar_shadow: Rgba8::rgb(0x000000),
            badge_foreground: Rgba8::rgb(0xF8F8F8), scrollbar_slider_background: Rgba8::rgba(0x79797966),
            scrollbar_slider_hover_background: Rgba8::rgba(0x646464B3),
            scrollbar_slider_active_background: Rgba8::rgba(0xBFBFBF66),
            sash_hover_border: Rgba8::rgb(0x0078D4), side_bar_drop_background: Rgba8::rgba(0x53595D80),
        }
    }
    pub(crate) const fn light_modern() -> Self {
        let fg = Rgba8::rgb(0x3B3B3B);
        Self {
            surface_background: Rgba8::rgb(0xF8F8F8), surface_border: Rgba8::rgb(0xE5E5E5),
            editor_widget_background: Rgba8::rgb(0xF8F8F8), editor_widget_foreground: fg,
            editor_widget_border: Self::default_editor_border(fg), widget_shadow: Rgba8::rgba(0x00000029),
            editor_hover_widget_background: Rgba8::rgb(0xF8F8F8), editor_hover_widget_foreground: fg,
            editor_hover_widget_border: Self::default_editor_border(fg), badge_background: Rgba8::rgb(0xCCCCCC),
            scrollbar_shadow: Rgba8::rgb(0xDDDDDD),
            badge_foreground: Rgba8::rgb(0x3B3B3B), scrollbar_slider_background: Rgba8::rgba(0x64646466),
            scrollbar_slider_hover_background: Rgba8::rgba(0x646464B3),
            scrollbar_slider_active_background: Rgba8::rgba(0x00000099),
            sash_hover_border: Rgba8::rgb(0x005FB8), side_bar_drop_background: Rgba8::rgba(0x53595D80),
        }
    }
}

/// Applies a fine-grained sub-palette key to `colors`, returning `true` if handled.
pub(crate) fn apply_subpalette_key(
    colors: &mut super::WorkbenchColors,
    flags: &mut ExplicitSubpaletteFlags,
    key: &str,
    v: Rgba8,
) -> bool {
    let cc = &mut colors.command_center;
    let m = &mut colors.menu;
    let inp = &mut colors.input;
    let btn = &mut colors.button;
    let bc = &mut colors.breadcrumb;
    let kbd = &mut colors.keybinding_label;
    let ws = &mut colors.widget_surface;
    match key {
        "commandCenter.background" => { cc.background = v; flags.cmd_bg = true; }
        "commandCenter.foreground" => { cc.foreground = v; flags.cmd_fg = true; }
        "commandCenter.activeBackground" => { cc.active_background = v; flags.cmd_active_bg = true; }
        "commandCenter.activeForeground" => { cc.active_foreground = v; flags.cmd_active_fg = true; }
        "commandCenter.border" => { cc.border = v; flags.cmd_border = true; }
        "commandCenter.activeBorder" => { cc.active_border = v; flags.cmd_active_border = true; }
        "commandCenter.inactiveForeground" => { cc.inactive_foreground = v; flags.cmd_inactive_fg = true; }
        "commandCenter.inactiveBorder" => { cc.inactive_border = v; flags.cmd_inactive_border = true; }
        "menu.background" => { m.background = v; flags.menu_bg = true; }
        "menu.foreground" => { m.foreground = v; flags.menu_fg = true; }
        "menu.selectionBackground" => { m.selection_background = v; flags.menu_sel_bg = true; }
        "menu.selectionForeground" => { m.selection_foreground = v; flags.menu_sel_fg = true; }
        "menu.selectionBorder" => { m.selection_border = v; flags.menu_sel_border = true; }
        "menu.separatorBackground" => { m.separator_background = v; flags.menu_sep_bg = true; }
        "menu.border" => { m.border = v; flags.menu_border = true; }
        "menubar.selectionBackground" => { m.menubar_selection_background = v; flags.menubar_sel_bg = true; }
        "menubar.selectionForeground" => { m.menubar_selection_foreground = v; flags.menubar_sel_fg = true; }
        "menubar.selectionBorder" => { m.menubar_selection_border = v; flags.menubar_sel_border = true; }
        "input.background" => { colors.input_bg = v; inp.background = v; flags.input_bg = true; }
        "input.foreground" => { colors.input_fg = v; inp.foreground = v; flags.input_fg = true; }
        "input.border" => { colors.input_border = v; inp.border = v; flags.input_border = true; }
        "input.placeholderForeground" => { colors.input_placeholder_fg = v; inp.placeholder_foreground = v; flags.input_placeholder_fg = true; }
        "focusBorder" => { colors.focus_border = v; inp.focus_border = v; flags.focus_border = true; }
        "inputOption.activeBackground" => { inp.option_active_background = v; flags.input_opt_active_bg = true; }
        "inputOption.activeBorder" => { inp.option_active_border = v; flags.input_opt_active_border = true; }
        "inputOption.activeForeground" => { inp.option_active_foreground = v; flags.input_opt_active_fg = true; }
        "inputOption.hoverBackground" => { inp.option_hover_background = v; flags.input_opt_hover_bg = true; }
        "button.background" => { btn.background = v; flags.btn_bg = true; }
        "button.foreground" => { btn.foreground = v; flags.btn_fg = true; }
        "button.hoverBackground" => { btn.hover_background = v; flags.btn_hover_bg = true; }
        "button.border" => { btn.border = v; flags.btn_border = true; }
        "button.separator" => { btn.separator = v; flags.btn_separator = true; }
        "button.secondaryBackground" => { btn.secondary_background = v; flags.btn_secondary_bg = true; }
        "button.secondaryForeground" => { btn.secondary_foreground = v; flags.btn_secondary_fg = true; }
        "button.secondaryHoverBackground" => { btn.secondary_hover_background = v; flags.btn_secondary_hover_bg = true; }
        "toolbar.hoverBackground" => { btn.toolbar_hover_background = v; flags.toolbar_hover_bg = true; }
        "toolbar.hoverOutline" => { btn.toolbar_hover_outline = v; flags.toolbar_hover_outline = true; }
        "toolbar.activeBackground" => { btn.toolbar_active_background = v; flags.toolbar_active_bg = true; }
        "breadcrumb.background" => { bc.background = v; flags.breadcrumb_bg = true; }
        "breadcrumb.foreground" => { bc.foreground = v; flags.breadcrumb_fg = true; }
        "breadcrumb.focusForeground" => { bc.focus_foreground = v; flags.breadcrumb_focus_fg = true; }
        "breadcrumb.activeSelectionForeground" => { bc.active_selection_foreground = v; flags.breadcrumb_active_sel_fg = true; }
        "keybindingLabel.background" => { kbd.background = v; flags.kbd_bg = true; }
        "keybindingLabel.foreground" => { kbd.foreground = v; flags.kbd_fg = true; }
        "keybindingLabel.border" => { kbd.border = v; flags.kbd_border = true; }
        "keybindingLabel.bottomBorder" => { kbd.bottom_border = v; flags.kbd_bottom_border = true; }
        "surface.background" => { ws.surface_background = v; flags.surface_bg = true; }
        "surface.border" => { ws.surface_border = v; colors.card_border = v; flags.surface_border = true; }
        "editorWidget.background" => { ws.editor_widget_background = v; flags.editor_widget_bg = true; }
        "editorWidget.foreground" => { ws.editor_widget_foreground = v; flags.editor_widget_fg = true; }
        "editorWidget.border" => { ws.editor_widget_border = v; flags.editor_widget_border = true; }
        "widget.shadow" => { ws.widget_shadow = v; flags.widget_shadow = true; }
        "editorHoverWidget.background" => { ws.editor_hover_widget_background = v; flags.editor_hover_widget_bg = true; }
        "editorHoverWidget.foreground" => { ws.editor_hover_widget_foreground = v; flags.editor_hover_widget_fg = true; }
        "editorHoverWidget.border" => { ws.editor_hover_widget_border = v; flags.editor_hover_widget_border = true; }
        "badge.background" => { colors.badge_bg = v; ws.badge_background = v; flags.badge_bg = true; }
        "badge.foreground" => { colors.badge_fg = v; ws.badge_foreground = v; flags.badge_fg = true; }
        "scrollbar.shadow" => ws.scrollbar_shadow = v,
        "scrollbarSlider.background" => { ws.scrollbar_slider_background = v; flags.scrollbar_bg = true; }
        "scrollbarSlider.hoverBackground" => { ws.scrollbar_slider_hover_background = v; flags.scrollbar_hover_bg = true; }
        "scrollbarSlider.activeBackground" => { ws.scrollbar_slider_active_background = v; flags.scrollbar_active_bg = true; }
        "sash.hoverBorder" => { ws.sash_hover_border = v; flags.sash_hover_border = true; }
        "sideBar.dropBackground" => { ws.side_bar_drop_background = v; flags.side_bar_drop_bg = true; }
        _ => return false,
    }
    true
}

/// inputColors.ts and settingsEditorColorRegistry.ts:24–27.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropdownTokens {
    /// `dropdown.background`
    pub background: Rgba8,
    /// `dropdown.foreground`
    pub foreground: Rgba8,
    /// `dropdown.border` defaults to the dark dropdown surface.
    pub border: Option<Rgba8>,
    /// `dropdown.listBackground`
    pub list_background: Option<Rgba8>,
    /// `settings.dropdownBackground`
    pub settings_background: Option<Rgba8>,
    /// `settings.dropdownForeground`
    pub settings_foreground: Option<Rgba8>,
    /// `settings.dropdownBorder`
    pub settings_border: Option<Rgba8>,
    /// `settings.dropdownListBorder`
    pub settings_list_border: Option<Rgba8>,
    /// `checkbox.background`
    pub checkbox_bg: Option<Rgba8>,
    /// `checkbox.foreground`
    pub checkbox_fg: Option<Rgba8>,
    /// `checkbox.border`
    pub checkbox_border: Option<Rgba8>,
    /// `settings.checkboxBackground`
    pub settings_checkbox_bg: Option<Rgba8>,
    /// `settings.checkboxForeground`
    pub settings_checkbox_fg: Option<Rgba8>,
    /// `settings.checkboxBorder`
    pub settings_checkbox_border: Option<Rgba8>,
}

impl DropdownTokens {
    pub(super) const fn new(background: Rgba8, foreground: Rgba8, border: Option<Rgba8>) -> Self {
        Self {
            background,
            foreground,
            border,
            list_background: None,
            settings_background: None,
            settings_foreground: None,
            settings_border: None,
            settings_list_border: None,
            checkbox_bg: None,
            checkbox_fg: None,
            checkbox_border: None,
            settings_checkbox_bg: None,
            settings_checkbox_fg: None,
            settings_checkbox_border: None,
        }
    }
}
