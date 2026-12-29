//! Compare actual PNG bytes through a timeline diff, and actual SVGs through
//! the CPU preview loader. No Git repository, media player or remote requests.
use super::{Desktop, Fixture, files, launch, run, support::wait_for, tab};
use cpui_test::Role;
use rscode_workbench::TabKind;
use rscode_workspace::{CommandId, NlsCatalog};
use std::{fs, path::Path};

const IMAGE: &str = "a.png";
const OLD: u32 = 0xE82973;
const NEW: u32 = 0x187A93;
fn png(rgb: u32) -> Vec<u8> {
    let [_, r, g, b] = rgb.to_be_bytes();
    cpui_render::png::encode(20, 20, &[r, g, b, 255].repeat(400))
}
fn pending_diff() -> (Fixture, Desktop) {
    let ws = files(IMAGE, png(NEW));
    let mut h = launch(&ws);
    h.app
        .open_timeline_diff_tab(Path::new(IMAGE), "HEAD", "", &png(OLD))
        .unwrap();
    (ws, h)
}
fn ink(h: &Desktop, name: &str) -> bool {
    let r = h.app.last_layout.editor_rect;
    h.all(Role::Label)
        .iter()
        .any(|e| r.contains(e.center().0, e.center().1) && e.name() == Some(name))
}
fn colored(h: &Desktop, x_start: f32, x_end: f32, rgb: u32) -> usize {
    let r = h.app.last_layout.editor_rect;
    let s = h.snapshot();
    let start = (r.x + r.w * x_start) as usize;
    let end = (r.x + r.w * x_end) as usize;
    (r.y as usize..r.bottom() as usize)
        .map(|y| {
            let i = y * s.width as usize;
            s.pixels[i + start..i + end]
                .iter()
                .filter(|p| **p & 0xffffff == rgb)
                .count()
        })
        .sum()
}

#[test]
#[ignore = "explicit difference suite"]
fn an_image_diff_shows_the_image_preview_of_each_side() {
    let (_ws, mut h) = pending_diff();
    h.settle();
    let diff = h.app.active_diff_tab().unwrap();
    assert!(!diff.inline_mode);
    assert_eq!(diff.left_title, "HEAD");
    assert_eq!(diff.right_title, "Working Tree");
    assert_eq!(tab(&h).breadcrumbs[0], IMAGE);
    let counts = [colored(&h, 0., 0.5, OLD), colored(&h, 0.5, 1., NEW)];
    assert!(
        counts.iter().all(|n| *n >= 4),
        "[RK-7350] A diff of two solid PNGs should draw the old color on the left and new color on the right, observed solid pixel counts {counts:?}"
    );
}

#[test]
fn an_image_diffs_open_in_text_editor_keeps_the_diff() {
    let (_ws, mut h) = pending_diff();
    h.settle();
    let original = tab(&h).clone();
    assert!(h.app.open_file(Path::new(IMAGE), false));
    h.settle();
    let group = h.app.editor_groups.active_group().unwrap();
    assert_eq!(group.tabs.len(), 2);
    assert_eq!(group.tabs[0].kind, original.kind);
    assert_eq!(group.tabs[0].id, original.id);
    assert_eq!(group.tabs[1].kind, TabKind::Text);
    assert_eq!(tab(&h).rel_path, Path::new(IMAGE));
    run(&mut h, CommandId::CLOSE_ACTIVE_EDITOR);
    assert_eq!(h.app.active_diff_tab().unwrap().left_title, "HEAD");
}

#[test]
#[ignore = "explicit difference suite"]
fn the_image_of_an_open_diff_opens_in_its_own_tab() {
    let (_ws, mut h) = pending_diff();
    h.settle();
    let prior = tab(&h).id;
    assert!(h.app.open_file(Path::new(IMAGE), true));
    h.settle();
    assert_ne!(tab(&h).id, prior);
    let tabs = &h.app.editor_groups.active_group().unwrap().tabs;
    assert!(
        tabs.len() == 2 && tabs[0].id == prior && tabs[1].kind != TabKind::Text,
        "[RK-7357] Opening the modified PNG should keep the diff and create an independent image preview, the group lacks this pair of tabs"
    );
}
fn svg(size: u32) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 10 10"><path fill="#187A93" d="M0 0H10V10H0Z"/></svg>"##
    )
}
fn preview(h: &mut Desktop, path: &str, side: bool) {
    let p = Path::new(path);
    assert!(h.app.open_file(p, false));
    assert!(h.app.open_preview_current(side));
    wait_for(h, |app| app.preview.svg_assets.contains_key(p));
    assert_eq!(tab(h).kind, TabKind::SvgPreview);
    assert!(h.app.preview.has_loaded_image(p));
}

#[test]
#[ignore = "explicit difference suite"]
fn an_image_diffs_status_and_zoom_follow_the_side_focused_last() {
    let ws = files("old.svg", svg(10));
    fs::write(ws.0.join("notes/new.svg"), svg(20)).unwrap();
    let mut h = launch(&ws);
    h.resize(1640., 850.);
    preview(&mut h, "old.svg", false);
    run(&mut h, CommandId::SPLIT_EDITOR);
    preview(&mut h, "new.svg", false);
    for (name, size) in [("old.svg", 10), ("new.svg", 20)] {
        let img = h.app.preview.svg_assets[Path::new(name)].as_ref().unwrap();
        assert_eq!((img.dims.width, img.dims.height), (size, size));
        assert!(ink(&h, &img.dims_label));
    }
    let hit = |h: &mut Desktop, s: &str, second: bool| {
        let area = h.app.last_layout.editor_rect;
        let p = h
            .all(Role::Label)
            .into_iter()
            .find(|e| {
                e.name() == Some(s)
                    && area.contains(e.center().0, e.center().1)
                    && ((e.center().0 > area.x + area.w / 2.) == second)
            })
            .unwrap()
            .center();
        h.click_at(p);
        h.settle();
    };
    hit(&mut h, "+", true);
    hit(&mut h, "+", true);
    assert!(ink(&h, "200%"));
    hit(&mut h, "-", false);
    hit(&mut h, "-", false);
    assert!(
        ink(&h, "50%") && ink(&h, "200%"),
        "[RK-7353] Changing zoom on the original should leave the modified preview at 200% and original at 50%, the two SVG panes use one zoom value"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn preview_translates_controls_and_escapes_the_image_name_and_script_text() {
    let name = "A&B{0}.svg";
    let ws = files(name, svg(20));
    let mut h = launch(&ws);
    let module = "vs/workbench/contrib/mediaPreview/browser/mediaPreviewStatusBar";
    let pack = NlsCatalog::from_contents("pl", [(module, [("imagePreview.zoomPercent", "% {0}")])]);
    h.app.set_nls_catalog(pack.into());
    preview(&mut h, name, false);
    assert!(ink(&h, name));
    h.app.preview.set_svg_zoom(125);
    h.frame();
    h.settle();
    assert!(ink(&h, "% 125") || ink(&h, "125%"));
    assert!(
        ink(&h, "% 125"),
        "[RK-7355] The Polish zoom template should display % 125 in the image toolbar, SVG preview ignored the catalog"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn previews_read_git_resources_and_show_git_lfs_pointers_as_a_message() {
    let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:4d7a\nsize 12345\n";
    assert_eq!(pointer.len(), 70);
    let ws = files("clip.mp4", pointer);
    let mut h = launch(&ws);
    assert!(h.app.open_file(Path::new("clip.mp4"), true));
    h.settle();
    let warning = "The video file is stored with Git LFS and is not available for preview.";
    let canvas = h.app.collect_visible_canvas_ink_boxes();
    let raw = canvas.iter().any(|(_, s)| s == "sha256:4d7a");
    assert!(raw || ink(&h, warning));
    assert!(
        ink(&h, warning) && !raw,
        "[RK-7356] The upstream 70-byte MP4 pointer should show the Git LFS preview warning, the file opened without that message"
    );
}
