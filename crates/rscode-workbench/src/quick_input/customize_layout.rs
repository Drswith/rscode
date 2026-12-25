//! Centered scrollable `Customize Layout...` QuickInput replacing the retired
//! `layout_popover.rs` popup (`ADR-0005` Decision C, `DRS-325`).

use rscode_workspace::CommandId;
use serde_json::Value;

use crate::WorkbenchApp;
use crate::layout::{ActivityBarLocation, PanelAlignment, SideBarLocation};
use crate::quick_input::{QuickInputAction, QuickInputItem};
use crate::settings_editor::SettingsScopeTab;
use crate::shell_metrics::{ShellMetrics, ShellMode};

/// Action emitted by toggling a row in the `Customize Layout...` QuickInput.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomizeLayoutAction {
    /// Toggle Primary Side Bar visibility.
    TogglePrimarySideBar,
    /// Toggle Secondary/Auxiliary Side Bar visibility.
    ToggleSecondarySideBar,
    /// Toggle Panel visibility.
    TogglePanel,
    /// Toggle Status Bar visibility (`workbench.statusBar.visible`).
    ToggleStatusBar,
    /// Toggle Activity Bar visibility (`workbench.activityBar.location`).
    ToggleActivityBar,
    /// Set `workbench.sideBar.location = "left"`.
    SideBarLeft,
    /// Set `workbench.sideBar.location = "right"`.
    SideBarRight,
    /// Set `workbench.panel.alignment = "center"`.
    PanelAlignCenter,
    /// Set `workbench.panel.alignment = "justify"`.
    PanelAlignJustify,
    /// Set `workbench.panel.alignment = "left"`.
    PanelAlignLeft,
    /// Set `workbench.panel.alignment = "right"`.
    PanelAlignRight,
    /// Position Quick Input at top center (VS Code default).
    QuickInputTopCenter,
    /// Position Quick Input vertically centered.
    QuickInputCentered,
    /// Set `window.density.layout = "default"`.
    DensityDefault,
    /// Set `window.density.layout = "compact"`.
    DensityCompact,
    /// Toggle Zen Mode focus state.
    ToggleZenMode,
    /// Toggle Centered Layout focus state.
    ToggleCenteredLayout,
    /// Execute `workbench.action.resetViewLocations`.
    ResetViewLocations,
}

fn mark(on: bool) -> &'static str {
    if on { "✓" } else { "" }
}

/// Builds all 6 upstream sections of `Customize Layout...`.
#[must_use]
pub(crate) fn customize_layout_items(app: &WorkbenchApp) -> Vec<QuickInputItem> {
    use crate::nls::keys as nk;
    let t = |k| app.tr(k);
    let ab_vis = !matches!(app.activity_bar_location, ActivityBarLocation::Hidden);
    let is_compact = matches!(app.shell_metrics.mode, ShellMode::ModernCompact);
    vec![
        // 1. Visibility
        QuickInputItem::new(t(nk::MI_PRIMARY_SIDE_BAR), "", mark(app.side_bar_visible), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::TogglePrimarySideBar)).with_group("Visibility"),
        QuickInputItem::new(t(nk::MI_SECONDARY_SIDE_BAR), "", mark(app.auxiliary_bar_visible), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleSecondarySideBar)).with_group("Visibility"),
        QuickInputItem::new(t(nk::MI_PANEL), "", mark(app.panel_visible), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::TogglePanel)).with_group("Visibility"),
        QuickInputItem::new(t(nk::MI_STATUS_BAR), "", mark(app.status_bar_visible), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleStatusBar)).with_group("Visibility"),
        QuickInputItem::new("Activity Bar", "", mark(ab_vis), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleActivityBar)).with_group("Visibility"),
        // 2. Primary Side Bar Position
        QuickInputItem::new("Left", "", mark(app.side_bar_location == SideBarLocation::Left), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::SideBarLeft)).with_group("Primary Side Bar Position"),
        QuickInputItem::new("Right", "", mark(app.side_bar_location == SideBarLocation::Right), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::SideBarRight)).with_group("Primary Side Bar Position"),
        // 3. Panel Alignment
        QuickInputItem::new("Center", "", mark(app.panel_alignment == PanelAlignment::Center), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::PanelAlignCenter)).with_group("Panel Alignment"),
        QuickInputItem::new("Justify", "", mark(app.panel_alignment == PanelAlignment::Justify), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::PanelAlignJustify)).with_group("Panel Alignment"),
        QuickInputItem::new("Left", "", mark(app.panel_alignment == PanelAlignment::Left), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::PanelAlignLeft)).with_group("Panel Alignment"),
        QuickInputItem::new("Right", "", mark(app.panel_alignment == PanelAlignment::Right), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::PanelAlignRight)).with_group("Panel Alignment"),
        // 4. Quick Input Position
        QuickInputItem::new("Top Center", "", mark(!app.quick_input_centered), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::QuickInputTopCenter)).with_group("Quick Input Position"),
        QuickInputItem::new("Centered", "", mark(app.quick_input_centered), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::QuickInputCentered)).with_group("Quick Input Position"),
        // 5. Layout Density
        QuickInputItem::new("Default", "", mark(!is_compact), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::DensityDefault)).with_group("Layout Density"),
        QuickInputItem::new("Compact", "", mark(is_compact), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::DensityCompact)).with_group("Layout Density"),
        // 6. Modes
        QuickInputItem::new(t(nk::MI_ZEN_MODE), "Full focus mode", mark(app.zen_mode), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleZenMode)).with_group("Modes"),
        QuickInputItem::new(t(nk::MI_CENTERED_LAYOUT), "Center editor column", mark(app.centered_layout), QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleCenteredLayout)).with_group("Modes"),
        QuickInputItem::new("Reset View Locations", "Restore default slot layout", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ResetViewLocations)).with_group("Modes"),
    ]
}

/// Applies a [`CustomizeLayoutAction`] immediately (keeping Quick Input open for live toggling).
pub(crate) fn apply_customize_layout_action(app: &mut WorkbenchApp, action: CustomizeLayoutAction) {
    match action {
        CustomizeLayoutAction::TogglePrimarySideBar => {
            app.side_bar_visible = !app.side_bar_visible;
        }
        CustomizeLayoutAction::ToggleSecondarySideBar => {
            app.auxiliary_bar_visible = !app.auxiliary_bar_visible;
        }
        CustomizeLayoutAction::TogglePanel => {
            app.panel_visible = !app.panel_visible;
        }
        CustomizeLayoutAction::ToggleStatusBar => {
            let next = !app.status_bar_visible;
            app.status_bar_visible = next;
            app.enqueue_setting_mutation(
                SettingsScopeTab::User,
                None,
                "workbench.statusBar.visible".to_owned(),
                Some(Value::Bool(next)),
            );
        }
        CustomizeLayoutAction::ToggleActivityBar => {
            let next = if matches!(app.activity_bar_location, ActivityBarLocation::Hidden) {
                ActivityBarLocation::Default
            } else {
                ActivityBarLocation::Hidden
            };
            app.activity_bar_location = next;
            app.enqueue_setting_mutation(
                SettingsScopeTab::User,
                None,
                "workbench.activityBar.location".to_owned(),
                Some(Value::String(next.as_str().to_owned())),
            );
        }
        CustomizeLayoutAction::SideBarLeft => set_side_bar_location(app, SideBarLocation::Left),
        CustomizeLayoutAction::SideBarRight => set_side_bar_location(app, SideBarLocation::Right),
        CustomizeLayoutAction::PanelAlignCenter => set_panel_alignment(app, PanelAlignment::Center),
        CustomizeLayoutAction::PanelAlignJustify => set_panel_alignment(app, PanelAlignment::Justify),
        CustomizeLayoutAction::PanelAlignLeft => set_panel_alignment(app, PanelAlignment::Left),
        CustomizeLayoutAction::PanelAlignRight => set_panel_alignment(app, PanelAlignment::Right),
        CustomizeLayoutAction::QuickInputTopCenter => app.quick_input_centered = false,
        CustomizeLayoutAction::QuickInputCentered => app.quick_input_centered = true,
        CustomizeLayoutAction::DensityDefault => set_window_density(app, "default"),
        CustomizeLayoutAction::DensityCompact => set_window_density(app, "compact"),
        CustomizeLayoutAction::ToggleZenMode => app.execute_command(CommandId::TOGGLE_ZEN_MODE),
        CustomizeLayoutAction::ToggleCenteredLayout => app.execute_command(CommandId::CENTERED_LAYOUT),
        CustomizeLayoutAction::ResetViewLocations => app.execute_command(CommandId::RESET_VIEW_LOCATIONS),
    }
}

/// Resets all layout axes and visibility toggles back to factory VS Code defaults.
pub(crate) fn restore_default_layout(app: &mut WorkbenchApp) {
    app.side_bar_visible = true;
    app.auxiliary_bar_visible = false;
    app.panel_visible = false;
    app.status_bar_visible = true;
    app.activity_bar_location = ActivityBarLocation::Default;
    app.side_bar_location = SideBarLocation::Left;
    app.panel_alignment = PanelAlignment::Center;
    app.quick_input_centered = false;
    app.zen_mode = false;
    app.centered_layout = false;
    if app.shell_metrics.is_modern() {
        app.shell_metrics = ShellMetrics::modern_default();
    }
    app.execute_command(CommandId::RESET_VIEW_LOCATIONS);
}

fn set_side_bar_location(app: &mut WorkbenchApp, loc: SideBarLocation) {
    app.side_bar_location = loc;
    app.enqueue_setting_mutation(
        SettingsScopeTab::User,
        None,
        "workbench.sideBar.location".to_owned(),
        Some(Value::String(loc.as_str().to_owned())),
    );
}

fn set_panel_alignment(app: &mut WorkbenchApp, align: PanelAlignment) {
    app.panel_alignment = align;
    app.enqueue_setting_mutation(
        SettingsScopeTab::User,
        None,
        "workbench.panel.alignment".to_owned(),
        Some(Value::String(align.as_str().to_owned())),
    );
}

fn set_window_density(app: &mut WorkbenchApp, density: &'static str) {
    if app.shell_metrics.is_modern() {
        app.shell_metrics = if density == "compact" {
            ShellMetrics::modern_compact()
        } else {
            ShellMetrics::modern_default()
        };
    }
    app.enqueue_setting_mutation(
        SettingsScopeTab::User,
        None,
        "window.density.layout".to_owned(),
        Some(Value::String(density.to_owned())),
    );
}

#[test]
fn stale_settings_do_not_undo_a_pending_layout_selection() {
    let mut app = WorkbenchApp::with_platform(Vec::new(), rscode_workspace::Platform::host());
    set_panel_alignment(&mut app, PanelAlignment::Justify);
    // A previous write or watcher can publish its snapshot before our write completes.
    app.apply_settings_jsonc(Some("{}"), None).unwrap();
    assert_eq!(app.panel_alignment, PanelAlignment::Justify);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.resolved_settings().workbench_panel_alignment() != "justify" {
        assert!(std::time::Instant::now() < deadline, "layout write did not complete");
        app.poll_background_updates();
        std::thread::yield_now();
    }
    app.apply_settings_jsonc(Some("{}"), None).unwrap();
    assert_eq!(app.panel_alignment, PanelAlignment::Center);
}
