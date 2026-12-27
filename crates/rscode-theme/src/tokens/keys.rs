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
