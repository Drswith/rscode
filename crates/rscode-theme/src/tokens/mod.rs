//! Typed VS Code workbench color tokens, syntax highlight style, fine-grained UI sub-palettes,
//! and Modern UI contrast fallback derivation.
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `extensions/theme-defaults/themes/{2026-dark,2026-light,dark_modern,light_modern}.json`
//! - `src/vs/workbench/common/theme.ts`
//! - `src/vs/platform/theme/common/colorRegistry.ts`

mod derive;
mod modern;
mod subpalettes;

use crate::Rgba8;

pub use derive::FallbackSources;
pub(crate) use derive::derive_ui_subpalettes;
pub(crate) use subpalettes::ExplicitSubpaletteFlags;
pub use modern::{ModernUiInputs, derive_modern_ui_tokens};
pub use subpalettes::{
    BreadcrumbTokens, ButtonAndToolbarTokens, CommandCenterTokens, InputTokens,
    KeybindingLabelTokens, MenuTokens, WidgetAndSurfaceTokens,
};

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

/// Typed color palette covering all 6 VS Code Workbench zones, Editor/Diff canvas,
/// Modern UI floating shell tokens, 7 fine-grained UI sub-palettes (~95+ UI tokens),
/// and ANSI 16 terminal colors.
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
    /// `list.activeSelectionForeground`
    pub list_active_selection_fg: Rgba8,
    /// `list.inactiveSelectionBackground`
    pub list_inactive_selection_bg: Rgba8,
    /// `list.inactiveSelectionForeground`
    pub list_inactive_selection_fg: Rgba8,
    /// `list.focusOutline`
    pub list_focus_outline: Rgba8,
    /// `list.focusAndSelectionOutline`
    pub list_focus_and_selection_outline: Rgba8,
    /// `tree.indentGuidesStroke`
    pub tree_indent_guides_stroke: Rgba8,
    /// `list.highlightForeground`
    pub list_highlight_fg: Rgba8,
    /// `quickInputList.focusHighlightForeground`
    pub quick_input_focus_highlight_fg: Rgba8,
    /// `modernTab.activeForeground`
    pub modern_tab_active_fg: Rgba8,
    /// `modernTab.hoverBackground`
    pub modern_tab_hover_bg: Rgba8,
    /// `modernTab.hoverForeground`
    pub modern_tab_hover_fg: Rgba8,
    /// Connected strip surface and hover fill (connectedEditorTabs.css).
    pub connected_tab_active_bg: Rgba8,
    /// Connected row hover, distinct from a standalone modern pill.
    pub connected_tab_hover_bg: Rgba8,
    /// `modernEditorTab.activeBackground`
    pub modern_editor_tab_active_bg: Rgba8,
    /// `modernEditorTab.activeForeground`
    pub modern_editor_tab_active_fg: Rgba8,
    /// `modernEditorTab.hoverBackground`
    pub modern_editor_tab_hover_bg: Rgba8,
    /// `modernEditorTab.hoverForeground`
    pub modern_editor_tab_hover_fg: Rgba8,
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
    /// `tab.hoverBackground`
    pub tab_hover_bg: Rgba8,
    /// `tab.unfocusedHoverBackground`
    pub tab_unfocused_hover_bg: Rgba8,
    /// `tab.hoverForeground`
    pub tab_hover_fg: Rgba8,
    /// `tab.hoverBorder`
    pub tab_hover_border: Rgba8,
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
    /// `editor.lineHighlightBorder`
    pub editor_line_highlight_border: Rgba8,
    /// `editor.findMatchHighlightBackground`
    pub editor_find_match_highlight_bg: Rgba8,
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
    /// `panelInput.border` (panelpart.css)
    pub panel_input_border: Rgba8,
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
    /// `gitDecoration.modifiedResourceForeground`
    pub git_modified_fg: Rgba8,
    /// `modernActivityBarItem.hoverBackground`
    pub modern_activity_bar_hover_bg: Rgba8,
    /// `modernActivityBarItem.hoverForeground`
    pub modern_activity_bar_hover_fg: Rgba8,
    /// `pickerGroup.border`
    pub picker_group_border: Rgba8,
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
    /// Title bar Command Center capsule tokens (`commandCenter.*`).
    pub command_center: CommandCenterTokens,
    /// Floating menu and menubar tokens (`menu.*`, `menubar.*`).
    pub menu: MenuTokens,
    /// Input box and inline option toggle tokens (`input.*`, `inputOption.*`).
    pub input: InputTokens,
    /// Primary/secondary button and toolbar icon button tokens (`button.*`, `toolbar.*`).
    pub button: ButtonAndToolbarTokens,
    /// Breadcrumb bar tokens (`breadcrumb.*`).
    pub breadcrumb: BreadcrumbTokens,
    /// Keybinding shortcut keycap tokens (`keybindingLabel.*`).
    pub keybinding_label: KeybindingLabelTokens,
    /// Surface, widget, hover card, badge, scrollbar, sash, and drop tokens.
    pub widget_surface: WidgetAndSurfaceTokens,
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
            list_active_selection_fg: Rgba8::rgb(0xFFFFFF),
            list_inactive_selection_bg: Rgba8::rgb(0x37373D),
            list_inactive_selection_fg: Rgba8::rgb(0xCCCCCC),
            list_focus_outline: Rgba8::rgb(0x0078D4),
            list_focus_and_selection_outline: Rgba8::rgb(0x0078D4),
            tree_indent_guides_stroke: Rgba8::rgb(0x585858),
            list_highlight_fg: Rgba8::rgb(0x2AAAFF),
            quick_input_focus_highlight_fg: Rgba8::rgb(0x2AAAFF),
            modern_tab_active_fg: Rgba8::rgb(0xCCCCCC),
            modern_tab_hover_bg: Rgba8::rgb(0x2A2D2E),
            modern_tab_hover_fg: Rgba8::rgb(0xCCCCCC),
            connected_tab_active_bg: Rgba8::rgb(0x1F1F1F),
            connected_tab_hover_bg: Rgba8::rgb(0x2A2D2E),
            modern_editor_tab_active_bg: Rgba8::rgb(0x37373D),
            modern_editor_tab_active_fg: Rgba8::rgb(0xCCCCCC),
            modern_editor_tab_hover_bg: Rgba8::rgb(0x2A2D2E),
            modern_editor_tab_hover_fg: Rgba8::rgb(0xCCCCCC),
            list_hover_bg: Rgba8::rgb(0x2A2D2E),
            tab_bar_bg: Rgba8::rgb(0x181818),
            tab_active_bg: Rgba8::rgb(0x1F1F1F),
            tab_active_fg: Rgba8::rgb(0xFFFFFF),
            tab_active_border_top: Rgba8::rgb(0x0078D4),
            tab_inactive_bg: Rgba8::rgb(0x181818),
            tab_inactive_fg: Rgba8::rgb(0x9D9D9D),
            tab_border: Rgba8::rgb(0x2B2B2B),
            tab_hover_bg: Rgba8::rgb(0x1F1F1F),
            tab_unfocused_hover_bg: Rgba8::rgb(0x1F1F1F),
            tab_hover_fg: Rgba8::rgb(0xFFFFFF),
            tab_hover_border: Rgba8::rgba(0x00000000),
            editor_bg: Rgba8::rgb(0x1F1F1F),
            editor_fg: Rgba8::rgb(0xCCCCCC),
            editor_line_number_fg: Rgba8::rgb(0x6E7681),
            editor_line_number_active_fg: Rgba8::rgb(0xCCCCCC),
            editor_line_highlight_bg: Rgba8::rgba(0x00000000),
            editor_line_highlight_border: Rgba8::rgb(0x282828),
            editor_find_match_highlight_bg: Rgba8::rgba(0xEA5C0055),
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
            panel_input_border: Rgba8::rgb(0x2B2B2B),
            panel_title_active_border: Rgba8::rgb(0x0078D4),
            panel_title_active_fg: Rgba8::rgb(0xCCCCCC),
            panel_title_inactive_fg: Rgba8::rgb(0x9D9D9D),
            status_bar_bg: Rgba8::rgb(0x181818),
            status_bar_fg: Rgba8::rgb(0xCCCCCC),
            status_bar_border: Rgba8::rgb(0x2B2B2B),
            quick_input_bg: Rgba8::rgb(0x222222),
            git_modified_fg: Rgba8::rgb(0xE2C08D),
            modern_activity_bar_hover_bg: Rgba8::rgb(0x28292A),
            modern_activity_bar_hover_fg: Rgba8::rgb(0xEDEDED),
            picker_group_border: Rgba8::rgb(0x3C3C3C),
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
            shell_bg: Rgba8::rgb(0x181818),
            connected_tabs_bg: Rgba8::rgb(0x212121),
            tab_divider: Rgba8::rgb(0x383838),
            modern_activity_bar_active_bg: Rgba8::rgb(0x313131),
            card_border: Rgba8::rgb(0x2B2B2B),
            sash_grip_fg: Rgba8::rgba(0xCCCCCC66),
            command_center: CommandCenterTokens::dark_modern(),
            menu: MenuTokens::dark_modern(),
            input: InputTokens::dark_modern(),
            button: ButtonAndToolbarTokens::dark_modern(),
            breadcrumb: BreadcrumbTokens::dark_modern(),
            keybinding_label: KeybindingLabelTokens::dark_modern(),
            widget_surface: WidgetAndSurfaceTokens::dark_modern(),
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
            list_active_selection_fg: Rgba8::rgb(0xFFFFFF),
            list_inactive_selection_bg: Rgba8::rgb(0xE4E6F1),
            list_inactive_selection_fg: Rgba8::rgb(0x3B3B3B),
            list_focus_outline: Rgba8::rgb(0x005FB8),
            list_focus_and_selection_outline: Rgba8::rgb(0x005FB8),
            tree_indent_guides_stroke: Rgba8::rgb(0xA9A9A9),
            list_highlight_fg: Rgba8::rgb(0x0066BF),
            quick_input_focus_highlight_fg: Rgba8::rgb(0xFFFFFF),
            modern_tab_active_fg: Rgba8::rgb(0x3B3B3B),
            modern_tab_hover_bg: Rgba8::rgb(0xF2F2F2),
            modern_tab_hover_fg: Rgba8::rgb(0x3B3B3B),
            connected_tab_active_bg: Rgba8::rgb(0xFFFFFF),
            connected_tab_hover_bg: Rgba8::rgb(0xF2F2F2),
            modern_editor_tab_active_bg: Rgba8::rgb(0xE4E6F1),
            modern_editor_tab_active_fg: Rgba8::rgb(0x3B3B3B),
            modern_editor_tab_hover_bg: Rgba8::rgb(0xF2F2F2),
            modern_editor_tab_hover_fg: Rgba8::rgb(0x3B3B3B),
            list_hover_bg: Rgba8::rgb(0xF2F2F2),
            tab_bar_bg: Rgba8::rgb(0xF8F8F8),
            tab_active_bg: Rgba8::rgb(0xFFFFFF),
            tab_active_fg: Rgba8::rgb(0x3B3B3B),
            tab_active_border_top: Rgba8::rgb(0x005FB8),
            tab_inactive_bg: Rgba8::rgb(0xF8F8F8),
            tab_inactive_fg: Rgba8::rgb(0x616161),
            tab_border: Rgba8::rgb(0xE5E5E5),
            tab_hover_bg: Rgba8::rgb(0xFFFFFF),
            tab_unfocused_hover_bg: Rgba8::rgb(0xF8F8F8),
            tab_hover_fg: Rgba8::rgb(0x3B3B3B),
            tab_hover_border: Rgba8::rgba(0x00000000),
            editor_bg: Rgba8::rgb(0xFFFFFF),
            editor_fg: Rgba8::rgb(0x3B3B3B),
            editor_line_number_fg: Rgba8::rgb(0x6E7681),
            editor_line_number_active_fg: Rgba8::rgb(0x171184),
            editor_line_highlight_bg: Rgba8::rgba(0x00000000),
            editor_line_highlight_border: Rgba8::rgb(0xEEEEEE),
            editor_find_match_highlight_bg: Rgba8::rgba(0xEA5C0033),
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
            panel_input_border: Rgba8::rgb(0xE5E5E5),
            panel_title_active_border: Rgba8::rgb(0x005FB8),
            panel_title_active_fg: Rgba8::rgb(0x3B3B3B),
            panel_title_inactive_fg: Rgba8::rgb(0x3B3B3B),
            status_bar_bg: Rgba8::rgb(0xF8F8F8),
            status_bar_fg: Rgba8::rgb(0x3B3B3B),
            status_bar_border: Rgba8::rgb(0xE5E5E5),
            quick_input_bg: Rgba8::rgb(0xF8F8F8),
            git_modified_fg: Rgba8::rgb(0x895503),
            modern_activity_bar_hover_bg: Rgba8::rgb(0xF2F2F2),
            modern_activity_bar_hover_fg: Rgba8::rgb(0x3B3B3B),
            picker_group_border: Rgba8::rgb(0xE5E5E5),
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
            shell_bg: Rgba8::rgb(0xF8F8F8),
            connected_tabs_bg: Rgba8::rgb(0xEFEFF2),
            tab_divider: Rgba8::rgb(0xCECECE),
            modern_activity_bar_active_bg: Rgba8::rgb(0xD6D6D6),
            card_border: Rgba8::rgb(0xE5E5E5),
            sash_grip_fg: Rgba8::rgba(0x3B3B3B66),
            command_center: CommandCenterTokens::light_modern(),
            menu: MenuTokens::light_modern(),
            input: InputTokens::light_modern(),
            button: ButtonAndToolbarTokens::light_modern(),
            breadcrumb: BreadcrumbTokens::light_modern(),
            keybinding_label: KeybindingLabelTokens::light_modern(),
            widget_surface: WidgetAndSurfaceTokens::light_modern(),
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

/// Applies a single VS Code workbench color key onto `colors` and captures metadata flags.
///
/// Shared by both `ThemeLoader` and runtime `workbench.colorCustomizations` overlays.
pub(crate) fn apply_color_key(
    colors: &mut WorkbenchColors,
    modern: &mut ModernUiInputs,
    explicit: &mut ExplicitSubpaletteFlags,
    sources: &mut FallbackSources,
    key: &str,
    value: Rgba8,
) {
    if subpalettes::apply_subpalette_key(colors, explicit, key, value) {
        if key == "surface.border" {
            modern.surface_border = Some(value);
        }
        return;
    }

    match key {
        "foreground" => modern.base_fg = Some(value),
        "titleBar.activeBackground" => colors.title_bar_bg = value,
        "titleBar.activeForeground" => colors.title_bar_fg = value,
        "titleBar.inactiveForeground" => {
            sources.title_bar_inactive_fg = Some(value);
            explicit.title_bar_inactive_fg = true;
        }
        "titleBar.border" => colors.title_bar_border = value,
        "dropdown.background" => {
            sources.dropdown_bg = Some(value);
            explicit.dropdown_bg = true;
        }
        "dropdown.foreground" => {
            sources.dropdown_fg = Some(value);
            explicit.dropdown_fg = true;
        }
        "activityBar.background" => colors.activity_bar_bg = value,
        "activityBar.foreground" => colors.activity_bar_fg = value,
        "activityBar.inactiveForeground" => colors.activity_bar_inactive_fg = value,
        "activityBar.activeBackground" => modern.activity_bar_active_bg = Some(value),
        "activityBar.activeBorder" => colors.activity_bar_active_border = value,
        "sideBar.background" => colors.side_bar_bg = value,
        "sideBar.foreground" => colors.side_bar_fg = value,
        "sideBar.border" => colors.side_bar_border = value,
        "list.activeSelectionBackground" => colors.list_active_selection_bg = value,
        "list.activeSelectionForeground" => {
            colors.list_active_selection_fg = value;
            sources.list_active_selection_fg = Some(value);
            explicit.list_active_selection_fg = true;
        }
        "list.inactiveSelectionBackground" => colors.list_inactive_selection_bg = value,
        "list.inactiveSelectionForeground" => colors.list_inactive_selection_fg = value,
        "list.focusOutline" => colors.list_focus_outline = value,
        "list.focusAndSelectionOutline" => colors.list_focus_and_selection_outline = value,
        "tree.indentGuidesStroke" => colors.tree_indent_guides_stroke = value,
        "list.highlightForeground" => colors.list_highlight_fg = value,
        "quickInputList.focusHighlightForeground" => colors.quick_input_focus_highlight_fg = value,
        "modernTab.activeForeground" => colors.modern_tab_active_fg = value,
        "modernTab.hoverForeground" => colors.modern_tab_hover_fg = value,
        "modernTab.hoverBackground" => colors.modern_tab_hover_bg = value,
        "modernEditorTab.activeForeground" => colors.modern_editor_tab_active_fg = value,
        "modernEditorTab.hoverForeground" => colors.modern_editor_tab_hover_fg = value,
        "modernEditorTab.activeBackground" => colors.modern_editor_tab_active_bg = value,
        "modernEditorTab.hoverBackground" => colors.modern_editor_tab_hover_bg = value,
        "list.dropBackground" => {
            sources.list_drop_bg = Some(value);
            explicit.list_drop_bg = true;
        }
        "list.hoverBackground" => colors.list_hover_bg = value,
        "widget.border" => {
            sources.widget_border = Some(value);
            explicit.widget_border = true;
        }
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
        "tab.hoverBackground" => {
            colors.tab_hover_bg = value;
            explicit.tab_hover_bg = true;
        }
        "tab.unfocusedHoverBackground" => {
            colors.tab_unfocused_hover_bg = value;
            explicit.tab_unfocused_hover_bg = true;
        }
        "tab.hoverForeground" => {
            colors.tab_hover_fg = value;
            explicit.tab_hover_fg = true;
        }
        "tab.hoverBorder" => {
            colors.tab_hover_border = value;
            explicit.tab_hover_border = true;
        }
        "tab.divider" => {
            modern.tab_divider = Some(value);
            colors.tab_divider = value;
        }
        "editor.background" => colors.editor_bg = value,
        "editor.foreground" => colors.editor_fg = value,
        "editorLineNumber.foreground" => colors.editor_line_number_fg = value,
        "editorLineNumber.activeForeground" => colors.editor_line_number_active_fg = value,
        "editor.lineHighlightBackground" => colors.editor_line_highlight_bg = value,
        "editor.lineHighlightBorder" => colors.editor_line_highlight_border = value,
        "editor.findMatchHighlightBackground" => colors.editor_find_match_highlight_bg = value,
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
        "panelInput.border" => colors.panel_input_border = value,
        "panelTitle.activeBorder" => colors.panel_title_active_border = value,
        "panelTitle.activeForeground" => colors.panel_title_active_fg = value,
        "panelTitle.inactiveForeground" => colors.panel_title_inactive_fg = value,
        "statusBar.background" => colors.status_bar_bg = value,
        "statusBar.foreground" => colors.status_bar_fg = value,
        "statusBar.border" => colors.status_bar_border = value,
        "quickInput.background" => colors.quick_input_bg = value,
        "gitDecoration.modifiedResourceForeground" => colors.git_modified_fg = value,
        "modernActivityBarItem.hoverBackground" => colors.modern_activity_bar_hover_bg = value,
        "modernActivityBarItem.hoverForeground" => colors.modern_activity_bar_hover_fg = value,
        "pickerGroup.border" => colors.picker_group_border = value,
        "quickInput.foreground" => colors.quick_input_fg = value,
        "quickInputList.focusBackground" => colors.quick_input_list_focus_bg = value,
        "quickInputList.focusForeground" => colors.quick_input_list_focus_fg = value,
        "modernUI.shellBackground" => {
            modern.shell_bg = Some(value);
            colors.shell_bg = value;
        }
        "modernActivityBarItem.activeBackground" => {
            modern.modern_activity_bar_active_bg = Some(value);
            colors.modern_activity_bar_active_bg = value;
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
