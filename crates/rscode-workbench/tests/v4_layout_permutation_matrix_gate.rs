//! ADR-0014 §2.3.3. Exercise the live WorkbenchApp with an in-memory window and settings.
mod m32_support;
use cpui::Rect;
use cpui_test::{Harness, Role, Setup};
use rscode_theme::IconThemeProvider;
use rscode_workbench::{
    ActivityBarLocation as Activity, PanelAlignment as Align, PanelLocation as Dock, SashAxis,
    SashId, SashSlot, ShellMode, SideBarLocation as Side, ViewContainerId as View, ViewSlot,
    WorkbenchApp,
    vsc_ui::{hover_card_rect, inspect_toolbar_bounds, reset_hover_tooltip_state},
};
use rscode_workspace::{CommandId, Platform};
use std::time::{Duration, Instant};

struct Inspected {
    workbench: WorkbenchApp,
    buttons: Vec<(&'static str, Rect)>,
}
impl cpui::App for Inspected {
    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        self.workbench.ui(ui);
        self.buttons.clear();
        inspect_toolbar_bounds(ui, |group, rect| self.buttons.push((group, rect)));
    }
}
type Desktop = Harness<Inspected>;
const WINDOW: Rect = Rect::new(0., 0., 1440., 800.);

fn inside(a: Rect, b: Rect) {
    assert!(
        a.w > 0.
            && a.h > 0.
            && a.x >= b.x
            && a.y >= b.y
            && a.right() <= b.right()
            && a.bottom() <= b.bottom(),
        "{a:?} outside {b:?}"
    );
}
fn disjoint(a: Rect, b: Rect) {
    let w = (a.right().min(b.right()) - a.x.max(b.x)).max(0.);
    let h = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.);
    assert_eq!(w * h, 0., "{a:?} overlaps {b:?}");
}
fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2., r.y + r.h / 2.)
}
fn button(h: &Desktop, region: Rect, group: &str, name: &str) -> Rect {
    let label = h
        .app
        .workbench
        .icon_theme()
        .codicon_char(name)
        .unwrap()
        .to_string();
    let labels = h.all(Role::Label);
    let rect = h
        .app
        .buttons
        .iter()
        .find(|(g, r)| {
            *g == group
                && labels.iter().any(|e| {
                    let (x, y) = e.center();
                    e.name() == Some(&label) && region.contains(x, y) && r.contains(x, y)
                })
        })
        .unwrap_or_else(|| panic!("missing {group}/{name} in {region:?}"))
        .1;
    inside(rect, region);
    rect
}

// Sweep the strips between every pair of card boundaries so even partial neighbors count.
fn spacing(cards: &[Rect], vertical: bool) {
    let project = |r: &Rect| {
        if vertical {
            (r.x, r.right(), r.y, r.bottom())
        } else {
            (r.y, r.bottom(), r.x, r.right())
        }
    };
    let mut cuts: Vec<_> = cards
        .iter()
        .flat_map(|r| {
            let (a, b, ..) = project(r);
            [a, b]
        })
        .collect();
    cuts.sort_by(f32::total_cmp);
    cuts.dedup();
    for range in cuts.windows(2) {
        // A perpendicular gutter between two cards is not a line of adjacency.
        if !cards
            .iter()
            .map(project)
            .any(|(a, b, ..)| a == range[0] || b == range[1])
        {
            continue;
        }
        let mid = (range[0] + range[1]) / 2.;
        let mut spans: Vec<_> = cards
            .iter()
            .map(project)
            .filter(|&(a, b, ..)| a < mid && mid < b)
            .map(|(_, _, a, b)| (a, b))
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        for pair in spans.windows(2) {
            assert!(
                (pair[1].0 - pair[0].1 - 4.).abs() <= 0.5,
                "{pair:?} in {cards:?}"
            );
        }
    }
}

fn geometry(h: &Desktop, mode: ShellMode) {
    let app = &h.app.workbench;
    let l = &app.last_layout;
    let zones: Vec<_> = l.visible_zone_rects().into_iter().flatten().collect();
    assert_eq!(
        zones.len(),
        5 + usize::from(app.auxiliary_bar_visible)
            + usize::from(app.activity_bar_location != Activity::Hidden)
    );
    for (i, &r) in zones.iter().enumerate() {
        inside(r, WINDOW);
        for &other in &zones[..i] {
            disjoint(r, other);
        }
    }
    let primary = l.primary_outer_rect.unwrap();
    let sb = l.side_bar_rect.unwrap();
    inside(sb, primary);
    match app.activity_bar_location {
        Activity::Default => {
            let ab = l.activity_bar_rect.unwrap();
            if app.side_bar_location == Side::Left {
                assert_eq!(ab.right(), sb.x);
            } else {
                assert_eq!(sb.right(), ab.x);
            }
            // A spanning horizontal panel shortens the sidebar but not the outer rail.
            if ab.h != sb.h {
                let panel = l.panel_rect.unwrap();
                assert!(app.panel_location.is_horizontal());
                let gap = if app.side_bar_location == Side::Left {
                    panel.x - ab.right()
                } else {
                    ab.x - panel.right()
                };
                assert_eq!(gap, l.gap);
            }
        }
        Activity::Hidden => assert!(l.activity_bar_rect.is_none()),
        edge => {
            let ab = l.activity_bar_rect.unwrap();
            inside(ab, primary);
            if edge == Activity::Top {
                assert_eq!(ab.bottom(), sb.y);
            } else {
                assert_eq!(ab.y, sb.bottom());
            }
            let icons = ["files", "search", "source-control", "extensions"]
                .map(|name| button(h, ab, "activity", name));
            let gear = button(h, ab, "activity", "settings-gear");
            inside(gear, primary);
            assert_eq!((gear.w, gear.h), (26., 26.));
            assert!((center(gear).1 - center(ab).1).abs() <= 1.);
            assert_eq!(ab.right() - gear.right(), 4.);
            let step = if mode == ShellMode::Classic { 28. } else { 36. };
            for (i, icon) in icons.iter().enumerate() {
                inside(*icon, primary);
                assert_eq!(icon.w, step);
                assert_eq!(
                    icon.h,
                    if mode == ShellMode::Classic {
                        26.
                    } else {
                        ab.h - 1.
                    }
                );
                assert!(icon.right() <= gear.x);
                let (x, y) = center(*icon);
                assert!((y - center(ab).1).abs() <= 1., "{icon:?} in {ab:?}");
                assert_eq!(x - center(icons[0]).0, i as f32 * step);
            }
        }
    }
    if mode == ShellMode::ModernDefault {
        assert_eq!(l.gap, 4.);
        // Title and status are window chrome. Only the four floating surfaces have card gutters.
        let cards: Vec<_> = [
            Some(primary),
            Some(l.editor_rect),
            l.panel_rect,
            l.secondary_side_bar_rect,
        ]
        .into_iter()
        .flatten()
        .collect();
        spacing(&cards, false);
        spacing(&cards, true);
    }
}

fn title(h: &Desktop) -> Rect {
    let app = &h.app.workbench;
    let title = app.last_layout.title_bar_rect.unwrap();
    let (left, right) = if app.side_bar_location == Side::Left {
        (app.side_bar_visible, app.auxiliary_bar_visible)
    } else {
        (app.auxiliary_bar_visible, app.side_bar_visible)
    };
    let [a, b, c] = [
        ("layout-sidebar-left", left),
        ("layout-panel", app.panel_visible),
        ("layout-sidebar-right", right),
    ]
    .map(|(name, on)| {
        let icon = if on {
            name.to_owned()
        } else {
            format!("{name}-off")
        };
        button(h, title, "title.layout", &icon)
    });
    assert!(a.right() <= b.x && b.right() <= c.x);
    c
}

fn sashes(h: &Desktop) {
    let l = &h.app.workbench.last_layout;
    let panel = l.panel_rect.unwrap();
    let mut buttons = vec![button(
        h,
        l.side_bar_rect.unwrap(),
        "explorer.title",
        "ellipsis",
    )];
    if let Some(aux) = l.secondary_side_bar_rect {
        for icon in ["screen-full", "close"] {
            let rect = button(h, aux, "auxiliary.title", icon);
            buttons.push(rect);
        }
    }
    for icon in ["add", "chevron-down", "ellipsis", "screen-full", "close"] {
        let rect = button(
            h,
            panel,
            if matches!(icon, "screen-full" | "close") {
                "panel.actions"
            } else {
                "terminal.title"
            },
            icon,
        );
        buttons.push(rect);
    }
    for &(group, rect) in &h.app.buttons {
        if matches!(group, "activity" | "panel.tabs") {
            buttons.push(rect);
        }
    }
    assert_eq!(
        l.auxiliary_sash.is_some(),
        h.app.workbench.auxiliary_bar_visible
    );
    for slot in [
        Some(l.primary_sash.unwrap()),
        Some(l.panel_sash.unwrap()),
        l.auxiliary_sash,
    ]
    .into_iter()
    .flatten()
    {
        let hit = slot.hit_rect();
        inside(hit, WINDOW);
        for &b in &buttons {
            disjoint(hit, b);
        }
    }
}

fn drag(h: &mut Desktop, slot: SashSlot) {
    let vertical = slot.axis == SashAxis::Vertical;
    let extent = |h: &Desktop| {
        let l = &h.app.workbench.last_layout;
        let rect = match slot.id {
            SashId::SideBar => l.primary_outer_rect,
            SashId::AuxiliaryBar => l.secondary_side_bar_rect,
            SashId::Panel => l.panel_rect,
            _ => unreachable!(),
        }
        .unwrap();
        if vertical { rect.w } else { rect.h }
    };
    let before = extent(h);
    let hit = slot.hit_rect();
    let (x, mut y) = center(hit);
    if vertical {
        assert!(hit.contains(slot.x, y));
    } else {
        assert_eq!(hit.h, if slot.gap == 0. { 8. } else { 4. });
        y = hit.y + 0.5;
        if slot.gap == 0. {
            assert!(slot.y - y > 2.);
            if slot.invert {
                assert_eq!(hit.bottom(), slot.y + 1.);
            } else if let Some(bar) = h.app.workbench.last_layout.activity_bar_rect
                && bar.y == slot.y
                && bar.x < hit.right()
                && bar.right() > hit.x
                && h.app.workbench.shell_metrics().mode == ShellMode::ModernCompact
            {
                assert_eq!(hit.bottom(), slot.y);
            }
        }
    }
    let delta = if slot.invert { -24. } else { 24. };
    h.drag_at(
        (x, y),
        if vertical {
            (x + delta, y)
        } else {
            (x, y + delta)
        },
    );
    h.frame();
    assert_eq!(extent(h), before + 24., "{slot:?}");
}

fn dwell(h: &mut Desktop, rect: Rect) {
    reset_hover_tooltip_state();
    h.move_to(center(rect));
    h.frame();
    h.advance(Duration::from_millis(1400));
    assert!(hover_card_rect().is_none());
    h.advance(Duration::from_millis(150));
    h.frame();
    let (card, anchor) = hover_card_rect().expect("missing tooltip after dwell");
    let (x, y) = center(rect);
    assert!(anchor.contains(x, y));
    inside(card, Rect::new(2., 2., WINDOW.w - 4., WINDOW.h - 4.));
    disjoint(card, anchor);
    h.move_to((0., 0.));
    h.frame();
}

fn ownership(h: &mut Desktop, slot: ViewSlot) {
    h.frame();
    let app = &h.app.workbench;
    let saved = rscode_workbench::session::parse_session_jsonc(
        &serde_json::to_string(&app.snapshot_session()).unwrap(),
    )
    .unwrap();
    assert_eq!(
        (
            saved.side_bar_visible,
            saved.auxiliary_bar_visible,
            saved.panel_visible
        ),
        (
            app.side_bar_visible,
            app.auxiliary_bar_visible,
            app.panel_visible
        )
    );
    for views in [&app.view_containers, &saved.view_containers.unwrap()] {
        assert_eq!(views.slot_of(&View::Search), slot);
        for s in [
            ViewSlot::PrimarySideBar,
            ViewSlot::SecondarySideBar,
            ViewSlot::Panel,
        ] {
            assert_eq!(
                views
                    .views_in(s)
                    .iter()
                    .filter(|v| **v == View::Search)
                    .count(),
                usize::from(s == slot)
            );
        }
    }
    title(h);
}

fn round_trip(h: &mut Desktop) {
    use ViewSlot::*;
    let activity = h.app.workbench.activity_bar_location;
    ownership(h, PrimarySideBar);
    for slot in [SecondarySideBar, Panel] {
        h.app.workbench.move_view_to_slot(View::Search, slot);
        ownership(h, slot);
    }
    h.app
        .workbench
        .execute_command(CommandId::RESET_VIEW_LOCATIONS);
    ownership(h, PrimarySideBar);
    h.app
        .workbench
        .execute_command(CommandId::TOGGLE_AUXILIARY_BAR);
    h.app.workbench.execute_command(CommandId::TOGGLE_PANEL);
    let start = h.app.workbench.side_bar_location;
    for expected in [
        if start == Side::Left {
            Side::Right
        } else {
            Side::Left
        },
        start,
    ] {
        h.app
            .workbench
            .execute_command(CommandId("workbench.action.toggleSidebarPosition"));
        let deadline = Instant::now() + Duration::from_secs(3);
        while h
            .app
            .workbench
            .resolved_settings()
            .workbench_side_bar_location()
            != expected.as_str()
        {
            assert!(
                Instant::now() < deadline,
                "settings did not settle: {:?}",
                h.app.workbench.last_settings_error
            );
            h.frame();
        }
        assert_eq!(h.app.workbench.side_bar_location, expected);
        let json = &h.app.workbench.settings_editor.memory_user_jsonc;
        let saved: serde_json::Value =
            serde_json::from_str(&rscode_theme::strip_jsonc(json)).unwrap();
        assert_eq!(saved["workbench.sideBar.location"], expected.as_str());
        assert_eq!(h.app.workbench.activity_bar_location, activity);
        assert_eq!(saved["workbench.activityBar.location"], activity.as_str());
        ownership(h, PrimarySideBar);
    }
}

#[test]
fn v4_layout_permutation_matrix_gate() {
    let mut count = 0;
    for profile in ["Dark 2026", "Light 2026", "fixture.night.blue"] {
        let mut fonts = cpui_test::fonts();
        let mut app = WorkbenchApp::with_platform(vec![], Platform::MacOs);
        app.native_menubar_active = true;
        app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
        if profile.starts_with("fixture") {
            m32_support::mount(&mut app);
        }
        let mut h = Harness::with(
            Setup::new()
                .size(WINDOW.w as u32, WINDOW.h as u32)
                .fonts(fonts)
                .motion(false),
            Inspected {
                workbench: app,
                buttons: Vec::new(),
            },
        );
        for (m, mode) in [
            ShellMode::ModernDefault,
            ShellMode::ModernCompact,
            ShellMode::Classic,
        ]
        .into_iter()
        .enumerate()
        {
            for (a, activity) in [
                Activity::Default,
                Activity::Top,
                Activity::Bottom,
                Activity::Hidden,
            ]
            .into_iter()
            .enumerate()
            {
                // Preserve the Latin square and exercise both mirrors of each flush toolbar seam.
                let aligned = match activity {
                    Activity::Top => Some(Dock::Top),
                    Activity::Bottom => Some(Dock::Bottom),
                    _ => None,
                };
                let base = [Dock::Bottom, Dock::Top, Dock::Left, Dock::Right]
                    .into_iter()
                    .enumerate()
                    .map(|(p, panel)| {
                        let align = [Align::Center, Align::Justify, Align::Left, Align::Right]
                            [(a + p + m) % 4];
                        let side = if (a / 2 + p + m).is_multiple_of(2) {
                            Side::Left
                        } else {
                            Side::Right
                        };
                        (panel, align, side)
                    });
                let mirrors = aligned.into_iter().flat_map(|panel| {
                    [Side::Left, Side::Right].map(|side| (panel, Align::Justify, side))
                });
                for (p, (panel, align, side)) in base.chain(mirrors).enumerate() {
                    let aux = (a + p / 2 + m).is_multiple_of(2);
                    let settings = serde_json::json!({
                        "workbench.colorTheme": profile,
                        "workbench.experimental.modernUI": mode != ShellMode::Classic,
                        "window.density.layout": if mode == ShellMode::ModernCompact { "compact" } else { "default" },
                        "workbench.activityBar.location": activity.as_str(),
                        "workbench.sideBar.location": side.as_str(),
                        "workbench.panel.defaultLocation": panel.as_str(),
                        "workbench.panel.alignment": align.as_str(),
                        "workbench.hover.delay": 1500
                    }).to_string();
                    let app = &mut h.app.workbench;
                    app.settings_editor.memory_user_jsonc = settings.clone();
                    app.apply_settings_jsonc(Some(&settings), None).unwrap();
                    assert!(app.active_theme().matches_theme_scope(profile));
                    assert_eq!(app.shell_metrics().mode, mode);
                    assert_eq!(
                        (
                            app.activity_bar_location,
                            app.side_bar_location,
                            app.panel_location,
                            app.panel_alignment
                        ),
                        (activity, side, panel, align)
                    );
                    app.side_bar_visible = true;
                    app.panel_visible = true;
                    app.auxiliary_bar_visible = aux;
                    app.side_bar_width = 300.;
                    app.auxiliary_bar_width = 260.;
                    app.panel_width = 440.;
                    app.panel_height = 220.;
                    h.frame();
                    h.frame();
                    geometry(&h, mode);
                    sashes(&h);
                    let right = title(&h);
                    let l = h.app.workbench.last_layout;
                    if activity != Activity::Hidden {
                        let search = button(&h, l.activity_bar_rect.unwrap(), "activity", "search");
                        dwell(&mut h, search);
                    }
                    dwell(&mut h, right);
                    {
                        drag(&mut h, l.primary_sash.unwrap());
                        if let Some(slot) = h.app.workbench.last_layout.auxiliary_sash {
                            drag(&mut h, slot);
                        }
                        let slot = h.app.workbench.last_layout.panel_sash.unwrap();
                        drag(&mut h, slot);
                        sashes(&h);
                    }
                    round_trip(&mut h);
                    count += 1;
                }
            }
        }
    }
    assert_eq!(count, 180);
}
