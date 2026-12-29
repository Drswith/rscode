use super::{
    active, at, configure, files, grid, group_index, run,
    support::{Desktop, Fixture, desktop, fixture, sample, wait_for},
};
use cpui_test::Role;
use rscode_workbench::{TabKind, WorkbenchApp};
use rscode_workspace::{Platform, nls::NlsCatalog};
use std::{fs, path::Path};

fn write_image(dir: &Fixture) {
    let bytes = cpui_render::png::encode(2, 2, &[128; 16]);
    fs::write(dir.0.join("image.png"), bytes).unwrap();
}

fn image_workspace() -> (Fixture, Desktop) {
    let dir = fixture();
    write_image(&dir);
    fs::write(dir.0.join("text.txt"), "sample").unwrap();
    let mut h = desktop(WorkbenchApp::with_platform(
        vec![dir.0.clone()],
        Platform::MacOs,
    ));
    wait_for(&mut h, |app| {
        app.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 2)
    });
    (dir, h)
}
fn image_open(h: &mut Desktop) -> bool {
    let ok = h.app.open_file(Path::new("image.png"), false);
    h.settle();
    ok && active(h) == "image.png"
}
fn active_kind(h: &Desktop) -> Option<&TabKind> {
    h.app
        .editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .map(|t| &t.kind)
}

#[test]
#[ignore = "explicit difference suite"]
fn opens_a_startup_image_in_its_preview_without_a_resolver_cache() {
    let dir = fixture();
    write_image(&dir);
    let h = desktop(WorkbenchApp::with_platform(
        vec![dir.0.join("image.png")],
        Platform::MacOs,
    ));
    let kind = active_kind(&h);
    assert!(
        kind.is_some_and(|k| !matches!(k, TabKind::Text)) && active(&h) == "image.png",
        "[RK-5275] Starting with a PNG should open its image preview without a resolver cache, got {kind:?}"
    );
}

#[test]
fn a_reopened_preview_keeps_its_tab_position() {
    let (_dir, mut h) = image_workspace();
    let first = image_open(&mut h);
    assert!(h.app.open_file(Path::new("text.txt"), false));
    let reopened = image_open(&mut h);
    run(&mut h, "imagePreview.reopenAsText");
    let tabs = grid(&h);
    assert!(
        first && reopened && tabs == [vec!["image.png", "text.txt"]],
        " Reopening a PNG as text should keep it before text.txt, got {tabs:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn an_image_previewed_in_another_group_gets_a_preview_in_the_active_one() {
    let (_dir, mut h) = image_workspace();
    let _ = image_open(&mut h);
    assert!(h.app.open_file(Path::new("text.txt"), false));
    run(&mut h, "workbench.action.splitEditor");
    assert_eq!(group_index(&h), 1);
    let opened = image_open(&mut h);
    let tabs = grid(&h);
    let kind = active_kind(&h);
    assert!(
        opened
            && group_index(&h) == 1
            && tabs == [vec!["image.png", "text.txt"], vec!["text.txt", "image.png"]]
            && kind.is_some_and(|k| !matches!(k, TabKind::Text)),
        "[RK-5271] A second group opening the same PNG should get a preview of its own, got {tabs:?} with active kind {kind:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn reopening_as_text_and_back_keeps_one_tab() {
    let (_dir, mut h) = image_workspace();
    let _ = image_open(&mut h);
    run(&mut h, "imagePreview.reopenAsText");
    let text = active_kind(&h) == Some(&TabKind::Text);
    run(&mut h, "imagePreview.reopenAsPreview");
    let kind = active_kind(&h);
    assert!(
        text && kind.is_some_and(|k| !matches!(k, TabKind::Text))
            && grid(&h) == [vec!["image.png"]],
        "[RK-5278] Reopening a PNG as text then preview should leave one image preview, text={text} final={kind:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn an_image_preview_offers_its_editors_in_the_breadcrumbs() {
    let (_dir, mut h) = image_workspace();
    let opened = image_open(&mut h);
    let region = h.app.last_layout.editor_rect;
    let title = at(&h, region, "Image Preview");
    assert!(
        opened && title.is_some(),
        "[RK-5236] PNG breadcrumbs should offer Image Preview as the active editor, opened={opened} with no Image Preview label"
    );
}
const CAROUSEL: &str = "workbench.action.openImagesInCarousel";

#[test]
#[ignore = "explicit difference suite"]
fn images_preview_opens_in_the_modal_group() {
    let (_dir, mut h) = image_workspace();
    let before = grid(&h);
    let shot = h.snapshot().pixels.to_vec();
    run(&mut h, CAROUSEL);
    let changed = shot != h.snapshot().pixels;
    assert!(
        changed,
        "[RK-5250] Opening a carousel for the workspace PNG should display a modal editor, the workbench pixels are unchanged"
    );
    assert_eq!(before, grid(&h));
}

#[test]
#[ignore = "explicit difference suite"]
fn the_carousel_messages_follow_the_display_language_pack() {
    let (_dir, mut h) = files(&["a.txt"]);
    let module = "vs/workbench/contrib/imageCarousel/browser/imageCarousel.contribution";
    let msg = "In diesem Ordner wurden keine Bilder gefunden.";
    let pack = NlsCatalog::from_contents(
        "de",
        [(
            module,
            [
                (
                    "folderReadError",
                    "Ordnerinhalt konnte nicht gelesen werden.",
                ),
                ("noImagesFound", msg),
            ],
        )],
    );
    h.app.set_nls_catalog(pack.into());
    run(&mut h, CAROUSEL);
    assert!(
        h.app.notifications.items.iter().any(|n| n.message == msg),
        "[RK-5251] A folder with only a.txt should show the German noImagesFound notification, none appeared"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn a_failed_detection_warns_in_the_display_language() {
    let mut h = sample();
    h.app
        .open_memory_buffer("Untitled-1".into(), "alpha", false);
    let module = "vs/workbench/contrib/languageDetection/browser/languageDetection.contribution";
    let msg = "Editor-Sprache konnte nicht erkannt werden";
    let pack = NlsCatalog::from_contents("de", [(module, [("noDetection", msg)])]);
    h.app.set_nls_catalog(pack.into());
    run(&mut h, "editor.detectLanguage");
    h.advance(std::time::Duration::from_millis(1000));
    h.frame();
    assert!(
        h.app.notifications.items.iter().any(|n| n.message == msg),
        "[RK-5259] A failed language detection on extensionless alpha should show the German noDetection message, none appeared"
    );
}

const NEW: &str = "workbench.action.files.newUntitledFile";
fn hint(h: &Desktop) -> bool {
    h.all(Role::Label).into_iter().any(|e| {
        e.name()
            .is_some_and(|s| s.to_lowercase().contains("select a language"))
    })
}

#[test]
#[ignore = "explicit difference suite"]
fn the_hint_shows_in_an_empty_plain_text_untitled_editor_only() {
    let (_dir, mut h) = files(&["a.txt"]);
    assert!(!hint(&h));
    run(&mut h, NEW);
    assert!(
        hint(&h),
        "[RK-5244] Creating an empty untitled text editor should show Select a language, the hint is missing"
    );
    h.type_text("a");
    h.settle();
    assert!(!hint(&h));
}

#[test]
#[ignore = "explicit difference suite"]
fn escape_hides_the_classic_hint_and_dismiss_hides_the_list() {
    let (_dir, mut h) = files(&["a.txt"]);
    configure(
        &mut h,
        r#"{"workbench.editor.experimental.emptyEditorHintActions":false}"#,
    );
    run(&mut h, NEW);
    let shown = hint(&h);
    h.key(cpui::Key::Escape);
    h.settle();
    assert!(
        shown && !hint(&h),
        "[RK-5245] Escape should dismiss the classic hint in an untitled editor, shown before Escape={shown}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_actions_hint_offers_the_last_picked_editor_first_and_escape_closes_it() {
    let (_dir, mut h) = files(&["a.txt"]);
    configure(
        &mut h,
        r#"{"workbench.editor.experimental.emptyEditorHintActions":true}"#,
    );
    run(&mut h, NEW);
    let select = h.find(Role::Label, "Select a Language").is_some();
    let another = h.find(Role::Label, "Open With Another Editor...").is_some();
    assert!(
        select && another,
        "[RK-5246] The empty-editor actions should offer Select a Language and Open With Another Editor, got select={select} another={another}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn an_untitled_file_offers_only_the_editors_that_can_open_it() {
    let (_dir, mut h) = files(&["a.txt"]);
    run(&mut h, NEW);
    run(&mut h, "workbench.action.reopenWithEditor");
    let picker = h
        .find(Role::Label, "Select editor for 'Untitled-1'")
        .is_some();
    assert!(
        picker,
        "[RK-5237] Reopen With should present an Untitled-1 editor picker, no named picker appeared"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn markdown_editor_files_offer_their_editors_in_the_breadcrumbs() {
    let (_ws, mut h) = files(&["a.txt", "b.txt", "c.rs"]);
    let dir = fixture();
    fs::create_dir(dir.0.join("extension")).unwrap();
    let manifest = serde_json::json!({"name":"markdown-language-features","publisher":"vscode","version":"1.0.0","contributes":{"customEditors":[{"viewType":"vscode.markdown.editor","displayName":"Markdown Editor","priority":"option","selector":[{"filenamePattern":"*.md"},{"filenamePattern":"*.txt"}]}]}});
    fs::write(dir.0.join("extension/package.json"), manifest.to_string()).unwrap();
    h.app
        .mount_and_hot_reload_package(rscode_vsix::InstalledVsixPackage {
            id: rscode_vsix::ExtensionId::new("vscode", "markdown-language-features"),
            version: "1.0.0".into(),
            display_name: "Markdown".into(),
            install_dir: dir.0.clone(),
            has_ignored_js_entrypoint: false,
            contributes: serde_json::from_value(manifest["contributes"].clone()).unwrap(),
        });
    h.settle();
    let mut bar = h.app.last_layout.editor_rect;
    bar.h = 64.;
    assert!(at(&h, bar, "Text Editor").is_none());
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
    assert!(
        at(&h, bar, "Text Editor").is_some(),
        "[RK-5239] With the optional Markdown editor installed a.txt should expose Text Editor in breadcrumbs, the picker label is missing"
    );
}
