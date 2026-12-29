use super::support::{Desktop, Fixture, center, fixture, label, wait_for};
use super::{Gallery, labels, row, sidebar};
use rscode_workbench::vsc_ui::floating_menu::active_menu_rect;
use serde_json::{Value, json};

fn open_detail(entry: Value) -> (Fixture, Desktop, Vec<String>) {
    let ws = fixture();
    let title = entry["displayName"].as_str().unwrap().to_owned();
    let mut h = sidebar(&ws, Gallery::new(vec![entry]), json!({}));
    let side = h.app.last_layout.side_bar_rect.unwrap();
    h.click_at(center(label(&h, side, &title)));
    h.settle();
    wait_for(&mut h, |a| {
        a.extensions
            .detail_tabs
            .values()
            .any(|d| d.display_name == title && !d.loading_docs)
    });
    h.frame();
    h.settle();
    let screen = labels(&h, h.app.last_layout.editor_rect);
    assert!(screen.contains(&title));
    (ws, h, screen)
}

#[test]
#[ignore = "explicit difference suite"]
fn ext9_resource_link_visibility() {
    let collect = |link: &str| {
        let mut entry = row("pub.ext", "Package");
        entry["repository"] = json!("https://github.com/pub/ext");
        entry["detailLink"] = json!(link);
        let (_ws, _h, screen) = open_detail(entry);
        screen
            .into_iter()
            .filter(|s| matches!(s.as_str(), "Repository" | "Marketplace"))
            .collect::<Vec<_>>()
    };
    let linked = collect("https://open-vsx.org/extension/pub/ext");
    let linkless = collect("");
    assert!(
        linked == ["Repository", "Marketplace"] && linkless == ["Repository"],
        "[RK-8607] Gallery detail resource labels with and without a store page were {linked:?} and {linkless:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn ext9_detail_install_counts() {
    let mut seen = vec![];
    for count in [9_442_581, 999] {
        let mut entry = row("pub.ext", "Package");
        entry["downloadCount"] = json!(count);
        let (_ws, _h, screen) = open_detail(entry);
        seen.push(
            screen
                .iter()
                .any(|s| s.contains(if count == 999 { "999" } else { "9,442,581" })),
        );
    }
    assert!(
        seen == [true, true],
        "[RK-8608] Extension details did not display grouped 9,442,581 and ungrouped 999 download counts, visible={seen:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn ext9_detail_author_and_unsupported_contributions() {
    let mut entry = row("zed.toml", "TOML");
    entry["authors"] = json!(["Jane Doe <jane@example.com>", "Max"]);
    entry["provides"] = json!(["grammars", "slash-commands", "context-servers"]);
    let (_ws, _h, screen) = open_detail(entry);
    let authors = screen.iter().any(|s| s == "Jane Doe, Max");
    let missing = screen
        .iter()
        .any(|s| s == "Not available in RSCode: Context Servers, Slash Commands");
    assert!(
        authors && missing,
        "[RK-8609] Gallery details with Zed metadata showed cleaned author names={authors}, unsupported contributions={missing}"
    );
}

fn copy_info(link: &str) -> String {
    let ws = fixture();
    let mut entry = row("pub.ext", "Package");
    entry["publisherDisplayName"] = json!("Pub");
    entry["detailLink"] = json!(link);
    let mut h = sidebar(&ws, Gallery::new(vec![entry]), json!({}));
    let side = h.app.last_layout.side_bar_rect.unwrap();
    h.secondary_click_at(center(label(&h, side, "Package")));
    h.settle();
    let menu = active_menu_rect().unwrap();
    let copy = center(label(&h, menu, "Copy"));
    h.click_at(copy)
        .clipboard
        .unwrap()
        .lines()
        .last()
        .unwrap()
        .to_owned()
}
#[test]
#[ignore = "explicit difference suite"]
fn ext9_copy_info_last_line() {
    let page = "https://open-vsx.org/extension/pub/ext";
    let linked = copy_info(page);
    let linkless = copy_info("");
    assert!(
        linked == format!("Open VSX Link: {page}") && linkless == "Publisher: Pub",
        "[RK-8610] Copy extension info ended with {linked:?} for a linked item and {linkless:?} for a linkless item"
    );
}
