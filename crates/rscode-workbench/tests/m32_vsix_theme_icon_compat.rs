//! In-memory legacy theme activation and tree column compatibility.
mod m32_support;
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{IconThemeProvider, ResolvedFileIcon, SvgIconCache, VsCodeIconTheme};
use rscode_workbench::{ActivityView, WorkbenchApp};
use rscode_workspace::{SearchMatch, WorkspaceIndex, parse_porcelain_v2_z};

#[test]
fn legacy_colors_and_scoped_overrides() {
    let mut app = WorkbenchApp::new(vec![]);
    m32_support::mount(&mut app);
    for customized in [false, true] {
        if customized {
            app.apply_settings_jsonc(Some(r##"{
              "workbench.colorTheme":"fixture.night.blue",
              "workbench.colorCustomizations":{
                "sideBar.background":"#202231","focusBorder":"#ffff00",
                "[Night Blue]":{"focusBorder":"#ff7788","modernEditorTab.activeBackground":"#565784",
                "debugIcon.breakpointForeground":"#de4545","debugIcon.stackFrameArrowForeground":"#ffaa44",
                "gitDecoration.addedResourceForeground":"#00eeaa"}
              }}"##),None).unwrap();
        }
        let c = &app.colors;
        assert_eq!(c.editor_bg.to_rgb_u32(), 0x1a1b26);
        assert_eq!(
            c.side_bar_bg.to_rgb_u32(),
            if customized { 0x202231 } else { 0x16161e }
        );
        assert_eq!(
            c.focus_border.to_rgb_u32(),
            if customized { 0xff7788 } else { 0x7aa2f7 }
        );
        if !customized {
            assert_eq!(c.modern_editor_tab_active_bg, c.list_inactive_selection_bg);
        }
        if customized {
            assert_eq!(c.debug_breakpoint_fg.to_rgb_u32(), 0xde4545);
            assert_eq!(c.debug_stack_frame_fg.to_rgb_u32(), 0xffaa44);
            assert_eq!(c.git_added_fg.to_rgb_u32(), 0x00eeaa);
            assert_eq!(c.modern_editor_tab_active_bg.to_rgb_u32(), 0x565784);
        }
        assert_eq!(c.card_border.a, 255);
        assert!(c.card_border.contrast_ratio(c.side_bar_bg) >= 1.12);
        let base = c.connected_tabs_bg;
        assert!(
            c.editor_fg
                .blend_over(c.editor_bg)
                .contrast_ratio(c.editor_bg)
                >= 4.5
        );
        let active = c.modern_editor_tab_active_bg.blend_over(base);
        for (hover, active_fg, hover_fg, muted) in [
            (
                c.modern_tab_hover_bg,
                c.modern_tab_active_fg,
                c.modern_tab_hover_fg,
                c.panel_title_inactive_fg,
            ),
            (
                c.modern_editor_tab_hover_bg,
                c.modern_editor_tab_active_fg,
                c.modern_editor_tab_hover_fg,
                c.tab_inactive_fg,
            ),
        ] {
            let hover = hover.blend_over(base);
            assert_eq!((active.a, hover.a), (255, 255));
            for (a, b) in [(active, base), (hover, base), (active, hover)] {
                assert!(
                    a.contrast_ratio(b) >= 1.2,
                    "{a:?} vs {b:?}: {}",
                    a.contrast_ratio(b)
                );
            }
            for (fg, bg) in [(active_fg, active), (hover_fg, hover), (muted, base)] {
                assert!(
                    fg.blend_over(bg).contrast_ratio(bg) >= 3.,
                    "{fg:?} on {bg:?}"
                );
            }
        }
    }
}

fn positions(h: &mut Harness<WorkbenchApp>, svg: bool) -> [f32; 3] {
    [
        ActivityView::Explorer,
        ActivityView::Search,
        ActivityView::SourceControl,
    ]
    .map(|view| {
        h.app.activity_view = view;
        h.settle();
        // The package supplies pre-rasterized assets. Pump until both fixture
        // colors are visible in the icon column on this row.
        let painted = |h: &Harness<WorkbenchApp>| {
            let label = h.get(Role::Label, "alpha.rs").rect();
            let frame = h.snapshot();
            let start = (label.y + label.h / 2.) as usize * frame.width as usize + label.x as usize;
            let row = &frame.pixels[start - 24..start];
            [0xe735b9, 0x31dab5]
                .into_iter()
                .all(|rgb| row.iter().filter(|&&px| px & 0xffffff == rgb).count() >= 3)
        };
        if svg {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while !painted(h) {
                assert!(
                    std::time::Instant::now() < deadline,
                    "missing SVG in {view:?}"
                );
                h.frame();
            }
        } else {
            assert!(!painted(h), "stale SVG in {view:?}");
        }
        let x = h.get(Role::Label, "alpha.rs").rect().x;
        assert_eq!(x, h.get(Role::Label, "beta.txt").rect().x, "{view:?}");
        x
    })
}

#[test]
fn mounted_svg_paints_in_all_three_views_without_moving_labels() {
    let mut app = WorkbenchApp::new(vec![]);
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let files = ["alpha.rs", "beta.txt"];
    app.workspace_index = Some(WorkspaceIndex::from_relative_paths(
        "fixture".into(),
        files.map(Into::into).into(),
    ));
    app.search_view.query = "x".into();
    app.search_view
        .results
        .ingest(files.into_iter().enumerate().map(|(i, name)| SearchMatch {
            match_id: i as u64,
            rel_path: name.into(),
            line: 0,
            byte_col: 0,
            match_len: 1,
            line_text: "x".into(),
        }));
    app.scm_view_mut().set_has_git_repo(true);
    app.scm_view_mut()
        .set_snapshot(parse_porcelain_v2_z(b"? alpha.rs\0? beta.txt\0"));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    let builtin = h.app.icon_theme().clone();
    let before = positions(&mut h, false);
    m32_support::mount(&mut h.app);
    let resolve = |icons: &VsCodeIconTheme| {
        icons.resolve_file_icon("alpha.rs", Some("rs"), rscode_syntax::LanguageId::Rust)
    };
    assert_ne!(resolve(&builtin), resolve(h.app.icon_theme()));
    assert!(matches!(
        resolve(h.app.icon_theme()),
        ResolvedFileIcon::FontGlyph {
            font_family: rscode_theme::SETI_FONT_FAMILY,
            codepoint: '\u{e001}',
            ..
        }
    ));
    assert_eq!(before, positions(&mut h, false));
    let mut cache = SvgIconCache::new();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/m32_support");
    let svg = VsCodeIconTheme::from_icon_theme_jsonc(
        r#"{"iconDefinitions":{"rust":{"iconPath":"rust.svg"}},"fileExtensions":{"rs":"rust"}}"#,
        Some(&dir),
        true,
        Some(&mut cache),
    )
    .unwrap();
    let ResolvedFileIcon::CpuBitmap { cache_key, .. } = resolve(&svg) else {
        panic!("missing SVG")
    };
    m32_support::install(
        &mut h.app,
        Some((svg, cache_key, cache.get(cache_key).unwrap().clone())),
    );
    assert!(
        matches!(resolve(h.app.icon_theme()), ResolvedFileIcon::CpuBitmap {cache_key: key,..} if key == cache_key)
    );
    assert_eq!(before, positions(&mut h, true));
    h.app.set_icon_theme_for_test(builtin);
    assert_eq!(before, positions(&mut h, false));
}
