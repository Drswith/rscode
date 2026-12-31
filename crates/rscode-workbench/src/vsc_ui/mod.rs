//! Locked VS Code `1.151.1` pure-CPU atomic UI primitives (`ADR-0005` Decision A).
//!
//! Business views under `crates/rscode-workbench/src/` must use these primitives instead of
//! calling `cpui`'s native `ui.context_menu`, `ui.menu_bar`, `ui.tabs`, `ui.select`, or
//! `ui.checkbox` directly (enforced statically by `scripts/guardrails.sh`).

pub(crate) mod action;
#[doc(hidden)]
pub use action::inspect_toolbar_bounds;
pub mod badge;
pub mod breadcrumbs;
pub mod button;
pub mod chrome_items;
pub mod controls;
pub mod floating_menu;
pub(crate) mod hit;
pub(crate) use hit::pixel_bounds;
pub mod inset_pill;
pub mod kbd;
pub mod palette;
pub mod pane_stack;
pub mod scroll_area;
pub mod select;
pub mod split_button;
pub(crate) mod system_font;
pub mod tabs;
pub mod text_input;
pub mod tooltip;

use cpui::{Color, Theme};
use rscode_theme::{Rgba8, WorkbenchColors};

pub use badge::{VscBadge, VscBadgeTone};
pub use breadcrumbs::{VscBreadcrumbSegment, VscBreadcrumbs};
pub use button::{VscButton, VscButtonKind, evaluate_click_inside};
pub use chrome_items::{
    VscActivityBarItem, VscCommandCenter, VscIconButton, VscStatusBarItem,
};
pub use controls::{
    VscCheckbox, VscInputBox, vsc_scrollbar_mode,
};
pub use select::{VscSelect, VscSelectMeta, reset_select_dropdown_state};
pub use floating_menu::{
    SUBMENU_HOVER_DELAY, VscFloatingMenu, VscMenuBuilder, VscMenuEntry,
    clear_post_menu_close_hover_pointer, floating_menu_check_gutter_rect, point_in_safe_triangle,
    post_menu_close_hover_pointer, reset_floating_menu_state, vsc_context_menu,
    vsc_context_menu_with_extra_trigger, vsc_dropdown_menu, vsc_dropdown_menu_on_press,
};
pub use inset_pill::{VscInsetTabPill, VscInsetTabPillStyle};
pub use kbd::VscKeybindingLabel;
pub use palette::{
    VscPalette, active_codicon_font, active_seti_font, codicon_glyph, set_active_icon_fonts,
    set_active_vsc_palette,
};
pub use system_font::{active_system_font, active_system_font_at};
pub use pane_stack::{
    MAX_PANE_STACK_ITEMS, PaneDescriptor, PaneStackColors, PaneStackEvent, VscPaneStack,
    VscPaneStackState, compute_pair_drag_ratios, compute_pane_heights,
};
pub use scroll_area::{
    SCROLLBAR_HIDE_DELAY, SCROLLBAR_MIN_THUMB_HEIGHT, SCROLLBAR_MODERN_RADIUS,
    SCROLLBAR_SHADOW_HEIGHT, VscScrollArea, compute_thumb_geometry, scrollbar_geometry,
};
pub use split_button::{VscSplitButton, VscSplitButtonOutput};
pub use tabs::{VscEditorTab, VscEditorTabStyle, VscPanelTab};
pub use text_input::{VscInputOptionToggle, VscInputToggle, VscTextInput, VscTextInputOutput};
pub use tooltip::{
    HoverGroup, TOOLTIP_DELAY, TOOLTIP_WARM_WINDOW, VscHoverTooltip,
    active_tooltip_id, hover_card_rect, is_tooltip_alt_locked,
    reset_hover_tooltip_state,
};

// Typed pixel metrics synchronized with live Electron `specs/vscode-1.151.1-ref/ref-dom-boxes.json`.

/// `--vscode-cornerRadius-small` (`4px`).
pub const CORNER_RADIUS_SMALL: f32 = 4.0;
/// `--vscode-cornerRadius-medium` (`6px`).
pub const CORNER_RADIUS_MEDIUM: f32 = 6.0;
/// `--vscode-cornerRadius-large` (`8px`).
pub const CORNER_RADIUS_LARGE: f32 = 8.0;
/// `--vscode-strokeThickness` (`1px`).
pub const STROKE_THICKNESS: f32 = 1.0;

/// Title bar fixed height (`35px` in all modes per live Electron `1.151.1`).
pub const TITLE_BAR_HEIGHT: f32 = 35.0;
/// Command Center capsule height (`24px` in all modes per live Electron `1.151.1`).
pub const COMMAND_CENTER_HEIGHT: f32 = 24.0;
/// Command Center capsule corner radius (`6px`).
pub const COMMAND_CENTER_RADIUS: f32 = CORNER_RADIUS_MEDIUM;
/// Title bar layout control button size (`22px`).
pub const LAYOUT_CONTROL_SIZE: f32 = 22.0;
/// Title bar layout control corner radius (`4px`).
pub const LAYOUT_CONTROL_RADIUS: f32 = CORNER_RADIUS_SMALL;

/// Floating menu minimum width (`180px`).
pub const FLOATING_MENU_MIN_WIDTH: f32 = 180.0;
/// Floating menu maximum width (`420px`).
pub const FLOATING_MENU_MAX_WIDTH: f32 = 420.0;
/// Floating menu row height (`24px` per live Electron `1.151.1`).
pub const FLOATING_MENU_ROW_HEIGHT: f32 = 24.0;
/// Floating menu left check/icon gutter width (`26px` per live Electron `1.151.1`).
pub const FLOATING_MENU_CHECK_GUTTER_WIDTH: f32 = 26.0;
/// Floating menu right submenu chevron gutter width (`20px`).
pub const FLOATING_MENU_SUBMENU_GUTTER_WIDTH: f32 = 20.0;
/// Minimum horizontal breathing gap between menu label and right shortcut (`28px`).
pub const FLOATING_MENU_MIN_LABEL_SHORTCUT_GAP: f32 = 28.0;
/// Floating menu outer corner radius (`8px` per live Electron `1.151.1`).
pub const FLOATING_MENU_OUTER_RADIUS: f32 = CORNER_RADIUS_LARGE;
/// Floating menu inner row highlight radius (`6px` per live Electron `1.151.1`).
pub const FLOATING_MENU_INNER_RADIUS: f32 = CORNER_RADIUS_MEDIUM;
/// Floating menu outer padding (`5px` per live Electron `1.151.1`).
pub const FLOATING_MENU_PADDING: f32 = 5.0;
/// Floating menu horizontal row inset (`4px`).
pub const FLOATING_MENU_ROW_PAD_X: f32 = 4.0;
/// Floating menu separator height (`1px`).
pub const FLOATING_MENU_SEPARATOR_HEIGHT: f32 = 1.0;

/// Default Classic Activity Bar width (`48px`).
pub const ACTIVITY_BAR_WIDTH: f32 = 48.0;
/// Modern UI Activity Bar width (`44px` per live Electron `1.151.1`).
pub const ACTIVITY_BAR_MODERN_WIDTH: f32 = 44.0;
/// Compact Activity Bar width (`36px`).
pub const ACTIVITY_BAR_COMPACT_WIDTH: f32 = 36.0;
/// Modern UI Activity Bar item square size (`36px`).
pub const ACTIVITY_BAR_ITEM_MODERN_SIZE: f32 = 36.0;
/// Classic Activity Bar item square size (`48px`).
pub const ACTIVITY_BAR_ITEM_CLASSIC_SIZE: f32 = 48.0;
/// Modern UI Activity Bar item corner radius (`6px`).
pub const ACTIVITY_BAR_ITEM_RADIUS: f32 = CORNER_RADIUS_MEDIUM;

/// Explorer/tree row height (`22px`).
pub const EXPLORER_TREE_ROW_HEIGHT: f32 = 22.0;
/// Classic pane/accordion header height (`22px`, `--pane-header-size`).
pub const PANE_HEADER_HEIGHT: f32 = 22.0;
/// Modern pane/accordion header height (`28px` per live Electron `1.151.1`).
pub const PANE_HEADER_MODERN_HEIGHT: f32 = 28.0;

/// Classic editor group header / tab bar container height (`35px`).
pub const EDITOR_GROUP_HEADER_HEIGHT: f32 = 35.0;
/// Modern editor group header / tab bar container height (`32px`).
pub const EDITOR_GROUP_HEADER_MODERN_HEIGHT: f32 = 32.0;
/// Modern connected editor tab height (`31px` per live Electron `1.151.1`).
pub const EDITOR_TAB_CONNECTED_HEIGHT: f32 = 31.0;
/// Modern pill editor tab height (`31px` per live Electron `1.151.1`).
pub const EDITOR_TAB_PILL_HEIGHT: f32 = 31.0;
/// Classic editor tab height (`35px`).
pub const EDITOR_TAB_CLASSIC_HEIGHT: f32 = 35.0;
/// Connected editor tab corner radius (`4px`).
pub const EDITOR_TAB_CONNECTED_RADIUS: f32 = CORNER_RADIUS_SMALL;
/// Pill editor tab corner radius (`6px`).
pub const EDITOR_TAB_PILL_RADIUS: f32 = CORNER_RADIUS_MEDIUM;

/// Breadcrumbs strip height (`22px`).
pub const BREADCRUMBS_HEIGHT: f32 = 22.0;

/// Modern panel header height (`32px`).
pub const PANEL_HEADER_MODERN_HEIGHT: f32 = 32.0;
/// Classic panel header height (`35px`).
pub const PANEL_HEADER_CLASSIC_HEIGHT: f32 = 35.0;
/// Modern panel composite tab height (`32px` per live Electron `1.151.1`).
pub const PANEL_TAB_MODERN_HEIGHT: f32 = 32.0;
/// Classic panel composite tab height (`35px`).
pub const PANEL_TAB_CLASSIC_HEIGHT: f32 = 35.0;
/// Modern panel composite tab corner radius (`4px`).
pub const PANEL_TAB_RADIUS: f32 = CORNER_RADIUS_SMALL;

/// Classic status bar height (`22px`).
pub const STATUS_BAR_HEIGHT: f32 = 22.0;
/// Modern status bar height (`28px` per live Electron `1.151.1`).
pub const STATUS_BAR_MODERN_HEIGHT: f32 = 28.0;
/// Modern status bar item height (`24px` per live Electron `1.151.1`).
pub const STATUS_BAR_ITEM_MODERN_HEIGHT: f32 = 24.0;
/// Classic status bar item height (`22px`).
pub const STATUS_BAR_ITEM_CLASSIC_HEIGHT: f32 = 22.0;
/// Modern status bar item corner radius (`4px`).
pub const STATUS_BAR_ITEM_RADIUS: f32 = CORNER_RADIUS_SMALL;

/// Keybinding label keycap height (`18px` per live Electron `1.151.1`).
pub const KEYBINDING_LABEL_HEIGHT: f32 = 18.0;
/// Keybinding label corner radius (`3px`).
pub const KEYBINDING_LABEL_RADIUS: f32 = 3.0;

/// Quick Input width (`600px`).
pub const QUICK_INPUT_WIDTH: f32 = 600.0;
/// Quick Input corner radius (`8px`).
pub const QUICK_INPUT_RADIUS: f32 = CORNER_RADIUS_LARGE;

/// Input box height (`26px`).
pub const INPUT_BOX_HEIGHT: f32 = 26.0;
/// Input box corner radius (`4px`).
pub const INPUT_BOX_RADIUS: f32 = CORNER_RADIUS_SMALL;
/// Checkbox square size (`18px`).
pub const CHECKBOX_SIZE: f32 = 18.0;
/// Checkbox corner radius (`3px`).
pub const CHECKBOX_RADIUS: f32 = 3.0;
/// Select box height (`26px`).
pub const SELECT_BOX_HEIGHT: f32 = 26.0;
/// Select box corner radius (`4px`).
pub const SELECT_BOX_RADIUS: f32 = CORNER_RADIUS_SMALL;

/// Sash thickness (`4px`, `--vscode-sash-size`).
pub const SASH_SIZE: f32 = 4.0;
/// Default Classic vertical scrollbar width (`10px`, square `0px` radius).
pub const SCROLLBAR_WIDTH: f32 = 10.0;
/// Modern UI vertical scrollbar width (`6px`, rounded `3px` radius).
pub const SCROLLBAR_MODERN_WIDTH: f32 = 6.0;

/// Medium widget shadow blur radius (replaces `cpui` `.shadow_md()`).
pub const SHADOW_MD_BLUR: f32 = 12.0;
/// Medium widget shadow vertical offset (replaces `cpui` `.shadow_md()`).
pub const SHADOW_MD_OFFSET: f32 = 2.0;
/// Large widget shadow blur radius (replaces `cpui` `.shadow_lg()`).
pub const SHADOW_LG_BLUR: f32 = 16.0;
/// Large widget shadow vertical offset (replaces `cpui` `.shadow_lg()`).
pub const SHADOW_LG_OFFSET: f32 = 4.0;

/// Returns the active `--vscode-widget-shadow` color from [`VscPalette`].
#[inline]
#[must_use]
pub fn vsc_widget_shadow() -> Color {
    VscPalette::current().widget_shadow
}

/// Notification toast width (`452px` per live Electron `ref-dom-boxes.json`).
pub const NOTIFICATION_TOAST_WIDTH: f32 = 452.0;
/// Notifications center width (`452px` per live Electron `ref-dom-boxes.json`).
pub const NOTIFICATIONS_CENTER_WIDTH: f32 = 452.0;

/// Converts an `Rgba8` theme token to `cpui::Color`.
#[inline]
#[must_use]
pub fn rgba_to_color(c: Rgba8) -> Color {
    Color::hex(c.to_rgb_u32()).alpha(c.alpha_f32())
}

/// Maps `WorkbenchColors` into a locked zero-motion `cpui::Theme` matching VS Code `1.151.1`
/// radii (`radius_sm: 4`, `radius: 6`, `radius_lg: 8`) and control heights.
#[must_use]
pub fn cpui_theme_from_workbench(colors: &WorkbenchColors, is_dark: bool) -> Theme {
    let base = if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    let accent = rgba_to_color(colors.activity_bar_active_border);
    let bg = rgba_to_color(colors.editor_bg);
    let surface = rgba_to_color(colors.side_bar_bg);
    let fg = rgba_to_color(colors.editor_fg);
    let muted_fg = rgba_to_color(colors.tab_inactive_fg);
    let border = rgba_to_color(colors.side_bar_border);
    let hover = rgba_to_color(colors.list_hover_bg);
    let sel = rgba_to_color(colors.quick_input_list_focus_bg);
    let focus = rgba_to_color(colors.focus_border);

    Theme {
        background: bg,
        foreground: fg,
        surface,
        muted: hover,
        muted_foreground: muted_fg,
        border,
        border_strong: focus,
        accent,
        accent_hover: accent,
        accent_active: accent,
        accent_foreground: rgba_to_color(colors.button.foreground),
        secondary: hover,
        secondary_foreground: fg,
        selection: sel,
        danger: rgba_to_color(colors.editor_error_fg),
        warning: rgba_to_color(colors.editor_warning_fg),
        ring: focus.alpha(0.0),
        tooltip: rgba_to_color(colors.quick_input_bg),
        tooltip_foreground: rgba_to_color(colors.quick_input_fg),
        radius_sm: CORNER_RADIUS_SMALL,
        radius: CORNER_RADIUS_MEDIUM,
        radius_lg: CORNER_RADIUS_LARGE,
        control_height_sm: 22.0,
        control_height: INPUT_BOX_HEIGHT,
        control_height_lg: 32.0,
        row_height: EXPLORER_TREE_ROW_HEIGHT,
        spacing: 4.0,
        motion: 0.0,
        ..base
    }
}

// codicon.css requests grayscale smoothing. Undo cpui-render 0.4.3's text
// contrast boost for hairlines using mean ramp coverage ∫(1-(1-x)^γ)dx = γ/(γ+1).
pub(crate) fn codicon_ink(color: Color) -> Color {
    let gamma = glyph_gamma(color);
    color.alpha(color.a * (gamma + 1.0) / (2.0 * gamma))
}

// codicon.css requests grayscale smoothing. For a 1px diagonal the covered
// area is 1 - (1 - 1/√2)², less E[offset²] = 1/12 for a rounded origin.
// Undo the cpui-render 0.4.3 coverage curve once at that mean coverage.
pub(crate) fn diagonal_ink(color: Color) -> Color {
    let coverage = std::f32::consts::SQRT_2 - 0.5 - 1.0 / 12.0;
    let boosted = 1.0 - (1.0 - coverage).powf(glyph_gamma(color));
    color.alpha(color.a * coverage / boosted)
}

fn glyph_gamma(color: Color) -> f32 {
    let light = 0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b >= 0.5;
    if light { 1.25 } else { 1.1 }
}

#[test]
fn diagonal_grayscale_preserves_tint_and_transparency() {
    for value in [0.0, 1.0] {
        let color = Color { r: value, g: value, b: value, a: 1.0 };
        let ink = diagonal_ink(color.alpha(0.5));
        assert_eq!((ink.r, ink.g, ink.b), (color.r, color.g, color.b));
        assert!(ink.a > 0.0 && ink.a < 0.5);
        assert_eq!(diagonal_ink(color.alpha(0.0)).a, 0.0);
    }
}
