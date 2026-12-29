//! A hidden panel caches the first viewport. A visible panel drags from its actual sash.
use cpui::Shortcut;
use cpui_test::{Harness, Setup};
use rscode_workbench::{
    ActivityBarLocation, DEFAULT_PANEL_HEIGHT, PanelAlignment, PanelLocation, SideBarLocation,
    WorkbenchApp, WorkspaceSession, save_session,
};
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
    assert!(h.app.side_bar_visible);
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
    assert_eq!(start(800, None, "{}").app.panel_height, 800. / 3. - 8.);
    assert_eq!(start(870, None, "{}").app.panel_height, 282.);
    assert_eq!(start(870, Some(290.), "{}").app.panel_height, 290.);
    let compact = start(897, None, r#"{"window.density.layout":"compact"}"#);
    assert_eq!(compact.app.last_layout.panel_rect.unwrap().h, 299.);
    drop(compact);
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

#[test]
fn folderless_desktop_measures_the_first_logical_viewport_once() {
    let mut app = WorkbenchApp::with_options(Vec::new(), Platform::MacOs, None, None, true);
    assert!(!app.side_bar_visible);
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(
        Setup::new()
            .size(1024, 768)
            .scale(2.)
            .fonts(fonts)
            .motion(false),
        app,
    );
    h.settle();
    assert_eq!(h.app.panel_height, 248.);
    assert_eq!(h.app.last_layout.editor_rect.x, 52.);
    h.resize(1280, 900);
    h.settle();
    assert_eq!(h.app.panel_height, 248.);
}

#[test]
fn docking_preserves_grid_sizes_and_keeps_the_sash_out_of_panel_content() {
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    app.panel_visible = true;
    app.panel_height = 241.;
    app.panel_width = 327.;
    app.side_bar_width = 263.;
    app.activity_bar_location = ActivityBarLocation::Top;
    app.auxiliary_bar_visible = true;
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    let bottom = h.app.last_layout.panel_rect.unwrap();
    assert_eq!((bottom.x, bottom.right()), (267., 980.));
    let point = (bottom.x + 1., bottom.y + 12.);
    h.drag_at(point, (point.0 - 42., point.1));
    h.settle();
    assert_eq!(h.app.side_bar_width, 263.);

    h.app.activity_bar_location = ActivityBarLocation::Default;
    h.app.auxiliary_bar_visible = false;
    for (dock, x, width) in [
        (PanelLocation::Right, 957., 319.),
        (PanelLocation::Left, 315., 323.),
        (PanelLocation::Top, 315., 961.),
    ] {
        h.app.panel_location = dock;
        h.settle();
        let panel = h.app.last_layout.panel_rect.unwrap();
        assert_eq!((panel.x, panel.w), (x, width));
    }
    let top = h.app.last_layout.panel_rect.unwrap();
    assert_eq!(top.h, bottom.h + 8.);
    let seam = top.bottom() + 2.;
    h.drag_at((800., seam), (800., seam + 15.));
    h.settle();
    assert_eq!(h.app.last_layout.panel_rect.unwrap().h, top.h + 15.);
    h.app.panel_location = PanelLocation::Bottom;
    h.app.panel_alignment = PanelAlignment::Justify;
    h.app.side_bar_location = SideBarLocation::Right;
    h.settle();
    let panel = h.app.last_layout.panel_rect.unwrap();
    assert_eq!(panel.h, bottom.h + 15.);
    assert_eq!(panel.right(), h.app.last_layout.activity_bar_rect.unwrap().x - 4.);
    assert_eq!(h.app.panel_width, 327.);
}
