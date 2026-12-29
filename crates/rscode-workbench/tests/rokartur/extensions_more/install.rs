use super::support::{Desktop, Fixture, center, fixture, label};
use super::{Gallery, fence, labels, row, sidebar};
use rscode_vsix::ExtensionRegistry;
use serde_json::json;

fn click_install(h: &mut Desktop) {
    let side = h.app.last_layout.side_bar_rect.unwrap();
    assert!(h.app.extensions.installed.is_empty());
    h.click_at(center(label(h, side, "Install")));
    h.settle();
    fence(h);
}
fn disk(ws: &Fixture) -> Vec<String> {
    ExtensionRegistry::new(ws.0.join("extensions"))
        .list_installed()
        .unwrap()
        .iter()
        .map(|e| format!("{}@{}", e.id.dir_key(), e.version))
        .collect()
}
fn text(h: &Desktop) -> String {
    labels(h, h.app.last_layout.bounds).join(" ")
}

#[test]
#[ignore = "explicit difference suite"]
fn ext9_first_unverified_install() {
    let ws = fixture();
    let entry = row("MS-CEINTL.pack", "Deutsch Language Pack");
    let gallery = Gallery::new(vec![entry]);
    let mut h = sidebar(&ws, gallery.clone(), json!({}));
    assert!(disk(&ws).is_empty());
    assert_eq!(
        h.app.extensions.marketplace_rows[0].title,
        "Deutsch Language Pack"
    );
    click_install(&mut h);
    let screen = text(&h);
    let packages = disk(&ws);
    let download = gallery.downloads();
    assert!(
        screen.contains(r#"Do you trust the publisher "MS-CEINTL"?"#) && packages.is_empty(),
        "[RK-8601] First unverified MS-CEINTL install expected publisher consent before installation, downloads={download:?}, disk={packages:?}"
    );
    assert!(screen.contains("Deutsch Language Pack"));
    assert!(screen.contains("not verified"));
    assert!(screen.contains("Proceed only if you trust the publisher."));
}

#[test]
#[ignore = "explicit difference suite"]
fn ext9_cross_publisher_pack_consent() {
    let ws = fixture();
    let mut root = row("alpha.pack", "Deutsch Language Pack");
    root["publisherDisplayName"] = json!("Alpha");
    root["publisherDomain"] = json!({"link":"https://example.com","verified":true});
    root["extensionPack"] = json!(["beta.one", "gamma.two"]);
    root["bundledExtensions"] = json!([
        {"namespace":"beta","name":"one"},{"namespace":"gamma","name":"two"}
    ]);
    let mut beta = row("beta.one", "Beta Member");
    beta["publisherDisplayName"] = json!("Beta");
    beta["publisherDomain"] = json!({"link":"https://example.com","verified":false});
    let mut gamma = row("gamma.two", "Gamma Member");
    gamma["publisherDisplayName"] = json!("Gamma Inc.");
    let gallery = Gallery::new(vec![root, beta, gamma]);
    let mut h = sidebar(&ws, gallery.clone(), json!({}));
    assert_eq!(h.app.extensions.marketplace_rows.len(), 3);
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let button = h
        .all(cpui_test::Role::Label)
        .into_iter()
        .filter(|e| e.name() == Some("Install") && side.contains(e.center().0, e.center().1))
        .map(|e| e.center())
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    h.click_at(button);
    h.settle();
    fence(&mut h);
    let screen = text(&h);
    let packages = disk(&ws);
    assert!(
        screen.contains(r#"Do you trust the publisher "Alpha" and 2 others?"#)
            && screen.contains("Beta")
            && screen.contains("Gamma Inc.")
            && screen.contains("verified ownership")
            && packages.is_empty(),
        "[RK-8602] alpha.pack expected consent naming two other publishers and verified ownership, disk={packages:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn ext9_disabled_store_drops_hits() {
    let ws = fixture();
    let gallery = Gallery::new(vec![row("a.yaml", "YAML")]);
    let mut h = sidebar(&ws, gallery, json!({}));
    assert_eq!(h.app.extensions.marketplace_rows[0].dir_key, "a.yaml");
    h.app
        .apply_settings_jsonc(
            Some(r#"{"extensions.stores":[{"id":"open-vsx","enabled":false}]}"#),
            None,
        )
        .unwrap();
    h.frame();
    h.settle();
    let ids = h
        .app
        .extensions
        .marketplace_rows
        .iter()
        .map(|r| r.dir_key.as_str())
        .collect::<Vec<_>>();
    assert!(
        ids.is_empty(),
        "[RK-8606] Disabling open-vsx in extensions.stores retained gallery hits {ids:?}"
    );
}
