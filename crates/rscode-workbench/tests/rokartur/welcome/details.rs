use super::support::{Desktop, Fixture, center, label, wait_for};
use super::{TITLE, isolated, texts, write_fixture};
use cpui::{Key, Rect, Shortcut};
use cpui_test::Role;
use rscode_vsix::ExtensionId;
use rscode_workbench::extensions::ExtensionDetailSubTab;
use rscode_workspace::CommandId;

const FEATURES: &str = "Feature Contributions";
fn detail(width: u32, description: &str, readme: Option<&str>) -> (Fixture, Desktop, u64) {
    let (ws, mut h, _) = isolated(true, false, r#"{"extensions.autoUpdate":true}"#);
    h.app.side_bar_visible = false;
    h.app.panel_visible = false;
    h.resize(width, 600);
    h.settle();
    let (publisher, name) = if let Some(body) = readme {
        write_fixture(&ws, body);
        h.app.refresh_installed_extensions();
        wait_for(&mut h, |a| a.extensions.installed.len() == 1);
        ("vscode", "markdown-language-features")
    } else {
        ("Pub", "Ext")
    };
    let extension = ExtensionId {
        publisher: publisher.into(),
        name: name.into(),
    };
    let name = if readme.is_some() { TITLE } else { "Extension" };
    let id =
        h.app
            .open_extension_detail_tab(extension, name.into(), "1.0.0".into(), description.into());
    wait_for(&mut h, |a| !a.extensions.detail_tabs[&id].loading_docs);
    h.frame();
    h.settle();
    let state = &h.app.extensions.detail_tabs[&id];
    assert_eq!(state.installed, readme.is_some());
    assert_eq!(state.sub_tab, ExtensionDetailSubTab::Details);
    assert!(state.readme_doc.is_some());

    (ws, h, id)
}

fn item(h: &Desktop, name: &str) -> Rect {
    label(h, h.app.last_layout.editor_rect, name)
}
fn features(h: &mut Desktop, id: u64) {
    h.click_at(center(item(h, FEATURES)));
    h.settle();
    assert_eq!(
        h.app.extensions.detail_tabs[&id].sub_tab,
        ExtensionDetailSubTab::FeatureContributions
    );
    assert_eq!(
        h.app.extensions.detail_tabs[&id]
            .contributes
            .configuration
            .len(),
        1
    );
}

#[test]
fn installed_readme_does_not_dispatch_command_links() {
    let (_ws, mut h, _) = detail(
        900,
        "",
        Some(
            "[release](command:update.showCurrentReleaseNotes)\n\n[toggle](command:workbench.action.togglePanel)",
        ),
    );
    let before = h.app.last_command;
    for name in ["release", "toggle"] {
        h.click_at(center(item(&h, name)));
        h.settle();
        assert_eq!(h.app.last_command, before);
        assert!(!h.app.panel_visible);
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn gallery_auto_update_control_before_install() {
    let (_ws, mut h, _) = detail(900, "", None);
    let area = h.app.last_layout.editor_rect;
    let labels = texts(&h, area);
    assert!(labels.iter().any(|s| s == "Install"));
    assert!(
        labels.iter().any(|s| s == "Auto Update"),
        "[RK-4222] gallery detail lacks Auto Update before installation"
    );
    h.click_at(center(item(&h, "Auto Update")));
    h.settle();
}

#[test]
fn settings_modal_intercepts_clicks_above_extension_details() {
    let (_ws, mut h, id) = detail(900, "", Some("Overview"));
    let point = center(item(&h, FEATURES));
    assert!(!h.app.preferences_modal_open());
    h.app.execute_command(CommandId::OPEN_SETTINGS);
    h.settle();
    assert!(h.app.settings_editor.modal_open);
    let underlying = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(
        underlying.kind,
        rscode_workbench::TabKind::ExtensionDetail { detail_id: id }
    );
    h.click_at(point);
    h.settle();
    assert!(h.app.settings_editor.modal_open);
    assert!(
        h.app.extensions.detail_tabs[&id].sub_tab == ExtensionDetailSubTab::Details,
        "[RK-4223] settings click selected an underlying extension sub-tab"
    );
    h.key(Key::Escape);
    h.settle();
    assert!(!h.app.settings_editor.modal_open);
    h.click_at(point);
    h.settle();
    assert_eq!(
        h.app.extensions.detail_tabs[&id].sub_tab,
        ExtensionDetailSubTab::FeatureContributions
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn narrow_extension_settings_table_keeps_columns_inside_editor() {
    let (_ws, mut h, id) = detail(900, "", Some("Overview"));
    features(&mut h, id);
    let area = h.app.last_layout.editor_rect;
    let columns = ["ID", "Description", "Default"].map(|name| {
        h.all(Role::Label).into_iter().any(|e| {
            e.name() == Some(name)
                && area.contains(e.center().0, e.center().1)
                && e.rect().right() <= area.right()
        })
    });
    assert!(
        columns == [true; 3],
        "[RK-4224] settings columns visible inside the extension editor {columns:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn narrow_feature_labels_show_commands_and_settings() {
    let (_ws, mut h, id) = detail(900, "", Some("Overview"));
    features(&mut h, id);
    let area = h.app.last_layout.editor_rect;
    let visible = ["Settings", "Commands"].map(|name| {
        h.all(Role::Label).into_iter().any(|e| {
            e.name().is_some_and(|s| {
                s == name || s.strip_prefix(name).is_some_and(|t| t.starts_with(" ("))
            }) && area.contains(e.center().0, e.center().1)
                && e.rect().right() <= area.right()
        })
    });
    assert!(
        visible == [true; 2],
        "[RK-4225] whole Settings and Commands labels visible {visible:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn drag_extension_description_and_copy() {
    let desc = "A synthetic description.";
    let (_ws, mut h, _) = detail(1800, desc, Some("Overview"));
    let r = item(&h, desc);
    h.press_at((r.x + 0.5, r.y + 2.));
    let target = (r.right() - 1., r.bottom() - 2.);
    h.move_to(target);
    h.release_at(target);
    h.settle();
    let copied = h.shortcut(Shortcut::parse("cmd-c").unwrap()).clipboard;
    assert!(
        copied.as_deref() == Some(desc),
        "[RK-4226] extension description clipboard {copied:?}"
    );
}
fn long_description(width: u32) -> (Fixture, Desktop, u64) {
    detail(
        width,
        &"Describes at length what the extension does and how it does it. ".repeat(10),
        Some("Overview"),
    )
}
fn wheel_over_page(h: &mut Desktop, dx: f32, dy: f32) {
    let area = h.app.last_layout.editor_rect;
    // GPUI reports negative deltas when the wheel moves down.
    h.scroll_at((area.right() - 40., area.bottom() - 40.), -dx, -dy);
    h.settle();
}
fn check_height(width: u32, scroll: bool, id: &str) {
    let (_ws, mut h, _) = long_description(width);
    let y = item(&h, "Details").y;
    wheel_over_page(&mut h, -10000., -1.);
    assert_eq!(item(&h, "Details").y, y);
    wheel_over_page(&mut h, 0., -10000.);
    let moved = item(&h, "Details").y < y;
    assert!(
        moved == scroll,
        "[{id}] extension header moved in {width}px window {moved}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn long_header_moves_away_at_narrow_width() {
    check_height(400, true, "RK-4227");
}
#[test]
fn long_header_stays_at_wide_width() {
    check_height(1400, false, "RK-4228");
}
#[test]
#[ignore = "explicit difference suite"]
fn long_header_yields_before_feature_scrolling() {
    let (_ws, mut h, id) = long_description(400);
    features(&mut h, id);
    let y = item(&h, FEATURES).y;
    wheel_over_page(&mut h, 0., -40.);
    assert!(
        item(&h, FEATURES).y < y,
        "[RK-4229] first downward wheel over features left the long header stationary"
    );
}
#[test]
fn wheel_within_readme_leaves_page_in_place() {
    let body = (0..80).map(|n| format!("Line {n}\n\n")).collect::<String>();
    let (_ws, mut h, _) = detail(
        400,
        &"Describes at length what the extension does and how it does it. ".repeat(10),
        Some(&body),
    );
    let y = item(&h, "Details").y;
    let row = item(&h, "Line 3");
    h.scroll_at(center(row), 0., 40.);
    h.settle();
    assert_eq!(item(&h, "Details").y, y);
    assert!(
        item(&h, "Line 3").y < row.y,
        "[RK-4230] downward wheel left README text stationary"
    );
}
