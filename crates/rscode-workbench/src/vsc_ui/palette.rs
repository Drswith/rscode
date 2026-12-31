//! Lossless direct palette mapping from `rscode_theme::WorkbenchColors` to `cpui::Color`
//! (`ADR-0006` Hard Lock 2 — zero `cpui::Theme` reverse-guessing, zero `#454545` hardcoding).

use std::cell::Cell;

use cpui::{Color, FontKind};
use rscode_theme::WorkbenchColors;

use super::rgba_to_color;

/// Zero-allocation copyable color palette consumed by all `vsc_ui` atomic primitives.
///
/// Built directly from [`WorkbenchColors`] whenever the active theme or Modern UI mode changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VscPalette {
    /// Whether `workbench.experimental.modernUI` is enabled.
    pub modern_ui: bool,
    /// Whether the active theme base surface is dark.
    pub is_dark: bool,

    /// Default Codicon and disabled control colors.
    pub icon_fg: Color,
    /// Disabled menu labels and shortcuts.
    pub disabled_fg: Color,
    /// Settings select trigger and options (settingsEditorColorRegistry.ts).
    pub settings_dropdown_bg: Color,
    /// `settings.dropdownForeground`
    pub settings_dropdown_fg: Color,
    /// `settings.dropdownBorder`
    pub settings_dropdown_border: Color,
    /// `dropdown.listBackground`
    pub settings_dropdown_list_bg: Color,
    /// `settings.dropdownListBorder`
    pub settings_dropdown_list_border: Color,

    /// Settings checkbox inherits checkbox.* then dropdown.* (inputColors.ts:181–195).
    pub checkbox_bg: Color,
    /// Settings checkbox foreground.
    pub checkbox_fg: Color,
    /// Settings checkbox outline.
    pub checkbox_border: Color,
    /// defaultStyles.ts:205 and selectBoxCustom.ts:424.
    pub picker_group_fg: Color,
    /// Inline markdown links.
    pub text_link_fg: Color,
    /// Settings description text.
    pub description_fg: Color,
    /// Settings title text.
    pub settings_header_fg: Color,
    /// Modified setting indicator.
    pub settings_modified: Color,

    // Command Center (`commandCenter.*`)
    /// `--vscode-commandCenter-background`
    pub cmd_bg: Color,
    /// `--vscode-commandCenter-foreground`
    pub cmd_fg: Color,
    /// `--vscode-commandCenter-activeBackground`
    pub cmd_active_bg: Color,
    /// `--vscode-commandCenter-activeForeground`
    pub cmd_active_fg: Color,
    /// `--vscode-commandCenter-border`
    pub cmd_border: Color,
    /// `--vscode-commandCenter-activeBorder`
    pub cmd_active_border: Color,
    /// `--vscode-commandCenter-inactiveForeground`
    pub cmd_inactive_fg: Color,
    /// `--vscode-commandCenter-inactiveBorder`
    pub cmd_inactive_border: Color,

    // Menu & Menubar (`menu.*`, `menubar.*`)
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
    /// `--vscode-menu-selectionBorder`
    pub menu_sel_border: Color,
    /// `--vscode-menu-separatorBackground`
    pub menu_sep: Color,
    /// `--vscode-menubar-selectionBackground`
    pub menubar_sel_bg: Color,
    /// `--vscode-menubar-selectionForeground`
    pub menubar_sel_fg: Color,
    /// `--vscode-menubar-selectionBorder`
    pub menubar_sel_border: Color,

    // Input & Options (`input.*`, `inputOption.*`, `focusBorder`)
    /// `--vscode-input-background`
    pub input_bg: Color,
    /// `--vscode-input-foreground`
    pub input_fg: Color,
    /// `--vscode-input-border`
    pub input_border: Color,
    /// `--vscode-input-placeholderForeground`
    pub input_placeholder_fg: Color,
    /// Monaco editor placeholder (placeholderText.contribution.ts:16).
    pub editor_placeholder_fg: Color,
    /// `--vscode-focusBorder`
    pub focus_border: Color,
    /// `--vscode-inputOption-activeBackground`
    pub input_opt_active_bg: Color,
    /// `--vscode-inputOption-activeBorder`
    pub input_opt_active_border: Color,
    /// `--vscode-inputOption-activeForeground`
    pub input_opt_active_fg: Color,
    /// `--vscode-inputOption-hoverBackground`
    pub input_opt_hover_bg: Color,

    // Button & Toolbar (`button.*`, `toolbar.*`)
    /// `--vscode-button-background`
    pub btn_bg: Color,
    /// `--vscode-button-foreground`
    pub btn_fg: Color,
    /// `--vscode-button-hoverBackground`
    pub btn_hover_bg: Color,
    /// `--vscode-button-border`
    pub btn_border: Color,
    /// `--vscode-button-separator`
    pub btn_separator: Color,
    /// `--vscode-button-secondaryBackground`
    pub btn_secondary_bg: Color,
    /// `--vscode-button-secondaryForeground`
    pub btn_secondary_fg: Color,
    /// `--vscode-button-secondaryHoverBackground`
    pub btn_secondary_hover_bg: Color,
    /// `--vscode-toolbar-hoverBackground`
    pub toolbar_hover_bg: Color,
    /// `--vscode-toolbar-hoverOutline`
    pub toolbar_hover_outline: Color,
    /// `--vscode-toolbar-activeBackground`
    pub toolbar_active_bg: Color,

    // Breadcrumbs (`breadcrumb.*`)
    /// `--vscode-breadcrumb-background`
    pub breadcrumb_bg: Color,
    /// `--vscode-breadcrumb-foreground`
    pub breadcrumb_fg: Color,
    /// `--vscode-breadcrumb-focusForeground`
    pub breadcrumb_focus_fg: Color,
    /// `--vscode-breadcrumb-activeSelectionForeground`
    pub breadcrumb_active_sel_fg: Color,

    // Keybinding Label (`keybindingLabel.*`)
    /// `--vscode-keybindingLabel-background`
    pub kbd_bg: Color,
    /// `--vscode-keybindingLabel-foreground`
    pub kbd_fg: Color,
    /// `--vscode-keybindingLabel-border`
    pub kbd_border: Color,
    /// `--vscode-keybindingLabel-bottomBorder`
    pub kbd_bottom_border: Color,

    // Widget & Surface (`surface.*`, `editorWidget.*`, `editorHoverWidget.*`, `badge.*`, `scrollbarSlider.*`)
    /// `--vscode-surface-background`
    pub surface_bg: Color,
    /// `--vscode-surface-border`
    pub surface_border: Color,
    /// `--vscode-editorWidget-background`
    pub editor_widget_bg: Color,
    /// `--vscode-editorWidget-foreground`
    pub editor_widget_fg: Color,
    /// `--vscode-editorWidget-border`
    pub editor_widget_border: Color,
    /// `--vscode-widget-shadow`
    pub widget_shadow: Color,
    /// `--vscode-editorHoverWidget-background`
    pub hover_widget_bg: Color,
    /// `--vscode-editorHoverWidget-foreground`
    pub hover_widget_fg: Color,
    /// `--vscode-editorHoverWidget-border`
    pub hover_widget_border: Color,
    /// `--vscode-badge-background`
    pub badge_bg: Color,
    /// `--vscode-badge-foreground`
    pub badge_fg: Color,
    /// `--vscode-scrollbar-shadow`
    pub scrollbar_shadow: Color,
    /// `--vscode-scrollbarSlider-background`
    pub scrollbar_bg: Color,
    /// `--vscode-scrollbarSlider-hoverBackground`
    pub scrollbar_hover_bg: Color,
    /// `--vscode-scrollbarSlider-activeBackground`
    pub scrollbar_active_bg: Color,
    /// `--vscode-sash-hoverBorder`
    pub sash_hover_border: Color,
    /// `--vscode-sideBar-dropBackground`
    pub side_bar_drop_bg: Color,

    // Tab Hover & Panel Title (`tab.hover*`, `panelTitle.*`)
    /// `--vscode-tab-hoverBackground`
    pub tab_hover_bg: Color,
    /// `--vscode-tab-unfocusedHoverBackground`
    pub tab_unfocused_hover_bg: Color,
    /// `--vscode-tab-hoverForeground`
    pub tab_hover_fg: Color,
    /// `--vscode-tab-hoverBorder`
    pub tab_hover_border: Color,
    /// `--vscode-panelTitle-activeForeground`
    pub panel_title_active_fg: Color,
    /// `--vscode-panelTitle-inactiveForeground`
    pub panel_title_inactive_fg: Color,
    /// `--vscode-panelTitle-activeBorder`
    pub panel_title_active_border: Color,
    /// Pressed status labels keep their hover fill in high contrast.
    pub status_bar_item_active_bg: Option<Color>,
    /// `--vscode-contrastActiveBorder`
    pub active_contrast_border: Color,
    /// `--vscode-statusBarItem-hoverForeground`
    pub status_bar_item_hover_fg: Color,
    /// `--vscode-statusBarItem-remoteForeground`
    pub status_bar_remote_fg: Color,
    /// `--vscode-statusBarItem-remoteHoverForeground`
    pub status_bar_remote_hover_fg: Color,
    /// `--vscode-statusBarItem-remoteBackground`
    pub status_bar_remote_bg: Color,
    /// `--vscode-statusBarItem-remoteHoverBackground`
    pub status_bar_remote_hover_bg: Color,
    /// `--vscode-statusBarItem-prominentHoverForeground`
    pub status_bar_prominent_hover_fg: Color,
    /// `--vscode-statusBarItem-prominentHoverBackground`
    pub status_bar_prominent_hover_bg: Color,
    /// `--vscode-statusBar-debuggingForeground`
    pub status_bar_debugging_fg: Color,
    /// `--vscode-statusBar-debuggingBackground`
    pub status_bar_debugging_bg: Color,
    /// `--vscode-statusBarItem-prominentForeground`
    pub status_bar_prominent_fg: Color,
    /// `--vscode-statusBarItem-prominentBackground`
    pub status_bar_prominent_bg: Color,

    // Common workbench semantics
    /// `--vscode-quickInputList-focusBackground` / `--vscode-list-activeSelectionBackground`
    pub list_focus_bg: Color,
    /// `--vscode-quickInputList-focusForeground`
    pub list_focus_fg: Color,
    /// `--vscode-list-hoverBackground`
    pub hover_bg: Color,
    /// Secondary / shortcut / disabled text
    pub muted_fg: Color,
    /// Warning badge foreground.
    pub warning_fg: Color,
    /// Destructive action foreground
    pub danger_fg: Color,
    /// Active foreground
    pub fg: Color,
}

thread_local! {
    static ACTIVE_VSC_PALETTE: Cell<VscPalette> = Cell::new(
        VscPalette::from_workbench_colors(&WorkbenchColors::dark_modern(), true),
    );
    static ACTIVE_CODICON_FONT: Cell<FontKind> = const { Cell::new(FontKind::Ui) };
    static ACTIVE_SETI_FONT: Cell<FontKind> = const { Cell::new(FontKind::Ui) };
}

/// Updates the active thread-local [`VscPalette`] (zero heap allocations).
#[inline]
pub fn set_active_vsc_palette(palette: VscPalette) {
    ACTIVE_VSC_PALETTE.with(|cell| cell.set(palette));
}

/// Updates the active Codicon and Seti icon font handles for `vsc_ui` primitives.
#[inline]
pub fn set_active_icon_fonts(codicon: FontKind, seti: FontKind) {
    ACTIVE_CODICON_FONT.with(|cell| cell.set(codicon));
    ACTIVE_SETI_FONT.with(|cell| cell.set(seti));
}

/// Returns the active Codicon [`FontKind`] registered by `WorkbenchApp`.
#[inline]
#[must_use]
pub fn active_codicon_font() -> FontKind {
    ACTIVE_CODICON_FONT.with(Cell::get)
}

/// Returns the active Seti [`FontKind`] registered by `WorkbenchApp`.
#[inline]
#[must_use]
pub fn active_seti_font() -> FontKind {
    ACTIVE_SETI_FONT.with(Cell::get)
}

/// Zero-allocation lookup for core VS Code `codicon.ttf` codepoints used by `vsc_ui` primitives.
///
/// Exact values synchronized with `crates/rscode-theme/assets/icons/codicon_mapping.json`.
#[inline]
#[must_use]
pub fn codicon_glyph(name: &str) -> Option<char> {
    match name {
        "light-bulb" => char::from_u32(0xea61),
        "new-file" => char::from_u32(60031),
        "search" => char::from_u32(60013),
        "close" => char::from_u32(60022),
        "symbol-method" => char::from_u32(60044),
        "arrow-left" => char::from_u32(60059),
        "arrow-right" => char::from_u32(60060),
        "check" => char::from_u32(60082),
        "case-sensitive" => char::from_u32(60081),
        "chevron-down" => char::from_u32(60084),
        "chevron-right" => char::from_u32(60086),
        "folder" => char::from_u32(0xea83),
        "clear-all" => char::from_u32(60095),
        "collapse-all" => char::from_u32(60101),
        "preserve-case" => char::from_u32(60206),
        "refresh" => char::from_u32(60215),
        "regex" => char::from_u32(60216),
        "replace-all" => char::from_u32(60220),
        "replace" => char::from_u32(60221),
        "whole-word" => char::from_u32(60286),
        "selection" => char::from_u32(60293),
        "list-tree" => char::from_u32(60294),
        "files" => char::from_u32(0xeaf0),
        "source-control" => char::from_u32(0xea68),
        "debug-alt" => char::from_u32(0xeb91),
        "extensions" => char::from_u32(0xeae6),
        "history" => char::from_u32(0xea82),
        "open-preview" => char::from_u32(0xeb28),
        "error" => char::from_u32(0xea87),
        "output" => char::from_u32(0xeb9d),
        "debug-console" => char::from_u32(0xeb9b),
        "terminal" => char::from_u32(0xea85),
        "plug" => char::from_u32(0xeb2d),
        "layout-panel" => char::from_u32(60402),
        "layout-sidebar-left" => char::from_u32(60403),
        "layout-sidebar-right" => char::from_u32(60404),
        "layout-sidebar-right-off" => char::from_u32(60416),
        "layout-panel-off" => char::from_u32(60417),
        "layout-sidebar-left-off" => char::from_u32(60418),
        _ => None,
    }
}

impl crate::WorkbenchApp {
    /// Syncs `cpui::Theme` (when dirty) and refreshes the active thread-local [`VscPalette`]
    /// with zero heap allocations on steady frames.
    pub(crate) fn sync_theme_and_palette(&mut self, ui: &mut cpui::Ui<'_>) {
        if self.theme_dirty || self.synced_cpui_theme.is_none() {
            let mapped = super::cpui_theme_from_workbench(&self.colors, self.is_dark_theme);
            if self.synced_cpui_theme != Some(mapped) {
                ui.set_theme(mapped);
                self.synced_cpui_theme = Some(mapped);
            }
            let modern_ui = self.shell_metrics.mode != crate::shell_metrics::ShellMode::Classic;
            self.vsc_palette = VscPalette::from_workbench_colors(&self.colors, modern_ui);
            self.theme_dirty = false;
        }
        let mut palette = self.vsc_palette;
        if self.active_theme().is_high_contrast() {
            palette.status_bar_item_active_bg = None;
        }
        set_active_vsc_palette(palette);
        super::system_font::activate(self.font_kinds.system);
        set_active_icon_fonts(self.font_kinds.codicon, self.font_kinds.seti);
    }
}

impl VscPalette {
    /// Constructs a lossless [`VscPalette`] directly from [`WorkbenchColors`].
    #[must_use]
    pub fn from_workbench_colors(colors: &WorkbenchColors, modern_ui: bool) -> Self {
        let is_dark = colors.editor_bg.opaque().relative_luminance() < 0.25;
        let cc = &colors.command_center;
        let m = &colors.menu;
        let inp = &colors.input;
        let btn = &colors.button;
        let bc = &colors.breadcrumb;
        let kbd = &colors.keybinding_label;
        let ws = &colors.widget_surface;
        let dd = &colors.dropdown;
        Self {
            modern_ui,
            is_dark,
            icon_fg: rgba_to_color(colors.icon_fg),
            disabled_fg: rgba_to_color(colors.disabled_fg),
            settings_dropdown_bg: rgba_to_color(dd.settings_background.unwrap_or(dd.background)),
            settings_dropdown_fg: rgba_to_color(dd.settings_foreground.unwrap_or(dd.foreground)),
            settings_dropdown_border: rgba_to_color(dd.settings_border.or(dd.border).unwrap_or(dd.background)),
            settings_dropdown_list_bg: rgba_to_color(dd.list_background.unwrap_or(dd.background)),
            settings_dropdown_list_border: rgba_to_color(dd.settings_list_border.unwrap_or(ws.editor_widget_border)),
            checkbox_bg: rgba_to_color(dd.settings_checkbox_bg.or(dd.checkbox_bg).unwrap_or(dd.background)),
            checkbox_fg: rgba_to_color(dd.settings_checkbox_fg.or(dd.checkbox_fg).unwrap_or(dd.foreground)),
            checkbox_border: rgba_to_color(dd.settings_checkbox_border.or(dd.checkbox_border).or(dd.border).unwrap_or(dd.background)),
            picker_group_fg: rgba_to_color(colors.picker_group_fg),
            text_link_fg: rgba_to_color(colors.text_link_fg),
            description_fg: rgba_to_color(colors.foreground),
            settings_header_fg: rgba_to_color(colors.settings_header_fg),
            settings_modified: rgba_to_color(colors.settings_modified),
            cmd_bg: rgba_to_color(cc.background),
            cmd_fg: rgba_to_color(cc.foreground),
            cmd_active_bg: rgba_to_color(cc.active_background),
            cmd_active_fg: rgba_to_color(cc.active_foreground),
            cmd_border: rgba_to_color(cc.border),
            cmd_active_border: rgba_to_color(cc.active_border),
            cmd_inactive_fg: rgba_to_color(cc.inactive_foreground),
            cmd_inactive_border: rgba_to_color(cc.inactive_border),
            menu_bg: rgba_to_color(m.background),
            menu_fg: rgba_to_color(m.foreground),
            menu_border: rgba_to_color(m.border),
            menu_sel_bg: rgba_to_color(m.selection_background),
            menu_sel_fg: rgba_to_color(m.selection_foreground),
            menu_sel_border: rgba_to_color(m.selection_border),
            menu_sep: rgba_to_color(m.separator_background),
            menubar_sel_bg: rgba_to_color(m.menubar_selection_background),
            menubar_sel_fg: rgba_to_color(m.menubar_selection_foreground),
            menubar_sel_border: rgba_to_color(m.menubar_selection_border),
            input_bg: rgba_to_color(inp.background),
            input_fg: rgba_to_color(inp.foreground),
            input_border: rgba_to_color(inp.border),
            input_placeholder_fg: rgba_to_color(inp.placeholder_foreground),
            editor_placeholder_fg: rgba_to_color(colors.editor_placeholder_fg.unwrap_or(colors.editor_ghost_text_fg)),
            focus_border: rgba_to_color(inp.focus_border),
            input_opt_active_bg: rgba_to_color(inp.option_active_background),
            input_opt_active_border: rgba_to_color(inp.option_active_border),
            input_opt_active_fg: rgba_to_color(inp.option_active_foreground),
            input_opt_hover_bg: rgba_to_color(inp.option_hover_background),
            btn_bg: rgba_to_color(btn.background),
            btn_fg: rgba_to_color(btn.foreground),
            btn_hover_bg: rgba_to_color(btn.hover_background),
            btn_border: rgba_to_color(btn.border),
            btn_separator: rgba_to_color(btn.separator),
            btn_secondary_bg: rgba_to_color(btn.secondary_background),
            btn_secondary_fg: rgba_to_color(btn.secondary_foreground),
            btn_secondary_hover_bg: rgba_to_color(btn.secondary_hover_background),
            toolbar_hover_bg: rgba_to_color(btn.toolbar_hover_background),
            toolbar_hover_outline: rgba_to_color(btn.toolbar_hover_outline),
            toolbar_active_bg: rgba_to_color(btn.toolbar_active_background),
            breadcrumb_bg: rgba_to_color(bc.background),
            breadcrumb_fg: rgba_to_color(bc.foreground),
            breadcrumb_focus_fg: rgba_to_color(bc.focus_foreground),
            breadcrumb_active_sel_fg: rgba_to_color(bc.active_selection_foreground),
            kbd_bg: rgba_to_color(kbd.background),
            kbd_fg: rgba_to_color(kbd.foreground),
            kbd_border: rgba_to_color(kbd.border),
            kbd_bottom_border: rgba_to_color(kbd.bottom_border),
            surface_bg: rgba_to_color(ws.surface_background),
            surface_border: rgba_to_color(ws.surface_border),
            editor_widget_bg: rgba_to_color(ws.editor_widget_background),
            editor_widget_fg: rgba_to_color(ws.editor_widget_foreground),
            editor_widget_border: rgba_to_color(ws.editor_widget_border),
            widget_shadow: rgba_to_color(ws.widget_shadow),
            hover_widget_bg: rgba_to_color(ws.editor_hover_widget_background),
            hover_widget_fg: rgba_to_color(ws.editor_hover_widget_foreground),
            hover_widget_border: rgba_to_color(ws.editor_hover_widget_border),
            badge_bg: rgba_to_color(ws.badge_background),
            badge_fg: rgba_to_color(ws.badge_foreground),
            scrollbar_shadow: rgba_to_color(ws.scrollbar_shadow),
            scrollbar_bg: rgba_to_color(ws.scrollbar_slider_background),
            scrollbar_hover_bg: rgba_to_color(ws.scrollbar_slider_hover_background),
            scrollbar_active_bg: rgba_to_color(ws.scrollbar_slider_active_background),
            sash_hover_border: rgba_to_color(ws.sash_hover_border),
            side_bar_drop_bg: rgba_to_color(ws.side_bar_drop_background),
            tab_hover_bg: rgba_to_color(colors.tab_hover_bg),
            tab_unfocused_hover_bg: rgba_to_color(colors.tab_unfocused_hover_bg),
            tab_hover_fg: rgba_to_color(colors.tab_hover_fg),
            tab_hover_border: rgba_to_color(colors.tab_hover_border),
            panel_title_active_fg: rgba_to_color(colors.panel_title_active_fg),
            panel_title_inactive_fg: rgba_to_color(colors.panel_title_inactive_fg),
            panel_title_active_border: rgba_to_color(colors.panel_title_active_border),
            status_bar_item_active_bg: Some(rgba_to_color(colors.status_bar_item_active_bg)),
            active_contrast_border: rgba_to_color(colors.active_contrast_border),
            status_bar_item_hover_fg: rgba_to_color(colors.status_bar_item_hover_fg),
            status_bar_remote_fg: rgba_to_color(colors.status_bar_remote_fg),
            status_bar_remote_hover_fg: rgba_to_color(colors.status_bar_remote_hover_fg),
            status_bar_remote_bg: rgba_to_color(colors.status_bar_remote_bg),
            status_bar_remote_hover_bg: rgba_to_color(colors.status_bar_remote_hover_bg),
            status_bar_prominent_hover_fg: rgba_to_color(colors.status_bar_prominent_hover_fg),
            status_bar_prominent_hover_bg: rgba_to_color(colors.status_bar_prominent_hover_bg),
            status_bar_debugging_fg: rgba_to_color(colors.status_bar_debugging_fg),
            status_bar_debugging_bg: rgba_to_color(colors.status_bar_debugging_bg),
            status_bar_prominent_fg: rgba_to_color(colors.status_bar_prominent_fg.unwrap_or(colors.status_bar_fg)),
            status_bar_prominent_bg: rgba_to_color(colors.status_bar_prominent_bg),
            list_focus_bg: rgba_to_color(colors.quick_input_list_focus_bg),
            list_focus_fg: rgba_to_color(colors.quick_input_list_focus_fg),
            hover_bg: rgba_to_color(colors.list_hover_bg),
            muted_fg: rgba_to_color(colors.tab_inactive_fg),
            warning_fg: rgba_to_color(colors.editor_warning_fg),
            danger_fg: rgba_to_color(colors.editor_error_fg),
            fg: rgba_to_color(colors.editor_fg),
        }
    }

    /// Reads the active thread-local [`VscPalette`] synced by `WorkbenchApp` (zero allocations).
    #[inline]
    #[must_use]
    pub fn current() -> Self {
        ACTIVE_VSC_PALETTE.with(Cell::get)
    }
}
