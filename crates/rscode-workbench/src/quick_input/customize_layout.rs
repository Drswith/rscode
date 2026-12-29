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
    /// Toggle window Full Screen mode (`workbench.action.toggleFullScreen`).
    ToggleFullScreen,
    /// Toggle Zen Mode focus state.
    ToggleZenMode,
    /// Toggle Centered Layout focus state.
    ToggleCenteredLayout,
}

pub(super) fn cached_items(
    app: &WorkbenchApp,
    ui: &mut cpui::Ui<'_>,
) -> std::rc::Rc<Vec<QuickInputItem>> {
    let key = (
        "layout-items",
        app.keymap_revision,
        app.when_context().bits(),
        app.nls().locale(),
        app.shell_metrics.mode as u8,
        app.side_bar_location,
        app.panel_alignment,
        app.quick_input_centered,
        app.zen_mode,
        app.centered_layout,
    );
    ui.local(key, || std::rc::Rc::new(customize_layout_items(app)))
}

/// Builds all 6 upstream sections of `Customize Layout...` matching `Code - OSS 1.151.1`
/// order, leading Codicons, inline right-aligned separator labels, keycaps, and checkmarks.
#[must_use]
pub(crate) fn customize_layout_items(app: &WorkbenchApp) -> Vec<QuickInputItem> {
    use crate::nls::keys as nk;
    let t = |k| app.tr(k);
    let is_compact = matches!(app.shell_metrics.mode, ShellMode::ModernCompact);
    let sb_left = app.side_bar_location == SideBarLocation::Left;
    let platform = app.keymap.platform();
    let key_for = |cmd: CommandId| -> String {
        app.keymap
            .chord_for(cmd, app.when_context())
            .or_else(|| app.keymap.rule_for(cmd).map(|r| r.chord))
            .map(|c| crate::tooltip::DisplayChord::new(c, platform).to_string())
            .unwrap_or_default()
    };
    let primary_key = key_for(CommandId::TOGGLE_SIDEBAR);
    let secondary_key = key_for(CommandId::TOGGLE_AUXILIARY_BAR);
    let panel_key = key_for(CommandId::TOGGLE_PANEL);
    let fullscreen_key = if platform == rscode_workspace::Platform::MacOs {
        "⌃⌘F"
    } else {
        "F11"
    };
    let zen_key = key_for(CommandId::TOGGLE_ZEN_MODE);
    let mut items = vec![
        // 1. Visibility (exact upstream order: Activity Bar, Primary, Secondary, Panel, Status Bar)
        QuickInputItem::new("Activity Bar", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleActivityBar))
            .with_inline_group("Visibility")
            .with_icon(if sb_left { "layout-activitybar-left" } else { "layout-activitybar-right" }),
        QuickInputItem::new(t(nk::MI_PRIMARY_SIDE_BAR), "", primary_key, QuickInputAction::CustomizeLayout(CustomizeLayoutAction::TogglePrimarySideBar))
            .with_inline_group("Visibility")
            .with_icon(if sb_left { "layout-sidebar-left" } else { "layout-sidebar-right" }),
        QuickInputItem::new(t(nk::MI_SECONDARY_SIDE_BAR), "", secondary_key, QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleSecondarySideBar))
            .with_inline_group("Visibility")
            .with_icon(if sb_left { "layout-sidebar-right" } else { "layout-sidebar-left" }),
        QuickInputItem::new(t(nk::MI_PANEL), "", panel_key, QuickInputAction::CustomizeLayout(CustomizeLayoutAction::TogglePanel))
            .with_inline_group("Visibility")
            .with_icon("layout-panel"),
        QuickInputItem::new(t(nk::MI_STATUS_BAR), "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleStatusBar))
            .with_inline_group("Visibility")
            .with_icon("layout-statusbar"),
        // 2. Primary Side Bar Position
        QuickInputItem::new("Left", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::SideBarLeft))
            .with_inline_group("Primary Side Bar Position")
            .with_icon("layout-sidebar-left")
            .with_checked(sb_left),
        QuickInputItem::new("Right", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::SideBarRight))
            .with_inline_group("Primary Side Bar Position")
            .with_icon("layout-sidebar-right")
            .with_checked(!sb_left),
        // 3. Panel Alignment (exact upstream order: Left, Right, Center, Justify)
        QuickInputItem::new("Left", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::PanelAlignLeft))
            .with_inline_group("Panel Alignment")
            .with_icon("layout-panel-left")
            .with_checked(app.panel_alignment == PanelAlignment::Left),
        QuickInputItem::new("Right", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::PanelAlignRight))
            .with_inline_group("Panel Alignment")
            .with_icon("layout-panel-right")
            .with_checked(app.panel_alignment == PanelAlignment::Right),
        QuickInputItem::new("Center", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::PanelAlignCenter))
            .with_inline_group("Panel Alignment")
            .with_icon("layout-panel-center")
            .with_checked(app.panel_alignment == PanelAlignment::Center),
        QuickInputItem::new("Justify", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::PanelAlignJustify))
            .with_inline_group("Panel Alignment")
            .with_icon("layout-panel-justify")
            .with_checked(app.panel_alignment == PanelAlignment::Justify),
        // 4. Quick Input Position
        QuickInputItem::new("Top", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::QuickInputTopCenter))
            .with_inline_group("Quick Input Position")
            .with_icon("arrow-up")
            .with_checked(!app.quick_input_centered),
        QuickInputItem::new("Center", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::QuickInputCentered))
            .with_inline_group("Quick Input Position")
            .with_icon("circle")
            .with_checked(app.quick_input_centered),
        // 5. Layout Density
        QuickInputItem::new("Default", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::DensityDefault))
            .with_inline_group("Layout Density")
            .with_icon("layout-density-default")
            .with_checked(!is_compact),
        QuickInputItem::new("Compact", "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::DensityCompact))
            .with_inline_group("Layout Density")
            .with_icon("layout-density-compact")
            .with_checked(is_compact),
        // 6. Modes (exact upstream order: Full Screen, Zen Mode, Centered Layout)
        QuickInputItem::new("Full Screen", "", fullscreen_key, QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleFullScreen))
            .with_inline_group("Modes")
            .with_icon("screen-full"),
        QuickInputItem::new(t(nk::MI_ZEN_MODE), "", zen_key, QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleZenMode))
            .with_inline_group("Modes")
            .with_icon("target")
            .with_checked(app.zen_mode),
        QuickInputItem::new(t(nk::MI_CENTERED_LAYOUT), "", "", QuickInputAction::CustomizeLayout(CustomizeLayoutAction::ToggleCenteredLayout))
            .with_inline_group("Modes")
            .with_icon("layout-centered")
            .with_checked(app.centered_layout),
    ];
    if !app.shell_metrics.is_modern() {
        items.retain(|item| item.inline_group != Some("Layout Density"));
    }
    items
}

// layoutActions.ts CreateToggleLayoutItem: visibility is an action, independent of the layout icon.
pub(super) fn visibility_icon(app: &WorkbenchApp, action: CustomizeLayoutAction) -> Option<&'static str> {
    let visible = match action {
        CustomizeLayoutAction::ToggleActivityBar => app.activity_bar_location != ActivityBarLocation::Hidden,
        CustomizeLayoutAction::TogglePrimarySideBar => app.side_bar_visible,
        CustomizeLayoutAction::ToggleSecondarySideBar => app.auxiliary_bar_visible,
        CustomizeLayoutAction::TogglePanel => app.panel_visible,
        CustomizeLayoutAction::ToggleStatusBar => app.status_bar_visible,
        _ => return None,
    };
    Some(if visible { "eye" } else { "eye-closed" })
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
        CustomizeLayoutAction::ToggleFullScreen => {
            app.lsp_status_message = Some("Toggle Full Screen".to_owned());
        }
        CustomizeLayoutAction::ToggleZenMode => app.execute_command(CommandId::TOGGLE_ZEN_MODE),
        CustomizeLayoutAction::ToggleCenteredLayout => app.execute_command(CommandId::CENTERED_LAYOUT),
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

pub(crate) fn set_side_bar_location(app: &mut WorkbenchApp, loc: SideBarLocation) {
    app.side_bar_location = loc;
    app.enqueue_setting_mutation(
        SettingsScopeTab::User,
        None,
        "workbench.sideBar.location".to_owned(),
        Some(Value::String(loc.as_str().to_owned())),
    );
}

fn set_panel_alignment(app: &mut WorkbenchApp, align: PanelAlignment) {
    app.apply_chrome_context_action(crate::menus::ChromeContextAction::SetPanelAlignment(align));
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
