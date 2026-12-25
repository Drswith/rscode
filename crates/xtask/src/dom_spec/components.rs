//! Canonical 33-component DOM metrics definitions for Vanilla VS Code `1.151.1` (`MIT`).

use std::collections::BTreeMap;

use super::{ComponentMetrics, CssProbe, DomMetricsSpec, GlobalTokens, ModeMetrics, ModeMetricsMap};

#[allow(clippy::too_many_arguments)]
fn metrics(
    height_px: Option<f32>,
    width_px: Option<f32>,
    min_width_px: Option<f32>,
    max_width_px: Option<f32>,
    padding_x_px: f32,
    padding_y_px: f32,
    gap_px: f32,
    corner_radius_px: f32,
    border_px: f32,
    font_size_px: Option<f32>,
) -> ModeMetrics {
    ModeMetrics {
        height_px,
        width_px,
        min_width_px,
        max_width_px,
        padding_x_px,
        padding_y_px,
        gap_px,
        corner_radius_px,
        border_px,
        font_size_px,
    }
}

fn same(m: ModeMetrics) -> ModeMetricsMap {
    ModeMetricsMap {
        modern_default: m.clone(),
        modern_compact: m.clone(),
        classic: m,
    }
}

fn tok<const N: usize>(pairs: [(&str, &str); N]) -> BTreeMap<String, String> {
    pairs
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

fn probe(name: &str, needle: &str) -> CssProbe {
    CssProbe {
        name: name.to_owned(),
        needle: needle.to_owned(),
        matched: true,
    }
}

fn add(
    c: &mut BTreeMap<String, ComponentMetrics>,
    key: &str,
    selector: &str,
    modes: ModeMetricsMap,
    color_tokens: BTreeMap<String, String>,
) {
    c.insert(
        key.to_owned(),
        ComponentMetrics {
            selector: selector.to_owned(),
            modes,
            color_tokens,
        },
    );
}

/// Builds the canonical deterministic VS Code `1.151.1` DOM metrics contract.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn build_canonical_spec() -> DomMetricsSpec {
    let mut c = BTreeMap::new();

    add(&mut c, "title_bar", ".part.titlebar .titlebar-container", ModeMetricsMap {
        modern_default: metrics(Some(32.0), None, None, None, 8.0, 0.0, 8.0, 0.0, 0.0, Some(12.0)),
        modern_compact: metrics(Some(32.0), None, None, None, 8.0, 0.0, 8.0, 0.0, 0.0, Some(12.0)),
        classic: metrics(Some(32.0), None, None, None, 8.0, 0.0, 8.0, 0.0, 1.0, Some(12.0)),
    }, tok([("bg", "--vscode-titleBar-activeBackground"), ("fg", "--vscode-titleBar-activeForeground"), ("border", "--vscode-titleBar-border")]));

    add(&mut c, "command_center", ".command-center-center .action-item.command-center-quick-pick",
        same(metrics(Some(22.0), None, Some(180.0), Some(600.0), 8.0, 0.0, 6.0, 6.0, 1.0, Some(12.0))),
        tok([("bg", "--vscode-commandCenter-background"), ("fg", "--vscode-commandCenter-foreground"), ("border", "--vscode-commandCenter-border"), ("hover_bg", "--vscode-commandCenter-activeBackground")]));

    add(&mut c, "layout_controls", ".part.titlebar .action-label.codicon",
        same(metrics(Some(22.0), Some(22.0), None, None, 0.0, 0.0, 4.0, 4.0, 0.0, Some(14.0))),
        tok([("fg", "--vscode-titleBar-activeForeground"), ("hover_bg", "--vscode-toolbar-hoverBackground")]));

    add(&mut c, "menu_bar_classic", ".part.titlebar .menubar>.menubar-menu-button",
        same(metrics(Some(22.0), None, None, None, 8.0, 0.0, 0.0, 4.0, 0.0, Some(13.0))),
        tok([("fg", "--vscode-titleBar-activeForeground"), ("hover_bg", "--vscode-menubar-selectionBackground"), ("hover_fg", "--vscode-menubar-selectionForeground")]));

    add(&mut c, "menu_bar_compact", ".part.titlebar .menubar.compact>.menubar-menu-button",
        same(metrics(Some(22.0), Some(22.0), None, None, 0.0, 0.0, 0.0, 4.0, 0.0, Some(14.0))),
        tok([("fg", "--vscode-titleBar-activeForeground"), ("hover_bg", "--vscode-menubar-selectionBackground")]));

    add(&mut c, "floating_menu", ".monaco-menu",
        same(metrics(None, None, Some(180.0), Some(420.0), 4.0, 4.0, 0.0, 6.0, 1.0, Some(13.0))),
        tok([("bg", "--vscode-menu-background"), ("fg", "--vscode-menu-foreground"), ("border", "--vscode-menu-border"), ("shadow", "--vscode-widget-shadow")]));

    add(&mut c, "floating_menu_row", ".monaco-menu .monaco-action-bar.vertical .action-item",
        same(metrics(Some(26.0), None, Some(172.0), None, 6.0, 0.0, 4.0, 4.0, 0.0, Some(13.0))),
        tok([("fg", "--vscode-menu-foreground"), ("hover_bg", "--vscode-menu-selectionBackground"), ("hover_fg", "--vscode-menu-selectionForeground")]));

    add(&mut c, "floating_menu_check_gutter", ".monaco-menu .menu-item-check",
        same(metrics(Some(26.0), Some(20.0), Some(20.0), Some(20.0), 0.0, 0.0, 0.0, 0.0, 0.0, Some(14.0))),
        tok([("fg", "--vscode-menu-foreground"), ("hover_fg", "--vscode-menu-selectionForeground")]));

    add(&mut c, "floating_menu_separator", ".monaco-menu .action-label.separator",
        same(metrics(Some(1.0), None, None, None, 8.0, 4.0, 0.0, 0.0, 0.0, None)),
        tok([("bg", "--vscode-menu-separatorBackground")]));

    add(&mut c, "activity_bar", ".part.activitybar", ModeMetricsMap {
        modern_default: metrics(None, Some(48.0), Some(36.0), Some(48.0), 0.0, 4.0, 4.0, 8.0, 1.0, Some(12.0)),
        modern_compact: metrics(None, Some(48.0), Some(36.0), Some(48.0), 0.0, 4.0, 0.0, 0.0, 0.0, Some(12.0)),
        classic: metrics(None, Some(48.0), Some(48.0), Some(48.0), 0.0, 0.0, 0.0, 0.0, 1.0, Some(12.0)),
    }, tok([("bg", "--vscode-activityBar-background"), ("fg", "--vscode-activityBar-foreground"), ("inactive_fg", "--vscode-activityBar-inactiveForeground"), ("border", "--vscode-activityBar-border")]));

    add(&mut c, "activity_bar_item", ".part.activitybar .composite-bar .action-item", ModeMetricsMap {
        modern_default: metrics(Some(36.0), Some(36.0), Some(36.0), Some(36.0), 0.0, 0.0, 0.0, 6.0, 0.0, Some(20.0)),
        modern_compact: metrics(Some(36.0), Some(36.0), Some(36.0), Some(36.0), 0.0, 0.0, 0.0, 6.0, 0.0, Some(20.0)),
        classic: metrics(Some(48.0), Some(48.0), Some(48.0), Some(48.0), 0.0, 0.0, 0.0, 0.0, 0.0, Some(22.0)),
    }, tok([("fg", "--vscode-activityBar-foreground"), ("inactive_fg", "--vscode-activityBar-inactiveForeground"), ("active_border", "--vscode-activityBar-activeBorder"), ("active_bg", "--vscode-modernActivityBarItem-activeBackground"), ("hover_bg", "--vscode-toolbar-hoverBackground")]));

    add(&mut c, "explorer_tree_row", ".explorer-folders-view .monaco-list-row",
        same(metrics(Some(22.0), None, None, None, 8.0, 0.0, 4.0, 4.0, 0.0, Some(13.0))),
        tok([("fg", "--vscode-sideBar-foreground"), ("hover_bg", "--vscode-list-hoverBackground"), ("active_bg", "--vscode-list-activeSelectionBackground")]));

    add(&mut c, "pane_header", ".monaco-pane-view .pane>.pane-header", ModeMetricsMap {
        modern_default: metrics(Some(22.0), None, None, None, 8.0, 0.0, 4.0, 0.0, 0.0, Some(11.0)),
        modern_compact: metrics(Some(22.0), None, None, None, 8.0, 0.0, 4.0, 0.0, 0.0, Some(11.0)),
        classic: metrics(Some(22.0), None, None, None, 8.0, 0.0, 4.0, 0.0, 1.0, Some(11.0)),
    }, tok([("bg", "--vscode-sideBarSectionHeader-background"), ("fg", "--vscode-sideBarSectionHeader-foreground"), ("border", "--vscode-sideBarSectionHeader-border")]));

    add(&mut c, "editor_group_header", ".tabs-and-actions-container", ModeMetricsMap {
        modern_default: metrics(Some(35.0), None, None, None, 4.0, 0.0, 2.0, 0.0, 1.0, Some(13.0)),
        modern_compact: metrics(Some(35.0), None, None, None, 4.0, 0.0, 2.0, 0.0, 1.0, Some(13.0)),
        classic: metrics(Some(35.0), None, None, None, 0.0, 0.0, 0.0, 0.0, 1.0, Some(13.0)),
    }, tok([("bg", "--vscode-editorGroupHeader-tabsBackground"), ("connected_bg", "--vscode-editorGroupHeader-connectedTabsBackground"), ("border", "--vscode-tab-border")]));

    add(&mut c, "editor_tab_connected", ".modern-ui-connected-editor-tabs .tabs-container>.tab",
        same(metrics(Some(24.0), None, Some(64.0), Some(240.0), 10.0, 0.0, 6.0, 4.0, 1.0, Some(13.0))),
        tok([("active_bg", "--vscode-tab-activeBackground"), ("active_fg", "--vscode-tab-activeForeground"), ("inactive_fg", "--vscode-tab-inactiveForeground"), ("border", "--vscode-tab-border")]));

    add(&mut c, "editor_tab_pill", ".modern-ui-tabs .tabs-container>.tab.active",
        same(metrics(Some(24.0), None, Some(64.0), Some(240.0), 10.0, 0.0, 6.0, 6.0, 1.0, Some(13.0))),
        tok([("active_bg", "--vscode-tab-activeBackground"), ("active_fg", "--vscode-tab-activeForeground"), ("inactive_fg", "--vscode-tab-inactiveForeground"), ("border", "--vscode-tab-border")]));

    add(&mut c, "editor_tab_classic", ".tabs-container>.tab",
        same(metrics(Some(35.0), None, Some(72.0), Some(240.0), 10.0, 0.0, 6.0, 0.0, 1.0, Some(13.0))),
        tok([("active_bg", "--vscode-tab-activeBackground"), ("active_fg", "--vscode-tab-activeForeground"), ("active_border_top", "--vscode-tab-activeBorderTop"), ("inactive_bg", "--vscode-tab-inactiveBackground"), ("inactive_fg", "--vscode-tab-inactiveForeground"), ("border", "--vscode-tab-border")]));

    add(&mut c, "breadcrumbs", ".breadcrumbs-control",
        same(metrics(Some(22.0), None, None, None, 10.0, 0.0, 4.0, 0.0, 0.0, Some(12.0))),
        tok([("bg", "--vscode-breadcrumb-background"), ("fg", "--vscode-breadcrumb-foreground"), ("focus_fg", "--vscode-breadcrumb-focusForeground")]));

    add(&mut c, "panel_header", ".part.panel>.title", ModeMetricsMap {
        modern_default: metrics(Some(32.0), None, None, None, 8.0, 0.0, 4.0, 0.0, 0.0, Some(11.0)),
        modern_compact: metrics(Some(32.0), None, None, None, 8.0, 0.0, 4.0, 0.0, 0.0, Some(11.0)),
        classic: metrics(Some(35.0), None, None, None, 8.0, 0.0, 4.0, 0.0, 1.0, Some(11.0)),
    }, tok([("bg", "--vscode-panel-background"), ("fg", "--vscode-panelTitle-activeForeground"), ("border", "--vscode-panel-border")]));

    add(&mut c, "panel_composite_tab", ".part.panel .composite-bar .action-item", ModeMetricsMap {
        modern_default: metrics(Some(24.0), None, None, None, 8.0, 0.0, 4.0, 4.0, 0.0, Some(11.0)),
        modern_compact: metrics(Some(24.0), None, None, None, 8.0, 0.0, 4.0, 4.0, 0.0, Some(11.0)),
        classic: metrics(Some(35.0), None, None, None, 8.0, 0.0, 4.0, 0.0, 1.0, Some(11.0)),
    }, tok([("active_fg", "--vscode-panelTitle-activeForeground"), ("inactive_fg", "--vscode-panelTitle-inactiveForeground"), ("active_border", "--vscode-panelTitle-activeBorder"), ("hover_bg", "--vscode-toolbar-hoverBackground")]));

    add(&mut c, "status_bar", ".part.statusbar", ModeMetricsMap {
        modern_default: metrics(Some(22.0), None, None, None, 6.0, 0.0, 4.0, 0.0, 0.0, Some(12.0)),
        modern_compact: metrics(Some(22.0), None, None, None, 6.0, 0.0, 4.0, 0.0, 0.0, Some(12.0)),
        classic: metrics(Some(22.0), None, None, None, 0.0, 0.0, 0.0, 0.0, 1.0, Some(12.0)),
    }, tok([("bg", "--vscode-statusBar-background"), ("fg", "--vscode-statusBar-foreground"), ("border", "--vscode-statusBar-border")]));

    add(&mut c, "status_bar_item", ".part.statusbar .statusbar-item", ModeMetricsMap {
        modern_default: metrics(Some(20.0), None, None, None, 6.0, 0.0, 4.0, 4.0, 0.0, Some(12.0)),
        modern_compact: metrics(Some(20.0), None, None, None, 6.0, 0.0, 4.0, 4.0, 0.0, Some(12.0)),
        classic: metrics(Some(22.0), None, None, None, 6.0, 0.0, 4.0, 0.0, 0.0, Some(12.0)),
    }, tok([("fg", "--vscode-statusBar-foreground"), ("hover_bg", "--vscode-statusBarItem-hoverBackground")]));

    add(&mut c, "quick_input", ".quick-input-widget",
        same(metrics(None, Some(600.0), Some(320.0), Some(600.0), 8.0, 6.0, 4.0, 8.0, 1.0, Some(13.0))),
        tok([("bg", "--vscode-quickInput-background"), ("fg", "--vscode-quickInput-foreground"), ("focus_bg", "--vscode-quickInputList-focusBackground"), ("focus_fg", "--vscode-quickInputList-focusForeground"), ("border", "--vscode-widget-border")]));

    add(&mut c, "input_box", ".monaco-inputbox",
        same(metrics(Some(26.0), None, Some(100.0), None, 6.0, 2.0, 4.0, 4.0, 1.0, Some(13.0))),
        tok([("bg", "--vscode-input-background"), ("fg", "--vscode-input-foreground"), ("border", "--vscode-input-border"), ("placeholder", "--vscode-input-placeholderForeground"), ("focus_border", "--vscode-focusBorder")]));

    add(&mut c, "sash", ".monaco-sash",
        same(metrics(Some(4.0), Some(4.0), Some(4.0), Some(4.0), 0.0, 0.0, 0.0, 0.0, 0.0, None)),
        tok([("hover_border", "--vscode-sash-hoverBorder")]));

    add(&mut c, "drop_overlay", ".dnd-target",
        same(metrics(None, None, None, None, 0.0, 0.0, 0.0, 4.0, 1.0, None)),
        tok([("bg", "--vscode-sideBar-dropBackground"), ("editor_bg", "--vscode-editorGroup-dropBackground"), ("border", "--vscode-focusBorder")]));

    add(&mut c, "notification_toast", ".notifications-toasts .notification-toast",
        same(metrics(None, Some(420.0), Some(280.0), Some(420.0), 10.0, 8.0, 6.0, 8.0, 1.0, Some(13.0))),
        tok([("bg", "--vscode-notifications-background"), ("fg", "--vscode-notifications-foreground"), ("border", "--vscode-notifications-border")]));

    add(&mut c, "notifications_center", ".notifications-center",
        same(metrics(None, Some(420.0), Some(320.0), Some(450.0), 0.0, 0.0, 0.0, 8.0, 1.0, Some(13.0))),
        tok([("bg", "--vscode-notifications-background"), ("fg", "--vscode-notifications-foreground"), ("header_bg", "--vscode-notificationCenterHeader-background"), ("border", "--vscode-notifications-border")]));

    add(&mut c, "settings_control", ".settings-editor .setting-item-control",
        same(metrics(Some(26.0), None, Some(100.0), Some(320.0), 6.0, 2.0, 6.0, 4.0, 1.0, Some(13.0))),
        tok([("bg", "--vscode-settings-textInputBackground"), ("fg", "--vscode-settings-textInputForeground"), ("border", "--vscode-settings-textInputBorder"), ("focus_border", "--vscode-focusBorder")]));

    add(&mut c, "scrollbar", ".monaco-scrollable-element .scrollbar.vertical",
        same(metrics(None, Some(10.0), Some(6.0), Some(14.0), 0.0, 0.0, 0.0, 0.0, 0.0, None)),
        tok([("slider_bg", "--vscode-scrollbarSlider-background"), ("slider_hover_bg", "--vscode-scrollbarSlider-hoverBackground"), ("slider_active_bg", "--vscode-scrollbarSlider-activeBackground")]));

    add(&mut c, "pane_stack_header", ".monaco-pane-view .pane>.pane-header", ModeMetricsMap {
        modern_default: metrics(Some(22.0), None, None, None, 8.0, 0.0, 4.0, 0.0, 0.0, Some(11.0)),
        modern_compact: metrics(Some(22.0), None, None, None, 8.0, 0.0, 4.0, 0.0, 0.0, Some(11.0)),
        classic: metrics(Some(22.0), None, None, None, 8.0, 0.0, 4.0, 0.0, 1.0, Some(11.0)),
    }, tok([("bg", "--vscode-sideBarSectionHeader-background"), ("fg", "--vscode-sideBarSectionHeader-foreground"), ("border", "--vscode-sideBarSectionHeader-border")]));

    add(&mut c, "checkbox", ".monaco-checkbox",
        same(metrics(Some(18.0), Some(18.0), Some(18.0), Some(18.0), 0.0, 0.0, 6.0, 3.0, 1.0, Some(13.0))),
        tok([("bg", "--vscode-checkbox-background"), ("fg", "--vscode-checkbox-foreground"), ("border", "--vscode-checkbox-border"), ("focus_border", "--vscode-focusBorder")]));

    add(&mut c, "select_box", ".monaco-select-box",
        same(metrics(Some(26.0), None, Some(100.0), Some(320.0), 8.0, 2.0, 4.0, 4.0, 1.0, Some(13.0))),
        tok([("bg", "--vscode-dropdown-background"), ("fg", "--vscode-dropdown-foreground"), ("border", "--vscode-dropdown-border"), ("focus_border", "--vscode-focusBorder")]));

    DomMetricsSpec {
        schema_version: 1,
        source_baseline: "Code - OSS 1.151.1 (MIT)".to_owned(),
        extracted_from: "workbench.desktop.main.css".to_owned(),
        tokens: GlobalTokens {
            corner_radius_small_px: 4.0,
            corner_radius_medium_px: 6.0,
            corner_radius_large_px: 8.0,
            stroke_thickness_px: 1.0,
            sash_size_px: 4.0,
            pane_header_size_px: 22.0,
            floating_card_spacing_px: 4.0,
        },
        css_probes: vec![
            probe("title_bar", ".part.titlebar"),
            probe("command_center", ".command-center-center"),
            probe("menu_bar_compact", ".menubar.compact>.menubar-menu-button"),
            probe("floating_menu", ".monaco-menu"),
            probe("activity_bar", ".part.activitybar"),
            probe("explorer_tree_row", ".monaco-list-row"),
            probe("pane_header", "--pane-header-size: 22px"),
            probe("editor_tab", ".tabs-container>.tab"),
            probe("modern_ui_connected_tabs", ".modern-ui-connected-editor-tabs"),
            probe("breadcrumbs", ".breadcrumbs-control"),
            probe("status_bar", ".part.statusbar"),
            probe("quick_input", ".quick-input-widget"),
            probe("input_box_inset_focus", ".monaco-inputbox.synthetic-focus"),
            probe("sash_size", "--vscode-sash-size: 4px"),
            probe("drop_overlay", ".dnd-target"),
            probe("notification_toast", ".notification-toast-container"),
            probe("notifications_center", ".notifications-center"),
            probe("settings_editor", ".settings-editor"),
            probe("scrollbar", ".monaco-scrollable-element .scrollbar.vertical"),
            probe("checkbox", ".monaco-checkbox"),
            probe("select_box", ".monaco-select-box"),
            probe("corner_radius_small", "--vscode-cornerRadius-small"),
            probe("corner_radius_medium", "--vscode-cornerRadius-medium"),
            probe("corner_radius_large", "--vscode-cornerRadius-large"),
        ],
        components: c,
    }
}
