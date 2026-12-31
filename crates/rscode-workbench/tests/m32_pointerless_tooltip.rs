//! DRS-443 — ADR-0014 §2.1.3.
use cpui::{App, Rect, Side, Ui};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{IconThemeProvider, VsCodeIconTheme};
use rscode_workbench::vsc_ui::{
    VscHoverTooltip, active_tooltip_id, hover_card_rect, reset_hover_tooltip_state,
};
use rscode_workbench::{ActivityBarLocation, SideBarLocation, WorkbenchApp};
use rscode_workspace::Platform;
use std::{fs, path::Path, time::Duration};

#[test]
fn no_tooltip_backdrop_or_tail() {
    fn check(dir: &Path) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                check(&path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let src = fs::read_to_string(&path).unwrap();
                for symbol in [
                    "InputBackdrop",
                    "capture_toast",
                    "tooltip::glass",
                    "blur_editor",
                    "breadcrumb_glass",
                    "blur_span",
                    "backdrop_blur",
                    "blur_rgba",
                    "render_caret",
                    "TOOLTIP_CARET_SIZE",
                    "show_at_with_caret",
                ] {
                    assert!(!src.contains(symbol), "{path:?} contains {symbol}");
                }
                if path.ends_with("tooltip.rs") || path.parent().unwrap().ends_with("tooltip") {
                    for symbol in ["gaussian", "backdrop", "mod glass", "kernel("] {
                        assert!(
                            !src.to_lowercase().contains(symbol),
                            "{path:?} contains {symbol}"
                        );
                    }
                }
            }
        }
    }
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert!(!src.join("vsc_ui/tooltip/glass.rs").try_exists().unwrap());
    check(&src);
}

fn verify(card: Rect, anchor: Rect, side: Side, w: f32, h: f32) {
    assert!(card.w > 0. && card.h > 0.);
    assert!(
        card.x >= 2. && card.y >= 2. && card.right() <= w - 2. && card.bottom() <= h - 2.,
        "{card:?}"
    );
    let dx = (card.right().min(anchor.right()) - card.x.max(anchor.x)).max(0.);
    let dy = (card.bottom().min(anchor.bottom()) - card.y.max(anchor.y)).max(0.);
    assert_eq!(dx * dy, 0.);
    let gap = match side {
        Side::Right => card.x - anchor.right(),
        Side::Left => anchor.x - card.right(),
        Side::Top => anchor.y - card.bottom(),
        Side::Bottom => card.y - anchor.bottom(),
    };
    assert_eq!(gap, 4., "{side:?}: {card:?} vs {anchor:?}");
}

fn workbench(location: ActivityBarLocation, sidebar: SideBarLocation) -> Harness<WorkbenchApp> {
    reset_hover_tooltip_state();
    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::with_platform(vec![], Platform::MacOs);
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    app.native_menubar_active = true;
    app.side_bar_visible = true;
    app.side_bar_location = sidebar;
    app.activity_bar_location = location;
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    h
}

fn dwell(h: &mut Harness<WorkbenchApp>, region: Rect, icon: &str, side: Side) {
    let glyph = VsCodeIconTheme::builtin()
        .codicon_char(icon)
        .unwrap()
        .to_string();
    let point = h
        .all(Role::Label)
        .into_iter()
        .find(|el| el.name() == Some(&glyph) && region.contains(el.center().0, el.center().1))
        .unwrap_or_else(|| panic!("missing {icon} in {region:?}"))
        .center();
    h.move_to(point);
    h.frame();
    for ms in [200, 1200] {
        h.advance(Duration::from_millis(ms));
        assert!(
            active_tooltip_id().is_none(),
            "{icon} inherited a warm hover"
        );
    }
    h.advance(Duration::from_millis(150));
    h.frame();
    assert!(active_tooltip_id().is_some(), "{icon}");
    let (card, anchor) = hover_card_rect().unwrap();
    assert!(anchor.contains(point.0, point.1));
    verify(card, anchor, side, 1280., 800.);
}

#[test]
fn docked_activity_and_rightmost_title_action_use_independent_delays() {
    use ActivityBarLocation::{Bottom, Default, Top};
    use SideBarLocation::{Left, Right};
    for (location, sidebar, side) in [
        (Default, Left, Side::Right),
        (Default, Right, Side::Left),
        (Top, Left, Side::Bottom),
        (Bottom, Left, Side::Top),
    ] {
        let mut h = workbench(location, sidebar);
        let region = h.app.last_layout.activity_bar_rect.unwrap();
        dwell(&mut h, region, "search", side);
        if sidebar == Left && location == Default {
            let title = h.app.last_layout.title_bar_rect.unwrap();
            dwell(&mut h, title, "layout-sidebar-right-off", Side::Bottom);
        }
    }
}

#[test]
fn flip_before_clamping() {
    struct Probe(Rect, Side, Side);
    impl App for Probe {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let card = VscHoverTooltip::show_near(ui, (80., 25.), self.0, self.1, |_| {});
            verify(card, self.0, self.2, 120., 72.);
        }
    }
    use Side::{Bottom, Left, Right, Top};
    for probe in [
        Probe(Rect::new(50., 20., 20., 20.), Right, Bottom),
        Probe(Rect::new(86., 0., 34., 72.), Right, Left),
        Probe(Rect::new(0., 0., 34., 72.), Left, Right),
        Probe(Rect::new(0., 31., 120., 41.), Bottom, Top),
        Probe(Rect::new(0., 0., 120., 41.), Top, Bottom),
        Probe(Rect::new(100., 65., 20., 7.), Right, Left),
        Probe(Rect::new(0., 0., 20., 7.), Top, Bottom),
    ] {
        Harness::with(Setup::new().size(120, 72).motion(false), probe).frame();
    }
}

#[test]
fn oversized_card_fills_only_the_safe_area() {
    struct Probe;
    impl App for Probe {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let anchor = Rect::new(50., 20., 20., 20.);
            let card = VscHoverTooltip::show_near(ui, (160., 90.), anchor, Side::Right, |_| {});
            assert_eq!(card, Rect::new(2., 2., 116., 68.));
        }
    }
    Harness::with(Setup::new().size(120, 72).motion(false), Probe).frame();
}
