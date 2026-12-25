//! Locked VS Code `1.151.1` pure-CPU atomic UI primitives (`ADR-0005` Decision A).
//!
//! Business views under `crates/rscode-workbench/src/` must use these primitives instead of
//! calling `cpui`'s native `ui.context_menu`, `ui.menu_bar`, `ui.tabs`, `ui.select`, or
//! `ui.checkbox` directly (enforced statically by `scripts/guardrails.sh`).

pub mod chrome_items;
pub mod controls;
pub mod floating_menu;
pub mod pane_stack;
pub mod tabs;

use cpui::{Color, Theme, Ui};
use rscode_theme::{Rgba8, WorkbenchColors};

pub use chrome_items::{
    VscActivityBarItem, VscCommandCenter, VscIconButton, VscStatusBarItem,
};
pub use controls::{
    VscCheckbox, VscInputBox, VscSelect, vsc_scrollbar_mode,
};
pub use floating_menu::{
    VscFloatingMenu, VscMenuBuilder, VscMenuEntry, floating_menu_check_gutter_rect,
    reset_floating_menu_state, vsc_context_menu, vsc_dropdown_menu,
};
pub use pane_stack::{
    MAX_PANE_STACK_ITEMS, PaneDescriptor, PaneStackColors, PaneStackEvent, VscPaneStack,
    VscPaneStackState, compute_pair_drag_ratios, compute_pane_heights,
};
pub use tabs::{VscEditorTab, VscEditorTabStyle, VscPanelTab};

// Typed pixel metrics synchronized with `specs/vscode-1.151.1-dom-metrics.json`.

/// `--vscode-cornerRadius-small` (`4px`).
pub const CORNER_RADIUS_SMALL: f32 = 4.0;
/// `--vscode-cornerRadius-medium` (`6px`).
pub const CORNER_RADIUS_MEDIUM: f32 = 6.0;
/// `--vscode-cornerRadius-large` (`8px`).
pub const CORNER_RADIUS_LARGE: f32 = 8.0;
/// `--vscode-strokeThickness` (`1px`).
pub const STROKE_THICKNESS: f32 = 1.0;

/// Title bar fixed height (`32px`).
pub const TITLE_BAR_HEIGHT: f32 = 32.0;
/// Command Center capsule height (`22px`).
pub const COMMAND_CENTER_HEIGHT: f32 = 22.0;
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
/// Floating menu row height (`26px`).
pub const FLOATING_MENU_ROW_HEIGHT: f32 = 26.0;
/// Floating menu left check/icon gutter width (`20px`).
pub const FLOATING_MENU_CHECK_GUTTER_WIDTH: f32 = 20.0;
/// Floating menu outer corner radius (`6px`).
pub const FLOATING_MENU_OUTER_RADIUS: f32 = CORNER_RADIUS_MEDIUM;
/// Floating menu inner row highlight radius (`4px`).
pub const FLOATING_MENU_INNER_RADIUS: f32 = CORNER_RADIUS_SMALL;
/// Floating menu outer padding (`4px`).
pub const FLOATING_MENU_PADDING: f32 = 4.0;
/// Floating menu horizontal row padding (`6px`).
pub const FLOATING_MENU_ROW_PAD_X: f32 = 6.0;
/// Floating menu separator height (`1px`).
pub const FLOATING_MENU_SEPARATOR_HEIGHT: f32 = 1.0;

/// Default Activity Bar width (`48px`).
pub const ACTIVITY_BAR_WIDTH: f32 = 48.0;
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
/// Pane/accordion header height (`22px`, `--pane-header-size`).
pub const PANE_HEADER_HEIGHT: f32 = 22.0;

/// Editor group header / tab bar container height (`35px`).
pub const EDITOR_GROUP_HEADER_HEIGHT: f32 = 35.0;
/// Modern connected editor tab height (`24px`).
pub const EDITOR_TAB_CONNECTED_HEIGHT: f32 = 24.0;
/// Modern pill editor tab height (`24px`).
pub const EDITOR_TAB_PILL_HEIGHT: f32 = 24.0;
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
/// Modern panel composite tab height (`24px`).
pub const PANEL_TAB_MODERN_HEIGHT: f32 = 24.0;
/// Classic panel composite tab height (`35px`).
pub const PANEL_TAB_CLASSIC_HEIGHT: f32 = 35.0;
/// Modern panel composite tab corner radius (`4px`).
pub const PANEL_TAB_RADIUS: f32 = CORNER_RADIUS_SMALL;

/// Status bar height (`22px`).
pub const STATUS_BAR_HEIGHT: f32 = 22.0;
/// Modern status bar item height (`20px`).
pub const STATUS_BAR_ITEM_MODERN_HEIGHT: f32 = 20.0;
/// Classic status bar item height (`22px`).
pub const STATUS_BAR_ITEM_CLASSIC_HEIGHT: f32 = 22.0;
/// Modern status bar item corner radius (`4px`).
pub const STATUS_BAR_ITEM_RADIUS: f32 = CORNER_RADIUS_SMALL;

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
/// Default vertical scrollbar width (`10px`).
pub const SCROLLBAR_WIDTH: f32 = 10.0;

/// Notification toast width (`420px`).
pub const NOTIFICATION_TOAST_WIDTH: f32 = 420.0;
/// Notifications center width (`420px`).
pub const NOTIFICATIONS_CENTER_WIDTH: f32 = 420.0;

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
        accent_foreground: Color::hex(0xFFFFFF),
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

/// Copyable color palette consumed by `vsc_ui` primitives derived directly from `Ui::theme()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VscPalette {
    /// `--vscode-menu-background`
    pub menu_bg: Color,
    /// `--vscode-menu-foreground`
    pub menu_fg: Color,
    /// `--vscode-menu-border`
    pub menu_border: Color,
    /// `--vscode-menu-selectionBackground`
    pub menu_sel_bg: Color,
    /// `--vscode-menu-selectionForeground`
    pub menu_sel_fg: Color,
    /// `--vscode-menu-separatorBackground`
    pub menu_sep: Color,
    /// `--vscode-focusBorder`
    pub focus_border: Color,
    /// `--vscode-toolbar-hoverBackground` / `list.hoverBackground`
    pub hover_bg: Color,
    /// `--vscode-input-background`
    pub input_bg: Color,
    /// `--vscode-input-foreground`
    pub input_fg: Color,
    /// `--vscode-input-border`
    pub input_border: Color,
    /// Secondary / shortcut / disabled text
    pub muted_fg: Color,
    /// Destructive action foreground
    pub danger_fg: Color,
    /// Active foreground
    pub fg: Color,
}

impl VscPalette {
    /// Derives a VS Code-aligned palette from the currently synced `cpui::Theme`.
    #[must_use]
    pub fn from_ui(ui: &Ui<'_>) -> Self {
        let t = ui.theme();
        let is_dark = t.is_dark();
        let menu_bg = t.tooltip;
        let menu_fg = t.tooltip_foreground;
        let menu_border = if is_dark {
            Color::hex(0x454545)
        } else {
            Color::hex(0xCECECE)
        };
        let menu_sep = if is_dark {
            Color::hex(0x454545)
        } else {
            Color::hex(0xD4D4D4)
        };
        let menu_sel_bg = t.selection;
        let menu_sel_fg = Color::hex(0xFFFFFF);
        let focus_border = t.border_strong;
        Self {
            menu_bg,
            menu_fg,
            menu_border,
            menu_sel_bg,
            menu_sel_fg,
            menu_sep,
            focus_border,
            hover_bg: t.muted,
            input_bg: if is_dark {
                t.background.mix(Color::hex(0xFFFFFF), 0.06)
            } else {
                Color::hex(0xFFFFFF)
            },
            input_fg: t.foreground,
            input_border: menu_border,
            muted_fg: t.muted_foreground,
            danger_fg: t.danger,
            fg: t.foreground,
        }
    }
}
