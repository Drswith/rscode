use super::support::{Desktop, Fixture, center, icon, label, shortcut, wait_for};
use super::{Offline, isolated, texts, write_fixture};
use cpui_test::Role;
use rscode_workbench::ActivityView;
use std::sync::Arc;

fn search(
    query: &str,
    installed: bool,
    workspace: bool,
    with_icon: bool,
) -> (Fixture, Desktop, Arc<Offline>) {
    let (ws, mut h, offline) = isolated(workspace, with_icon, "{}");
    if installed {
        write_fixture(&ws, "Local package");
    }
    shortcut(&mut h, "cmd-shift-x");
    assert_eq!(h.app.activity_view, ActivityView::Extensions);
    wait_for(&mut h, |app| {
        app.extensions.installed.len() == usize::from(installed)
            && !app.extensions.searching
            && !app.extensions.marketplace_rows.is_empty()
    });
    assert!(h.app.extensions.error_message.is_none());

    if !query.is_empty() {
        h.type_text(query);
        h.frame();
        wait_for(&mut h, |app| !app.extensions.searching);
    }
    assert_eq!(h.app.extensions.search_query, query);
    assert_eq!(h.app.extensions.installed.len(), usize::from(installed));
    h.frame();
    h.settle();
    (ws, h, offline)
}
// Match a pane's disclosure glyph to the first text on its row. An extension
// named after a pane or the sidebar title must not count as a pane.
fn panes(h: &Desktop) -> Vec<String> {
    let area = h.app.last_layout.side_bar_rect.unwrap();
    let markers = [icon("chevron-down"), icon("chevron-right")];
    let labels = h.all(Role::Label);
    let mut result = Vec::new();
    for arrow in labels.iter().filter(|e| {
        area.contains(e.center().0, e.center().1)
            && markers.iter().any(|s| Some(s.as_str()) == e.name())
    }) {
        let (x, y) = arrow.center();
        if let Some(title) = labels
            .iter()
            .filter(|e| {
                area.contains(e.center().0, e.center().1)
                    && e.center().0 > x
                    && (e.center().1 - y).abs() <= 5.
            })
            .min_by(|a, b| a.rect().x.total_cmp(&b.rect().x))
        {
            result.push(title.name().unwrap().to_owned());
        }
    }
    result
}
fn compare(query: &str, installed: bool, workspace: bool, expected: &[&str], id: &str) {
    let (_ws, h, _) = search(query, installed, workspace, false);
    let actual = panes(&h);
    assert!(
        actual == expected,
        "[{id}] extension panes for {query:?} {actual:?}"
    );
}
#[test]
fn empty_profile_default_extension_panes() {
    compare(
        "",
        false,
        true,
        &["Installed", "Popular", "Recommended"],
        "RK-4200",
    );
}
#[test]
fn installed_profile_default_extension_panes() {
    compare("", true, true, &["Installed", "Recommended"], "RK-4201");
}
#[test]
#[ignore = "explicit difference suite"]
fn sort_name_keeps_both_default_extension_panes() {
    compare(
        "@sort:name",
        true,
        true,
        &["Installed", "Recommended"],
        "RK-4202",
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn sort_update_date_only_shows_installed_pane() {
    compare("@sort:updateDate", true, true, &["Installed"], "RK-4203");
}
#[test]
#[ignore = "explicit difference suite"]
fn plain_extension_query_opens_the_marketplace() {
    compare("yaml", true, true, &["Marketplace"], "RK-4204");
}
#[test]
#[ignore = "explicit difference suite"]
fn popular_extension_query_opens_the_marketplace() {
    compare("@popular", true, true, &["Marketplace"], "RK-4205");
}
#[test]
#[ignore = "explicit difference suite"]
fn category_query_opens_the_marketplace() {
    compare("category:themes", true, true, &["Marketplace"], "RK-4206");
}
#[test]
fn installed_extension_query_limits_the_panes() {
    compare("@installed", true, true, &["Installed"], "RK-4207");
}
#[test]
fn installed_query_with_text_keeps_its_pane() {
    compare("@installed yaml", true, true, &["Installed"], "RK-4208");
}
#[test]
#[ignore = "explicit difference suite"]
fn enabled_extension_query_shows_enabled_pane() {
    compare("@enabled", true, true, &["Enabled"], "RK-4209");
}
#[test]
#[ignore = "explicit difference suite"]
fn disabled_extension_query_shows_disabled_pane() {
    compare("@disabled", true, true, &["Disabled"], "RK-4210");
}
#[test]
#[ignore = "explicit difference suite"]
fn outdated_extension_query_shows_updates() {
    compare("@outdated", true, true, &["Available Updates"], "RK-4211");
}
#[test]
#[ignore = "explicit difference suite"]
fn updates_query_shows_available_and_recent() {
    compare(
        "@updates",
        true,
        true,
        &["Available Updates", "Recently Updated"],
        "RK-4212",
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn builtin_query_groups_features_themes_and_languages() {
    compare(
        "@builtin",
        true,
        true,
        &["Features", "Themes", "Programming Languages"],
        "RK-4213",
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn builtin_text_query_uses_one_builtin_pane() {
    compare("@builtin json", true, true, &["Builtin"], "RK-4214");
}
#[test]
#[ignore = "explicit difference suite"]
fn recommended_query_splits_workspace_and_other() {
    compare(
        "@recommended",
        true,
        true,
        &["Workspace Recommendations", "Other Recommendations"],
        "RK-4215",
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn recommended_query_without_workspace_omits_workspace_pane() {
    compare(
        "@recommended",
        true,
        false,
        &["Other Recommendations"],
        "RK-4216",
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn restart_query_shows_restart_required() {
    compare(
        "@restartrequired",
        true,
        true,
        &["Restart Required"],
        "RK-4217",
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn contributed_theme_query_shows_installed() {
    compare("@contribute:themes", true, true, &["Installed"], "RK-4218");
}
#[test]
#[ignore = "explicit difference suite"]
fn ordinary_workspace_unsupported_query_has_the_restricted_mode_panes() {
    compare(
        "@workspaceUnsupported",
        true,
        true,
        &["Disabled in Restricted Mode", "Limited in Restricted Mode"],
        "RK-4219",
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn empty_available_updates_pane_collapses_to_one_header() {
    let (_ws, mut h, _) = search("@updates", false, false, false);
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let actual = panes(&h);
    assert!(
        actual == ["Available Updates", "Recently Updated"],
        "[RK-4220] empty updates pane headers {actual:?}"
    );
    let available = label(&h, side, "Available Updates");
    let recent = label(&h, side, "Recently Updated");
    assert_eq!(recent.y - available.y, 28.);
    h.click_at(center(available));
    h.settle();
    assert!(label(&h, side, "Recently Updated").y > recent.y);
}
#[test]
fn offline_extension_icon_arrives_in_the_gallery_row() {
    let (_ws, mut h, transport) = search("", false, true, true);
    wait_for(&mut h, |app| {
        app.extensions.icon_cache.get_list_icon("pub.ext").is_some()
    });
    assert!(
        transport
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|url| url.ends_with("/fixture.svg"))
    );
    let side = h.app.last_layout.side_bar_rect.unwrap();
    assert!(texts(&h, side).contains(&"Extension".to_owned()));
    let name = label(&h, side, "Extension");
    let frame = h.snapshot();
    let painted = (name.y as usize..name.bottom() as usize).any(|y| {
        (side.x as usize..name.x as usize)
            .any(|x| frame.pixels[y * frame.width as usize + x] & 0xffffff == 0xff00ff)
    });
    assert!(
        painted,
        "[RK-4221] decoded gallery icon did not reach the sidebar row"
    );
}
