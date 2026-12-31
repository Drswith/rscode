use super::{ExplicitSubpaletteFlags, FallbackSources, ModernUiInputs, Rgba8, WorkbenchColors, subpalettes};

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
        "foreground" => {
            modern.base_fg = Some(value);
            colors.foreground = value;
        }
        "textLink.foreground" => colors.text_link_fg = value,
        "list.focusBackground" => colors.list_focus_bg = value,
        "statusBarItem.prominentBackground" => colors.status_bar_prominent_bg = value,
        "statusBarItem.prominentForeground" => colors.status_bar_prominent_fg = Some(value),
        "statusBarItem.remoteForeground" => colors.status_bar_remote_fg = value,
        "statusBarItem.remoteHoverForeground" => colors.status_bar_remote_hover_fg = value,
        "statusBarItem.remoteBackground" => colors.status_bar_remote_bg = value,
        "statusBarItem.remoteHoverBackground" => colors.status_bar_remote_hover_bg = value,
        "statusBarItem.prominentHoverForeground" => colors.status_bar_prominent_hover_fg = value,
        "statusBarItem.prominentHoverBackground" => colors.status_bar_prominent_hover_bg = value,
        "statusBar.debuggingForeground" => colors.status_bar_debugging_fg = value,
        "statusBar.debuggingBackground" => colors.status_bar_debugging_bg = value,

        "editor.placeholder.foreground" => colors.editor_placeholder_fg = Some(value),
        "editorGhostText.foreground" => colors.editor_ghost_text_fg = value,
        "editorOverviewRuler.border" => colors.editor_overview_ruler_border = value,
        "editorWhitespace.foreground" => colors.editor_whitespace_fg = value,
        "editorIndentGuide.background1" => colors.editor_indent_guide = Some(value),
        "editorInfo.foreground" => colors.editor_info_fg = value,
        "notifications.background" => colors.notifications.bg = Some(value),
        "notifications.foreground" => colors.notifications.fg = Some(value),
        "notifications.border" => colors.notifications.border = Some(value),
        "notificationCenter.border" => colors.notifications.center_border = Some(value),
        "notificationToast.border" => colors.notifications.toast_border = Some(value),
        "notificationCenterHeader.background" => colors.notifications.header_bg = Some(value),
        "notificationCenterHeader.foreground" => colors.notifications.header_fg = Some(value),
        "notificationLink.foreground" => colors.notifications.link_fg = Some(value),
        "notificationsInfoIcon.foreground" => colors.notifications.info = Some(value),
        "notificationsWarningIcon.foreground" => colors.notifications.warning = Some(value),
        "notificationsErrorIcon.foreground" => colors.notifications.error = Some(value),
        "settings.headerForeground" => colors.settings_header_fg = value,
        "settings.modifiedItemIndicator" => colors.settings_modified = value,
        "checkbox.background" => colors.dropdown.checkbox_bg = Some(value),
        "checkbox.foreground" => colors.dropdown.checkbox_fg = Some(value),
        "checkbox.border" => colors.dropdown.checkbox_border = Some(value),
        "settings.checkboxBackground" => colors.dropdown.settings_checkbox_bg = Some(value),
        "settings.checkboxForeground" => colors.dropdown.settings_checkbox_fg = Some(value),
        "settings.checkboxBorder" => colors.dropdown.settings_checkbox_border = Some(value),
        "disabledForeground" => colors.disabled_fg = value,
        "icon.foreground" => colors.icon_fg = value,
        "editorLightBulb.foreground" => colors.light_bulb_fg = value,
        "editor.rangeHighlightBackground" => colors.range_highlight_bg = value,
        "quickInputTitle.background" => colors.quick_input_title_bg = value,
        "quickInputList.focusIconForeground" => colors.quick_input_focus_icon_fg = Some(value),
        "list.activeSelectionIconForeground" => colors.list_active_icon_fg = Some(value),
        "dropdown.border" => colors.dropdown.border = Some(value),
        "dropdown.listBackground" => colors.dropdown.list_background = Some(value),
        "settings.dropdownBackground" => colors.dropdown.settings_background = Some(value),
        "settings.dropdownForeground" => colors.dropdown.settings_foreground = Some(value),
        "settings.dropdownBorder" => colors.dropdown.settings_border = Some(value),
        "settings.dropdownListBorder" => colors.dropdown.settings_list_border = Some(value),
        k if k.starts_with("symbolIcon.") => colors.symbols.set(k, value),
        "titleBar.activeBackground" => colors.title_bar_bg = value,
        "titleBar.activeForeground" => colors.title_bar_fg = value,
        "titleBar.inactiveForeground" => {
            sources.title_bar_inactive_fg = Some(value);
            explicit.title_bar_inactive_fg = true;
        }
        "titleBar.border" => colors.title_bar_border = value,
        "dropdown.background" => {
            colors.dropdown.background = value;
            sources.dropdown_bg = Some(value);
            explicit.dropdown_bg = true;
        }
        "dropdown.foreground" => {
            colors.dropdown.foreground = value;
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
        "activeContrastBorder" => colors.active_contrast_border = value,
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
            colors.widget_border = value;
            sources.widget_border = Some(value);
            explicit.widget_border = true;
        }
        "editorGroupHeader.tabsBackground" => colors.tab_bar_bg = value,
        "editorGroupHeader.connectedTabsBackground" => {
            modern.connected_tabs_bg = Some(value);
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
        "editorBracketHighlight.foreground1" => colors.editor_bracket_fg[0] = value,
        "editorBracketHighlight.foreground2" => colors.editor_bracket_fg[1] = value,
        "editorBracketHighlight.foreground3" => colors.editor_bracket_fg[2] = value,
        "editorBracketHighlight.foreground4" => colors.editor_bracket_fg[3] = value,
        "editorBracketHighlight.foreground5" => colors.editor_bracket_fg[4] = value,
        "editorBracketHighlight.foreground6" => colors.editor_bracket_fg[5] = value,
        "editor.wordHighlightBackground" => colors.editor_word_highlight_bg = value,
        "terminalCommandDecoration.defaultBackground" => colors.terminal_decoration_bg = value,
        "terminal.background" => colors.terminal_bg = Some(value),
        "terminal.initialHintForeground" => colors.terminal_initial_hint_fg = value,
        "editor.selectionBackground" => colors.editor_selection_bg = value,
        "editor.selectionHighlightBackground" => colors.editor_selection_highlight_bg = Some(value),
        "minimap.selectionOccurrenceHighlight" => colors.minimap_selection_occurrence_highlight = Some(value),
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
        "statusBarItem.activeBackground" => colors.status_bar_item_active_bg = value,
        "statusBarItem.hoverBackground" => colors.status_bar_item_hover_bg = value,
        "statusBarItem.hoverForeground" => colors.status_bar_item_hover_fg = value,
        "statusBar.border" => colors.status_bar_border = value,
        "quickInput.background" => colors.quick_input_bg = value,
        "debugIcon.breakpointForeground" => colors.debug_breakpoint_fg = value,
        "debugIcon.stackFrameArrowForeground" => colors.debug_stack_frame_fg = value,
        "editor.stackFrameHighlightBackground" => colors.debug_stack_frame_bg = value,
        "debugIcon.startForeground" => colors.debug_start_fg = value,
        "gitDecoration.modifiedResourceForeground" => colors.git_modified_fg = value,
        "gitDecoration.untrackedResourceForeground" => colors.git_untracked_fg = value,
        "gitDecoration.addedResourceForeground" => colors.git_added_fg = value,
        "gitDecoration.deletedResourceForeground" => colors.git_deleted_fg = value,
        "gitDecoration.renamedResourceForeground" => colors.git_renamed_fg = value,
        "gitDecoration.conflictingResourceForeground" => colors.git_conflicting_fg = value,
        "scmGraph.foreground1" => colors.scm_graph[0] = value,
        "scmGraph.foreground2" => colors.scm_graph[1] = value,
        "scmGraph.foreground3" => colors.scm_graph[2] = value,
        "scmGraph.foreground4" => colors.scm_graph[3] = value,
        "scmGraph.foreground5" => colors.scm_graph[4] = value,
        "scmGraph.historyItemRefColor" => colors.scm_graph[5] = value,
        "scmGraph.historyItemRemoteRefColor" => colors.scm_graph[6] = value,
        "scmGraph.historyItemBaseRefColor" => colors.scm_graph[7] = value,
        "modernActivityBarItem.hoverBackground" => colors.modern_activity_bar_hover_bg = value,
        "modernActivityBarItem.hoverForeground" => colors.modern_activity_bar_hover_fg = value,
        "pickerGroup.foreground" => colors.picker_group_fg = value,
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

impl WorkbenchColors {
    /// `editor.selectionHighlightBackground`, with editorColors.ts's lessProminent fallback.
    #[must_use]
    pub fn editor_selection_highlight_bg(&self) -> Rgba8 {
        self.editor_selection_highlight_bg.unwrap_or_else(|| {
            // colorUtils.ts and base/common/color.ts round luminance to 4 places and HSLA to 3.
            let luminance = |c: Rgba8| (c.relative_luminance() * 10000.0).round();
            let round = |v: f32| (v * 1000.0).round() / 1000.0;
            let selection = self.editor_selection_bg;
            let from = luminance(selection);
            let to = luminance(self.editor_bg);
            let factor = 0.3 * (to - from) / from.max(to).max(1.0);
            let (h, s, l) = selection.to_hsl();
            let alpha = round(round(selection.alpha_f32()) * 0.6);
            let lightness = round(round(l) * (1.0 + factor));
            Rgba8::from_hsl(h.round(), round(s), lightness, (alpha * 255.0).round() as u8)
        })
    }

    /// minimapColors.ts inherits the editor token unless the minimap has an explicit override.
    #[must_use]
    pub fn minimap_selection_occurrence_highlight(&self) -> Rgba8 {
        self.minimap_selection_occurrence_highlight
            .unwrap_or_else(|| self.editor_selection_highlight_bg())
    }

    // colorizedBracketPairsDecorationProvider.ts skips transparent entries before cycling.
    /// Resolve a zero-based bracket nesting level, falling back to syntax if all are transparent.
    #[must_use]
    pub fn bracket_foreground(&self, level: usize) -> Option<Rgba8> {
        let mut visible = self.editor_bracket_fg.iter().copied().filter(|c| c.a != 0);
        visible.nth(level.checked_rem(visible.clone().count())?)
    }
}

#[cfg(test)]
mod tests {
    use crate::{Rgba8, ThemePackage};

    #[test]
    fn editor_and_terminal_colors_follow_the_theme_and_overrides() {
        let dark = ThemePackage::dark_2026();
        let light = ThemePackage::light_2026();
        assert_eq!(dark.colors.minimap_selection_occurrence_highlight(), Rgba8::rgba(0x27678260));
        assert_eq!(light.colors.minimap_selection_occurrence_highlight(), Rgba8::rgba(0x0069CC15));
        assert_eq!(dark.colors.editor_word_highlight_bg, Rgba8::rgba(0x27678250));
        assert_eq!(light.colors.editor_word_highlight_bg, Rgba8::rgba(0x0069CC26));
        assert_eq!(dark.colors.terminal_initial_hint_fg, Rgba8::rgba(0xFFFFFF56));
        assert_eq!(light.colors.terminal_initial_hint_fg, Rgba8::rgba(0x00000077));
        assert_eq!(dark.colors.bracket_foreground(3), Some(Rgba8::rgb(0xFFD700)));
        assert_eq!(light.colors.bracket_foreground(1), Some(Rgba8::rgb(0x319331)));
        let custom = dark.with_color_customizations(&serde_json::json!({
            "editorBracketHighlight.foreground2": "#0000",
            "editorBracketHighlight.foreground6": "#123456",
            "editor.wordHighlightBackground": "#34567890",
            "terminalCommandDecoration.defaultBackground": "#1234",
            "terminal.background": "#abcdef",
            "terminal.initialHintForeground": "#1234"
        }));
        assert_eq!(custom.colors.bracket_foreground(5), Some(Rgba8::rgb(0x123456)));
        assert_eq!(custom.colors.editor_word_highlight_bg, Rgba8::rgba(0x34567890));
        assert_eq!(custom.colors.terminal_bg, Some(Rgba8::rgb(0xabcdef)));
        assert_eq!(custom.colors.terminal_initial_hint_fg, Rgba8::rgba(0x11223344));
        assert_eq!(custom.colors.terminal_decoration_bg, custom.colors.terminal_initial_hint_fg);
        let mut colors = custom.colors;
        colors.editor_bracket_fg.fill(Rgba8::rgba(0));
        assert_eq!(colors.bracket_foreground(0), None);
    }
}
