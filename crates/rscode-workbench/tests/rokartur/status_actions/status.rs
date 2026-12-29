use super::support::{Desktop, Fixture, center, icon, label};
use super::{bar, file, labels};
use cpui::Rect;
use cpui_test::Role;
use rscode_workbench::ExtensionStatusBarItem;
use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
use std::time::Duration;

fn language() -> (Fixture, Desktop, Rect) {
    let (ws, mut h) = file("a.rs", "fn main() {}\n");
    assert!(h.app.preview_theme("dark-modern"));
    h.frame();
    h.settle();
    let glyph = label(&h, bar(&h), &icon("bracket"));
    let lang = label(&h, bar(&h), "Rust");
    assert!(glyph.right() <= lang.x);
    (ws, h, glyph)
}

fn paint(h: &Desktop, glyph: Rect) -> u32 {
    let image = h.snapshot();
    let x = (glyph.x - 1.) as usize;
    let y = center(glyph).1 as usize;
    image.pixels[y * image.width as usize + x] & 0xffffff
}
#[test]
fn compact_language_status_tracks_pointer_separately() {
    let (_ws, mut h, glyph) = language();
    let at_rest = paint(&h, glyph);
    h.move_to(center(glyph));
    h.settle();
    assert_ne!(paint(&h, glyph), at_rest);
    h.move_to(center(label(&h, bar(&h), "Rust")));
    h.settle();
    assert_eq!(paint(&h, glyph), at_rest);
}
#[test]
#[ignore = "explicit difference suite"]
fn compact_language_status_hover_stacks_its_colors() {
    let (_ws, mut h, glyph) = language();
    assert_eq!(paint(&h, glyph), 0x181818);
    h.move_to(center(glyph));
    h.settle();
    let color = paint(&h, glyph);
    assert!(
        color == 0x5a5a5a,
        "[RK-4600] Dark Modern compact status hover #{color:06x}"
    );
}
fn show_hover(h: &mut Desktop, glyph: Rect) {
    h.move_to(center(glyph));
    h.settle();
    h.advance(Duration::from_millis(1500));
    h.settle();
}
fn hover_labels(h: &Desktop) -> Vec<(String, Rect)> {
    let bar = bar(h);
    h.all(Role::Label)
        .into_iter()
        .filter(|e| {
            e.center().1 < bar.y && e.center().1 > bar.y - 170. && e.center().0 > bar.right() / 2.
        })
        .filter_map(|e| Some((e.name()?.to_owned(), e.rect())))
        .collect()
}
#[test]
fn combined_language_hover_appears_after_the_delay() {
    let (_ws, mut h, glyph) = language();
    let shown = |h: &Desktop| hover_labels(h).into_iter().any(|(name, _)| name == "Rust");
    h.move_to(center(glyph));
    h.settle();
    assert!(!shown(&h));
    h.advance(Duration::from_millis(1500));
    h.settle();
    assert!(shown(&h), "[RK-4601] no language hover after 1500ms");
}
fn pin(h: &Desktop) -> Option<Rect> {
    hover_labels(h)
        .into_iter()
        .find_map(|(name, r)| (name == icon("pin")).then_some(r))
}
#[test]
#[ignore = "explicit difference suite"]
fn language_status_hover_has_an_eighteen_pixel_pin() {
    let (_ws, mut h, glyph) = language();
    show_hover(&mut h, glyph);
    let width = pin(&h).map(|r| r.w);
    assert!(
        width == Some(18.),
        "[RK-4602] language status pin width {width:?}"
    );
}

fn item(id: &str, text: &str, tooltip: Option<&str>) -> ExtensionStatusBarItem {
    ExtensionStatusBarItem {
        plugin_id: "vscode.git".into(),
        item_id: id.into(),
        text: text.into(),
        tooltip: tooltip.map(str::to_owned),
        command: None,
    }
}
fn entries(items: Vec<ExtensionStatusBarItem>) -> (Fixture, Desktop) {
    let (ws, mut h) = file("a.txt", "text\n");
    h.app.ext_ui_mut().status_bar_items = items;
    h.frame();
    h.settle();
    (ws, h)
}
fn sync_items() -> (Fixture, Desktop) {
    entries(vec![
        item("status.scm.0", "$(sync~spin) 1", None),
        item("status.scm.1", "$(loading~spin)", None),
    ])
}
#[test]
#[ignore = "explicit difference suite"]
fn two_spinning_status_entries_render_distinct_codicons() {
    let (_ws, h) = sync_items();
    let content = labels(&h);
    let present = ["sync", "loading"].map(|s| content.iter().any(|v| v.contains(&icon(s))));
    assert!(
        present == [true, true],
        "[RK-4603] sync and loading glyphs rendered from spin modifiers {present:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn status_sync_without_modifier_draws_static_glyph() {
    let (_ws, mut h) = sync_items();
    h.app.ext_ui_mut().status_bar_items[0].text = "$(sync) 1".into();
    h.frame();
    h.settle();
    let content = labels(&h);
    assert!(
        content.iter().any(|v| v.contains(&icon("sync"))),
        "[RK-4604] static sync status entry lacks a sync glyph"
    );
}
#[test]
fn extension_status_entry_tooltip_preserves_plain_text() {
    let (_ws, mut h) = entries(vec![item("pub.ext.entry", "Mine", Some("Plain"))]);
    let entry = label(&h, bar(&h), "Mine");
    assert!(h.find(Role::Label, "Plain").is_none());
    show_hover(&mut h, entry);
    assert!(
        h.find(Role::Label, "Plain").is_some(),
        "[RK-4605] no plain text tooltip on extension status entry"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn extension_entry_context_menu_includes_management_and_hide() {
    let mut ext = item("pub.ext.entry", "Mine", None);
    ext.plugin_id = "pub.ext".into();
    let (_ws, mut h) = entries(vec![ext]);
    h.secondary_click_at(center(label(&h, bar(&h), "Mine")));
    h.settle();
    let menu = active_menu_entries()
        .into_iter()
        .filter_map(|entry| match entry {
            VscMenuEntry::Item {
                label,
                disabled: false,
                ..
            } => Some(label.to_string()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(menu.iter().any(|s| s == "Hide Status Bar"));
    let actions = [
        menu.iter().any(|s| s == "Manage Extension"),
        menu.iter()
            .any(|s| s == "Hide 'My Entry'" || s == "Hide 'Mine'"),
    ];
    assert!(
        actions == [true, true],
        "[RK-4606] extension management and hide actions present {actions:?}"
    );
}
