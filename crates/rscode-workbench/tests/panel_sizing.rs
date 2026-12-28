//! A hidden panel caches the first viewport. A visible panel drags from its actual sash.
use cpui::Shortcut;
use cpui_test::{Harness, Setup};
use rscode_workbench::{DEFAULT_PANEL_HEIGHT, WorkbenchApp, WorkspaceSession, save_session};
use rscode_workspace::Platform;

#[test]
fn first_resize_preserves_grid_height_and_drag_uses_the_clipped_card() {
    let dir = std::env::temp_dir().join(format!("rscode-panel-size-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let session = dir.join("session.json");
    let start = |height: u32, explicit: Option<f32>, settings: &str| {
        let mut fonts = cpui_test::fonts();
        let mut app = WorkbenchApp::with_options(
            vec![dir.clone()],
            Platform::MacOs,
            None,
            Some(session.clone()),
            false,
        );
        app.apply_settings_jsonc(Some(settings), None).unwrap();
        if let Some(size) = explicit {
            app.panel_height = size;
        }
        app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
        let mut h = Harness::with(
            Setup::new()
                .size(1280, height as f32)
                .fonts(fonts)
                .motion(false),
            app,
        );
        h.settle();
        h.resize(1280, 800);
        h.shortcut(Shortcut::parse("ctrl-`").unwrap());
        h.settle();
        h
    };
    let mut h = start(897, None, "{}");
    let card = h.app.last_layout.panel_rect.unwrap();
    assert_eq!((card.y, card.h), (477., 291.));
    h.resize(1280, 420);
    h.settle();
    let short = h.app.last_layout.panel_rect.unwrap();
    assert!(short.h < card.h);
    assert_eq!(h.app.panel_height, card.h);
    let seam = short.y - h.app.last_layout.gap / 2.;
    h.drag_at((800., seam), (800., seam + 12.));
    h.settle();
    assert_eq!(h.app.panel_height, short.h - 12.);
    h.resize(1280, 800);
    h.settle();
    assert_eq!(h.app.last_layout.panel_rect.unwrap().h, short.h - 12.);
    drop(h);
    assert_eq!(
        start(800, None, "{}").app.panel_height,
        DEFAULT_PANEL_HEIGHT
    );
    assert_eq!(start(870, None, "{}").app.panel_height, 282.);
    assert_eq!(start(870, Some(290.), "{}").app.panel_height, 290.);
    let classic = start(897, None, r#"{"workbench.experimental.modernUI":false}"#);
    let card = classic.app.last_layout.panel_rect.unwrap();
    assert_eq!((card.y, card.h), (479., 299.));
    drop(classic);
    let spaced = start(
        897,
        None,
        r#"{"workbench.sizeCustomizations":{"panels.spacing":8}}"#,
    );
    let card = spaced.app.last_layout.panel_rect.unwrap();
    assert_eq!((card.y, card.h), (481., 287.));
    drop(spaced);
    save_session(&session, &WorkspaceSession::default()).unwrap();
    assert_eq!(
        start(870, None, "{}").app.panel_height,
        DEFAULT_PANEL_HEIGHT
    );
    std::fs::remove_dir_all(dir).unwrap();
}
