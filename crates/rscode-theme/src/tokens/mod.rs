//! VS Code workbench and syntax colors, sub-palettes and Modern UI contrast fallbacks.
//!
//! Upstream references (`Code - OSS 1.151.1`, MIT):
//! - `extensions/theme-defaults/themes/{2026-dark,2026-light,dark_modern,light_modern}.json`
//! - `src/vs/{workbench/common/theme,platform/theme/common/colorRegistry}.ts`

mod derive;
mod keys;
mod notifications;
mod symbols;
pub(crate) use keys::apply_color_key;
mod modern;
mod subpalettes;
use crate::Rgba8;
pub use derive::FallbackSources;
pub use notifications::NotificationTokens;
pub(crate) use derive::derive_ui_subpalettes;
pub(crate) use subpalettes::ExplicitSubpaletteFlags;
pub use modern::{ModernUiInputs, derive_modern_ui_tokens};
pub use subpalettes::{
    BreadcrumbTokens, ButtonAndToolbarTokens, CommandCenterTokens, DropdownTokens, InputTokens,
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

/// Workbench, editor, diff, Modern UI and ANSI terminal colors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbenchColors {
    /// Common workbench foreground, also used by uncolored symbols.
    pub foreground: Rgba8,
    /// `textLink.foreground`
    pub text_link_fg: Rgba8,
    /// `list.focusBackground`
    pub list_focus_bg: Rgba8,
    /// `statusBarItem.prominentBackground`
    pub status_bar_prominent_bg: Rgba8,
    /// `statusBarItem.prominentForeground`
    pub status_bar_prominent_fg: Option<Rgba8>,
    /// `statusBarItem.remoteForeground`
    pub status_bar_remote_fg: Rgba8,
    /// `statusBarItem.remoteHoverForeground`
    pub status_bar_remote_hover_fg: Rgba8,
    /// `statusBarItem.remoteBackground`
    pub status_bar_remote_bg: Rgba8,
    /// `statusBarItem.remoteHoverBackground`
    pub status_bar_remote_hover_bg: Rgba8,
    /// `statusBarItem.prominentHoverForeground`
    pub status_bar_prominent_hover_fg: Rgba8,
    /// `statusBarItem.prominentHoverBackground`
    pub status_bar_prominent_hover_bg: Rgba8,
    /// `statusBar.debuggingForeground`
    pub status_bar_debugging_fg: Rgba8,
    /// `statusBar.debuggingBackground`
    pub status_bar_debugging_bg: Rgba8,

    /// `editor.placeholder.foreground` inherits `editorGhostText.foreground`.
    pub editor_placeholder_fg: Option<Rgba8>,
    /// `editorGhostText.foreground` (editorColorRegistry.ts:71).
    pub editor_ghost_text_fg: Rgba8,
    /// `editorOverviewRuler.border`
    pub editor_overview_ruler_border: Rgba8,
    /// `editorWhitespace.foreground`
    pub editor_whitespace_fg: Rgba8,
    /// `editorIndentGuide.background1`
    pub editor_indent_guide: Option<Rgba8>,
    /// `editorInfo.foreground`
    pub editor_info_fg: Rgba8,
    /// Notification overrides and inherited colors.
    pub notifications: NotificationTokens,
    /// `settings.headerForeground`
    pub settings_header_fg: Rgba8,
    /// `settings.modifiedItemIndicator`
    pub settings_modified: Rgba8,
    /// `disabledForeground`
    pub disabled_fg: Rgba8,
    /// `icon.foreground`
    pub icon_fg: Rgba8,
    /// `editorLightBulb.foreground`
    pub light_bulb_fg: Rgba8,
    /// `editor.rangeHighlightBackground`
    pub range_highlight_bg: Rgba8,
    /// `quickInputTitle.background`
    pub quick_input_title_bg: Rgba8,
    /// `quickInputList.focusIconForeground` inherits the active list selection icon.
    pub quick_input_focus_icon_fg: Option<Rgba8>,
    /// `list.activeSelectionIconForeground`
    pub list_active_icon_fg: Option<Rgba8>,
    /// `widget.border` is independent of `editorWidget.border`.
    pub widget_border: Rgba8,
    /// Generic dropdown colors and Settings overrides.
    pub dropdown: DropdownTokens,
    symbols: symbols::SymbolColors,
    /// `titleBar.activeBackground`
    pub title_bar_bg: Rgba8,
    /// `titleBar.activeForeground`
    pub title_bar_fg: Rgba8,
    /// `titleBar.border`
    pub title_bar_border: Rgba8,
    /// Resolved custom window frame colors. None leaves the platform frame unchanged.
    pub window_active_border: Option<Rgba8>,
    /// Inactive custom window frame.
    pub window_inactive_border: Option<Rgba8>,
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
    /// `activeContrastBorder` for selected rows which no longer own focus.
    pub active_contrast_border: Rgba8,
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
    /// `editorBracketHighlight.foreground1..6` (editorColorRegistry.ts).
    pub editor_bracket_fg: [Rgba8; 6],
    /// `editor.wordHighlightBackground` (highlightDecorations.ts).
    pub editor_word_highlight_bg: Rgba8,
    /// `terminal.background` overrides the host surface when explicitly set.
    pub terminal_bg: Option<Rgba8>,
    /// `terminal.initialHintForeground` (terminalColorRegistry.ts).
    pub terminal_initial_hint_fg: Rgba8,
    /// `terminalCommandDecoration.defaultBackground`.
    pub terminal_decoration_bg: Rgba8,
    /// `editor.selectionBackground`
    pub editor_selection_bg: Rgba8,
    editor_selection_highlight_bg: Option<Rgba8>,
    minimap_selection_occurrence_highlight: Option<Rgba8>,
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
    /// `statusBarItem.hoverForeground` (falls back to `statusBar.foreground`).
    pub status_bar_item_hover_fg: Rgba8,
    /// `statusBarItem.activeBackground`
    pub status_bar_item_active_bg: Rgba8,
    /// `statusBarItem.hoverBackground`
    pub status_bar_item_hover_bg: Rgba8,
    /// `statusBar.border`
    pub status_bar_border: Rgba8,
    /// `quickInput.background`
    pub quick_input_bg: Rgba8,
    /// `gitDecoration.modifiedResourceForeground`
    pub git_modified_fg: Rgba8,
    /// Debugger breakpoint glyph.
    pub debug_breakpoint_fg: Rgba8,
    /// Current stack frame marker.
    pub debug_stack_frame_fg: Rgba8,
    /// Current stack frame line highlight.
    pub debug_stack_frame_bg: Rgba8,
    /// Run and continue actions.
    pub debug_start_fg: Rgba8,
    /// Git untracked resource decoration.
    pub git_untracked_fg: Rgba8,
    /// Git added resource decoration.
    pub git_added_fg: Rgba8,
    /// Git deleted resource decoration.
    pub git_deleted_fg: Rgba8,
    /// Git renamed resource decoration.
    pub git_renamed_fg: Rgba8,
    /// Git conflicting resource decoration.
    pub git_conflicting_fg: Rgba8,
    /// SCM graph lanes and local, remote and base references.
    pub scm_graph: [Rgba8; 8],
    /// `modernActivityBarItem.hoverBackground`
    pub modern_activity_bar_hover_bg: Rgba8,
    /// `modernActivityBarItem.hoverForeground`
    pub modern_activity_bar_hover_fg: Rgba8,
    /// `pickerGroup.foreground`
    pub picker_group_fg: Rgba8,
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
            // Registry defaults from baseColors.ts, editorColors.ts, quickpickColors.ts and inputColors.ts.
            foreground: Rgba8::rgb(0xCCCCCC),
            disabled_fg: Rgba8::rgba(0xCCCCCC80),
            icon_fg: Rgba8::rgb(0xC5C5C5),
            light_bulb_fg: Rgba8::rgb(0xFFCC00),
            range_highlight_bg: Rgba8::rgba(0xFFFFFF0B),
            quick_input_title_bg: Rgba8::rgba(0xFFFFFF1B),
            quick_input_focus_icon_fg: None,
            list_active_icon_fg: None,
            text_link_fg: Rgba8::rgb(0x3794FF),
            list_focus_bg: Rgba8::rgba(0),
            status_bar_prominent_bg: Rgba8::rgba(0x00000080),
            status_bar_prominent_fg: None,
            editor_placeholder_fg: None,
            editor_ghost_text_fg: Rgba8::rgba(0xFFFFFF56),
            editor_overview_ruler_border: Rgba8::rgba(0x7F7F7F4D),
            editor_whitespace_fg: Rgba8::rgba(0xE3E4E229),
            editor_indent_guide: None,
            editor_info_fg: Rgba8::rgb(0x59A4F9),
            // settingsEditorColorRegistry.ts:12–18
            settings_header_fg: Rgba8::rgb(0xE7E7E7),
            settings_modified: Rgba8::rgb(0x0C7D9D),
            notifications: NotificationTokens::EMPTY,
            widget_border: Rgba8::rgba(0),
            symbols: symbols::SymbolColors::new(true),
            dropdown: DropdownTokens::new(Rgba8::rgb(0x3C3C3C), Rgba8::rgb(0xF0F0F0), None),
            title_bar_bg: Rgba8::rgb(0x181818),
            title_bar_fg: Rgba8::rgb(0xCCCCCC),
            title_bar_border: Rgba8::rgb(0x2B2B2B),
            window_active_border: None,
            window_inactive_border: None,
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
            active_contrast_border: Rgba8::rgba(0),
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
            editor_bracket_fg: [Rgba8::rgb(0xFFD700), Rgba8::rgb(0xDA70D6), Rgba8::rgb(0x179FFF), Rgba8::rgba(0), Rgba8::rgba(0), Rgba8::rgba(0)],
            editor_word_highlight_bg: Rgba8::rgba(0x575757B8),
            terminal_bg: None,
            terminal_initial_hint_fg: Rgba8::rgba(0xFFFFFF56),
            terminal_decoration_bg: Rgba8::rgba(0xFFFFFF40),
            editor_selection_bg: Rgba8::rgba(0x264F78CC),
            editor_selection_highlight_bg: None,
            minimap_selection_occurrence_highlight: None,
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
            status_bar_item_hover_fg: Rgba8::rgb(0xFFFFFF),
            status_bar_item_active_bg: Rgba8::rgba(0xFFFFFF2E),
            status_bar_item_hover_bg: Rgba8::rgba(0xFFFFFF1F),
            status_bar_remote_fg: Rgba8::rgb(0xCCCCCC),
            status_bar_remote_hover_fg: Rgba8::rgb(0xFFFFFF),
            status_bar_remote_bg: Rgba8::rgba(0x00000000),
            status_bar_remote_hover_bg: Rgba8::rgba(0x00000000),
            status_bar_prominent_hover_fg: Rgba8::rgb(0xFFFFFF),
            status_bar_prominent_hover_bg: Rgba8::rgba(0x00000080),
            status_bar_debugging_fg: Rgba8::rgb(0xCCCCCC),
            status_bar_debugging_bg: Rgba8::rgb(0xCC6633),
            status_bar_border: Rgba8::rgb(0x2B2B2B),
            quick_input_bg: Rgba8::rgb(0x222222),
            git_modified_fg: Rgba8::rgb(0xE2C08D),
            debug_breakpoint_fg: Rgba8::rgb(0xE51400),
            debug_stack_frame_fg: Rgba8::rgb(0xFFCC00),
            debug_stack_frame_bg: Rgba8::rgba(0xE6C0002E),
            debug_start_fg: Rgba8::rgb(0x89D185),
            git_untracked_fg: Rgba8::rgb(0x73C991),
            git_added_fg: Rgba8::rgb(0x81B88B),
            git_deleted_fg: Rgba8::rgb(0xC74E39),
            git_renamed_fg: Rgba8::rgb(0x73C991),
            git_conflicting_fg: Rgba8::rgb(0xE4676B),
            scm_graph: [
                Rgba8::rgb(0xFFB000),
                Rgba8::rgb(0xDC267F),
                Rgba8::rgb(0x994F00),
                Rgba8::rgb(0x40B0A6),
                Rgba8::rgb(0xB66DFF),
                Rgba8::rgb(0x3794FF),
                Rgba8::rgb(0xB180D7),
                Rgba8::rgb(0xEA5C00),
            ],
            modern_activity_bar_hover_bg: Rgba8::rgb(0x28292A),
            modern_activity_bar_hover_fg: Rgba8::rgb(0xEDEDED),
            picker_group_fg: Rgba8::rgb(0x3794FF),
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
            // Registry defaults from baseColors.ts, editorColors.ts, quickpickColors.ts and inputColors.ts.
            foreground: Rgba8::rgb(0x616161),
            disabled_fg: Rgba8::rgba(0x61616180),
            icon_fg: Rgba8::rgb(0x424242),
            light_bulb_fg: Rgba8::rgb(0xDDB100),
            range_highlight_bg: Rgba8::rgba(0xFDFF0033),
            quick_input_title_bg: Rgba8::rgba(0x0000000F),
            quick_input_focus_icon_fg: None,
            list_active_icon_fg: None,
            text_link_fg: Rgba8::rgb(0x006AB1),
            list_focus_bg: Rgba8::rgba(0),
            status_bar_prominent_bg: Rgba8::rgba(0x00000080),
            status_bar_prominent_fg: None,
            editor_placeholder_fg: None,
            editor_ghost_text_fg: Rgba8::rgba(0x00000077),
            editor_overview_ruler_border: Rgba8::rgba(0x7F7F7F4D),
            editor_whitespace_fg: Rgba8::rgba(0x33333333),
            editor_indent_guide: None,
            editor_info_fg: Rgba8::rgb(0x0063D3),
            // settingsEditorColorRegistry.ts:12–18
            settings_header_fg: Rgba8::rgb(0x444444),
            settings_modified: Rgba8::rgb(0x66AFE0),
            notifications: NotificationTokens::EMPTY,
            widget_border: Rgba8::rgba(0),
            symbols: symbols::SymbolColors::new(false),
            dropdown: DropdownTokens::new(Rgba8::rgb(0xFFFFFF), Rgba8::rgb(0x616161), Some(Rgba8::rgb(0xCECECE))),
            title_bar_bg: Rgba8::rgb(0xF8F8F8),
            title_bar_fg: Rgba8::rgb(0x1E1E1E),
            title_bar_border: Rgba8::rgb(0xE5E5E5),
            window_active_border: None,
            window_inactive_border: None,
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
            active_contrast_border: Rgba8::rgba(0),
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
            editor_bracket_fg: [Rgba8::rgb(0x0431FA), Rgba8::rgb(0x319331), Rgba8::rgb(0x7B3814), Rgba8::rgba(0), Rgba8::rgba(0), Rgba8::rgba(0)],
            editor_word_highlight_bg: Rgba8::rgba(0x57575740),
            terminal_bg: None,
            terminal_initial_hint_fg: Rgba8::rgba(0x00000077),
            terminal_decoration_bg: Rgba8::rgba(0x00000040),
            editor_selection_bg: Rgba8::rgba(0xADD6FFCC),
            editor_selection_highlight_bg: None,
            minimap_selection_occurrence_highlight: None,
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
            status_bar_item_hover_fg: Rgba8::rgb(0x000000),
            status_bar_item_active_bg: Rgba8::rgba(0xFFFFFF2E),
            status_bar_item_hover_bg: Rgba8::rgba(0x0000001F),
            status_bar_remote_fg: Rgba8::rgb(0x3B3B3B),
            status_bar_remote_hover_fg: Rgba8::rgb(0x000000),
            status_bar_remote_bg: Rgba8::rgba(0x00000000),
            status_bar_remote_hover_bg: Rgba8::rgba(0x00000000),
            status_bar_prominent_hover_fg: Rgba8::rgb(0x000000),
            status_bar_prominent_hover_bg: Rgba8::rgba(0x00000080),
            status_bar_debugging_fg: Rgba8::rgb(0x3B3B3B),
            status_bar_debugging_bg: Rgba8::rgb(0xCC6633),
            status_bar_border: Rgba8::rgb(0xE5E5E5),
            quick_input_bg: Rgba8::rgb(0xF8F8F8),
            git_modified_fg: Rgba8::rgb(0x895503),
            debug_breakpoint_fg: Rgba8::rgb(0xE51400),
            debug_stack_frame_fg: Rgba8::rgb(0xFFCC00),
            debug_stack_frame_bg: Rgba8::rgba(0xE6C0002E),
            debug_start_fg: Rgba8::rgb(0x388A34),
            git_untracked_fg: Rgba8::rgb(0x007100),
            git_added_fg: Rgba8::rgb(0x587C0C),
            git_deleted_fg: Rgba8::rgb(0xAD0707),
            git_renamed_fg: Rgba8::rgb(0x007100),
            git_conflicting_fg: Rgba8::rgb(0xAD0707),
            scm_graph: [
                Rgba8::rgb(0xFFB000),
                Rgba8::rgb(0xDC267F),
                Rgba8::rgb(0x994F00),
                Rgba8::rgb(0x40B0A6),
                Rgba8::rgb(0xB66DFF),
                Rgba8::rgb(0x1A85FF),
                Rgba8::rgb(0x652D90),
                Rgba8::rgb(0xEA5C00),
            ],
            modern_activity_bar_hover_bg: Rgba8::rgb(0xF2F2F2),
            modern_activity_bar_hover_fg: Rgba8::rgb(0x3B3B3B),
            picker_group_fg: Rgba8::rgb(0x0066BF),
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
