//! Compare the tab labels the accessibility tree actually exposes.
use super::support::{Fixture, desktop, fixture};
use super::{Desktop, configure};
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
const SHORT: &str = "short.ts";
const NORMAL: &str = "a-normal-filename-with-details.ts";
const LONG: &str = "an-exceptionally-long-filename-with-more-details-with-more-details-with-more-details-with-more-details.ts";
fn tabs(files: &[&str]) -> (Fixture, Desktop) {
    let ws = fixture();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![ws.0.clone()],
        Platform::MacOs,
    ));
    for name in files {
        h.app.open_memory_buffer((*name).into(), "text", false);
    }
    h.settle();
    assert_eq!(
        h.app.editor_groups.active_group().unwrap().tabs.len(),
        files.len()
    );
    (ws, h)
}
fn rows(h: &Desktop) -> Vec<(String, cpui::Rect)> {
    let mut area = h.app.last_layout.editor_rect;
    area.h = 300.;
    h.all(Role::Label)
        .iter()
        .filter_map(|e| {
            let (x, y) = e.center();
            area.contains(x, y)
                .then(|| (e.name().unwrap_or_default().to_owned(), e.rect()))
        })
        .collect()
}
fn strip(h: &Desktop) -> Vec<String> {
    let r = h.app.last_layout.editor_rect;
    rows(h)
        .into_iter()
        .filter(|(_, b)| b.y + b.h / 2. < r.y + 34.)
        .map(|(label, _)| label)
        .collect()
}
fn disambiguate(files: &[&str], expected: &[&str], id: &str, short: bool) {
    let (_ws, mut h) = tabs(files);
    h.resize(1440., 800.);
    h.settle();
    if short {
        configure(&mut h, r#"{"workbench.editor.labelFormat":"short"}"#);
    }
    let labels = strip(&h);
    let name = files[0].rsplit('/').next().unwrap();
    assert_eq!(
        labels.iter().filter(|s| *s == name).count(),
        2,
        "both tabs must be visible: {labels:?}"
    );
    let found: Vec<_> = labels
        .iter()
        .filter(|s| expected.contains(&s.as_str()))
        .map(String::as_str)
        .collect();
    assert!(
        found == expected,
        "[{id}] expected tab descriptions {expected:?}, got {found:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn repeated_tabs_describe_their_folders() {
    disambiguate(
        &["demo/Cargo.toml", "lib/Cargo.toml", "src/main.rs"],
        &["demo", "lib"],
        "RK-527",
        false,
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn tab_descriptions_keep_the_distinct_middle_of_the_path() {
    disambiguate(
        &["crates/one/src/mod.rs", "crates/two/src/mod.rs"],
        &["…/one/…", "…/two/…"],
        "RK-528",
        false,
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn tab_descriptions_mark_the_root_with_a_dot() {
    disambiguate(
        &["Cargo.toml", "demo/Cargo.toml"],
        &["./", "demo"],
        "RK-529",
        false,
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn short_tab_labels_show_a_description_for_every_file() {
    disambiguate(
        &["demo/Cargo.toml", "lib/Cargo.toml", "src/main.rs"],
        &["demo", "lib", "src"],
        "RK-530",
        true,
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn wrap_tabs_grows_the_tab_strip() {
    let names: Vec<_> = (0..12)
        .map(|i| format!("file-with-a-long-name-{i}.txt"))
        .collect();
    let (_ws, mut h) = tabs(&names.iter().map(String::as_str).collect::<Vec<_>>());
    // Exclude the active filename, which is repeated in the breadcrumbs.
    let before = super::caret(&h).y;
    configure(&mut h, r#"{"workbench.editor.wrapTabs":true}"#);
    let mut tops: Vec<_> = rows(&h)
        .into_iter()
        .filter(|(label, _)| names[..11].contains(label))
        .map(|(_, r)| r.y.round() as i32)
        .collect();
    tops.sort_unstable();
    tops.dedup();
    assert!(
        tops.len() > 1 && super::caret(&h).y > before,
        "[RK-531] expected multiple tab rows, got {}",
        tops.len()
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn active_last_tab_is_visible_in_a_long_strip() {
    let names: Vec<_> = (0..30).map(|i| format!("file-{i:02}.txt")).collect();
    let (_ws, h) = tabs(&names.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(h.app.editor_groups.active_group().unwrap().active_tab, 29);
    assert!(
        strip(&h).contains(&names[29]),
        "[RK-532] active tab 29 outside tab strip"
    );
}
#[test]
fn first_tab_returns_to_view_when_activated() {
    let names: Vec<_> = (0..30).map(|i| format!("file-{i:02}.txt")).collect();
    let (_ws, mut h) = tabs(&names.iter().map(String::as_str).collect::<Vec<_>>());
    h.app.editor_groups.active_group_mut().unwrap().active_tab = 0;
    h.settle();
    assert!(strip(&h).contains(&names[0]));
}
#[test]
#[ignore = "explicit difference suite"]
fn hidden_tabs_move_editor_actions_to_title_bar() {
    let (_ws, mut h) = tabs(&["a.txt"]);
    configure(&mut h, r#"{"workbench.editor.showTabs":"none"}"#);
    let action = h
        .app
        .group_more_button_rect_for_test(h.app.editor_groups.active_group_id);
    assert!(
        action.is_some_and(|rect| rect.y < 35.),
        "[RK-533] editor actions missing from the title bar with hidden tabs"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn zen_mode_hides_the_single_title_when_configured() {
    let (_ws, mut h) = tabs(&["a.txt"]);
    configure(
        &mut h,
        r#"{"workbench.editor.showTabs":"single","zenMode.showTabs":"none","zenMode.fullScreen":false}"#,
    );
    assert!(strip(&h).contains(&"a.txt".to_string()));
    h.app.execute_command(rscode_workspace::CommandId(
        "workbench.action.toggleZenMode",
    ));
    h.settle();
    let visible = strip(&h).iter().any(|s| s == "a.txt");
    assert!(
        !visible,
        "[RK-534] single editor title stayed visible in zen mode"
    );
}
#[test]
fn preview_and_ordinary_tab_labels_preserve_their_widths() {
    let (_ws, mut h) = tabs(&[SHORT]);
    h.app.open_memory_buffer(NORMAL.into(), "", true);
    h.settle();
    assert!(h.app.editor_groups.active_group().unwrap().tabs[1].is_preview);
    let widths = |h: &Desktop| {
        [SHORT, NORMAL].map(|name| rows(h).iter().find(|(s, _)| s == name).unwrap().1.w)
    };
    let original = widths(&h);
    assert!(original[0] < original[1] && original[1] > 150. && original[1] < 400.);
    h.app.editor_groups.active_group_mut().unwrap().active_tab = 0;
    h.settle();
    assert_eq!(widths(&h), original);
}
#[test]
fn long_preview_label_retains_the_complete_accessible_name() {
    let (_ws, mut h) = tabs(&[SHORT]);
    h.resize(1700., 768.);
    h.settle();
    h.app.open_memory_buffer(LONG.into(), "", true);
    h.settle();
    assert!(h.app.editor_groups.active_group().unwrap().tabs[1].is_preview);
    assert!(strip(&h).iter().any(|title| title == LONG));
}
#[test]
#[ignore = "explicit difference suite"]
fn long_preview_label_fits_inside_the_maximum_tab() {
    let (_ws, mut h) = tabs(&[SHORT]);
    h.resize(1700., 768.);
    h.settle();
    h.app.open_memory_buffer(LONG.into(), "", true);
    h.settle();
    let label = rows(&h).into_iter().find(|(s, _)| s == LONG).unwrap().1;
    assert!(
        label.w <= 400.,
        "[RK-535] long preview label wider than the 400px tab cap"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn oversized_fit_tabs_wrap_onto_separate_rows() {
    let last = "MMMMMMMMMMMMMMMMMMMM.ts";
    let (_ws, mut h) = tabs(&[SHORT, LONG, last]);
    configure(
        &mut h,
        r#"{"workbench.editor.tabSizing":"fit","workbench.editor.wrapTabs":true}"#,
    );
    let rows = rows(&h);
    let positions =
        [SHORT, LONG, last].map(|name| rows.iter().find(|(s, _)| s == name).map(|(_, r)| r.y));
    let wrapped = matches!(positions,[Some(a),Some(b),Some(c)] if a<b&&b<c);
    assert!(
        wrapped,
        "[RK-536] oversized tabs did not wrap into three visible rows"
    );
}
