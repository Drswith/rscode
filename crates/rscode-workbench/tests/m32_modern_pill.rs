//! ADR-0014 §2.1. Measure the live workbench at 1x, without golden images.
use cpui::Rect;
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{IconThemeProvider, VsCodeIconTheme};
use rscode_workbench::{EditorTabStyle, PanelLocation, PanelTab, ShellMetrics, WorkbenchApp};
use std::path::Path;

type Desktop = Harness<WorkbenchApp>;

#[test]
fn retired_tab_geometry_is_absent() {
    fn check(dir: &Path) {
        for entry in dir.read_dir().unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                check(&path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let src = std::fs::read_to_string(&path).unwrap();
                for name in [
                    "concave_shoulder",
                    "convex_top_corner",
                    "render_connected_tab",
                    "render_modern_connected_panel_tab",
                    "render_panel_tab_divider",
                ] {
                    assert!(!src.contains(name), "{name} in {}", path.display());
                }
            }
        }
    }
    check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
}

fn desktop(density: &str) -> Desktop {
    let mut app = WorkbenchApp::with_platform(vec![], rscode_workspace::Platform::MacOs);
    let settings = serde_json::json!({
        "window.density.layout": density,
        "workbench.experimental.modernUIEditorTabStyle": "connected",
        "workbench.colorCustomizations": {
            "modernEditorTab.activeBackground":"#a43376",
            "modernEditorTab.hoverBackground":"#138846",
            "modernTab.hoverBackground":"#5050c0"
        }
    });
    app.apply_settings_jsonc(Some(&settings.to_string()), None)
        .unwrap();
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    for name in ["first.rs", "second.rs", "third.rs"] {
        app.open_memory_buffer(name.into(), "", false);
    }
    app.panel_visible = true;
    app.panel_tab = PanelTab::Terminal;
    app.panel_width = 520.;
    let mut h = Harness::with(Setup::new().size(1640, 800).fonts(fonts).motion(false), app);
    h.settle();
    h
}

#[test]
fn modern_defaults_and_legacy_connected_resolve_to_pill() {
    for metrics in [
        ShellMetrics::modern_default(),
        ShellMetrics::modern_compact(),
    ] {
        assert_eq!(metrics.tab_style, EditorTabStyle::Pill);
    }
    for density in ["default", "compact"] {
        let h = desktop(density);
        assert_eq!(
            ShellMetrics::from_resolved(h.app.resolved_settings()).tab_style,
            EditorTabStyle::Pill
        );
    }
    assert_eq!(ShellMetrics::classic().tab_style, EditorTabStyle::Connected);
}

fn label(h: &Desktop, zone: Rect, name: &str) -> cpui_test::Element {
    h.all(Role::Label)
        .into_iter()
        .find(|e| {
            let (x, y) = e.center();
            e.name() == Some(name) && zone.contains(x, y) && y < zone.y + 35.
        })
        .unwrap_or_else(|| panic!("missing {name} in {zone:?}"))
}

fn pixel(h: &Desktop, x: i32, y: i32) -> u32 {
    let s = h.snapshot();
    s.pixels[y as usize * s.width as usize + x as usize] & 0xffffff
}

fn border(h: &Desktop, zone: Rect, height: i32) {
    let y = zone.y as i32 + height - 1;
    let stroke = h.app.active_theme().workbench_card_border().to_rgb_u32();
    for x in zone.x as i32 + 1..zone.right() as i32 - 1 {
        assert_eq!(pixel(h, x, y), stroke, "gap at {x},{y} in {zone:?}");
        assert_ne!(pixel(h, x, y - 1), stroke, "double stroke at {x},{y}");
    }
}

#[test]
fn both_rails_close_across_all_docks() {
    for density in ["default", "compact"] {
        let mut h = desktop(density);
        for dock in [
            PanelLocation::Bottom,
            PanelLocation::Top,
            PanelLocation::Left,
            PanelLocation::Right,
        ] {
            h.app.panel_location = dock;
            h.settle();
            let compact = density == "compact";
            border(
                &h,
                h.app.last_layout.editor_rect,
                if compact { 24 } else { 33 },
            );
            border(
                &h,
                h.app.last_layout.panel_rect.unwrap(),
                if compact { 27 } else { 33 },
            );
        }
    }
}

// Bound the actual themed fill, then compare all four corner profiles.
fn capsule(h: &Desktop, zone: Rect, color: u32, height: i32) -> (i32, i32, i32, i32) {
    let mut bounds = (i32::MAX, i32::MAX, 0, 0);
    for y in zone.y as i32..zone.y as i32 + 33 {
        for x in zone.x as i32..zone.right() as i32 {
            if pixel(h, x, y) == color {
                bounds = (
                    bounds.0.min(x),
                    bounds.1.min(y),
                    bounds.2.max(x),
                    bounds.3.max(y),
                );
            }
        }
    }
    let (l, t, r, b) = bounds;
    assert!(r > l, "missing {color:x} in {zone:?}");
    assert_eq!(b - t + 1, height, "{bounds:?}");
    assert_ne!(pixel(h, l, t), color);
    assert_eq!(pixel(h, l + 5, t), color);
    for i in 0..4 {
        for j in 0..4 {
            let fill = pixel(h, l + i, t + j) == color;
            for (x, y) in [(r - i, t + j), (l + i, b - j), (r - i, b - j)] {
                assert_eq!(pixel(h, x, y) == color, fill, "{bounds:?} at {x},{y}");
            }
        }
    }
    bounds
}

#[test]
fn hover_and_activation_keep_pill_bounds_and_content_stationary() {
    for density in ["default", "compact"] {
        let mut h = desktop(density);
        for editor in [true, false] {
            let (zone, names, height, hover) = if editor {
                (
                    h.app.last_layout.editor_rect,
                    ["first.rs", "second.rs", "third.rs"],
                    if density == "default" { 25 } else { 20 },
                    0x138846,
                )
            } else {
                (
                    h.app.last_layout.panel_rect.unwrap(),
                    ["Problems", "Output", "Terminal"],
                    22,
                    0x5050c0,
                )
            };
            let positions = |h: &Desktop| names.map(|n| label(h, zone, n).rect().x);
            let initial = positions(&h);
            let target = label(&h, zone, names[1]).center();
            let rail = h.app.colors.connected_tabs_bg.to_rgb_u32();
            let y = target.1 as i32;
            let end = label(&h, zone, names[0]).rect().right() as i32;
            for x in end + 2..initial[1] as i32 - if editor { 24 } else { 2 } {
                assert_eq!(pixel(&h, x, y), rail, "unexpected divider at {x},{y}");
            }
            h.move_to(target);
            h.settle();
            assert_eq!(positions(&h), initial);
            let hovered = capsule(&h, zone, hover, height);
            assert_ne!(capsule(&h, zone, 0xa43376, height), hovered);
            h.click_at(target);
            h.settle();
            assert_eq!(positions(&h), initial);
            assert_eq!(capsule(&h, zone, 0xa43376, height), hovered);
        }
    }
}

#[test]
fn toolbar_icons_are_centered_in_square_hover_targets() {
    let mut h = desktop("default");
    let icons = VsCodeIconTheme::builtin_for_appearance(true);
    let layout = h.app.last_layout;
    let panel = layout.panel_rect.unwrap();
    for (zone, name) in [
        (layout.title_bar_rect.unwrap(), "layout"),
        (layout.side_bar_rect.unwrap(), "ellipsis"),
        (layout.editor_rect, "split-horizontal"),
        (layout.editor_rect, "ellipsis"),
        (panel, "add"),
        (panel, "chevron-down"),
        (panel, "screen-full"),
        (panel, "close"),
    ] {
        check_toolbar_icon(&mut h, &icons, zone, name, (0., 0.));
    }
}

#[test]
fn outline_and_timeline_actions_fit_their_headers() {
    let icons = VsCodeIconTheme::builtin_for_appearance(true);
    for modern in [true, false] {
        let mut h = desktop("default");
        if !modern {
            h.app
                .apply_settings_jsonc(Some(r#"{"workbench.experimental.modernUI":false}"#), None)
                .unwrap();
            h.settle();
        }
        let header_point = |zone: Rect| (zone.x + 40., zone.y + zone.h / 2.);
        for idx in [1, 2] {
            let header = h.app.explorer_panes.stack.header_rects[idx];
            h.click_at(header_point(header));
            h.settle();
        }
        let [_, outline, timeline, ..] = h.app.explorer_panes.stack.header_rects;
        for (zone, name) in [
            (outline, "target"),
            (outline, "filter"),
            (outline, "ellipsis"),
            (timeline, "refresh"),
        ] {
            let (l, t, r, b) = check_toolbar_icon(&mut h, &icons, zone, name, header_point(zone));
            assert!(
                t as f32 >= zone.y && b as f32 <= zone.bottom(),
                "{name} in {zone:?}"
            );
            // At 1x, the straight edge of a 4px corner starts at the fifth pixel.
            for (x, dx) in [(l, 1), (r - 1, -1)] {
                for y in [t, b - 1] {
                    let fill = pixel(&h, l + 11, y);
                    assert_ne!(pixel(&h, x + 3 * dx, y), fill, "{name}");
                    assert_eq!(pixel(&h, x + 4 * dx, y), fill, "{name}");
                }
            }
        }
    }
}

fn check_toolbar_icon(
    h: &mut Desktop,
    icons: &VsCodeIconTheme,
    zone: Rect,
    name: &str,
    idle_point: (f32, f32),
) -> (i32, i32, i32, i32) {
    let glyph = icons.codicon_char(name).unwrap().to_string();
    h.move_to(idle_point);
    h.settle();
    let (cx, cy) = label(h, zone, &glyph).center();
    let idle = h.snapshot().pixels.clone();
    h.move_to((cx, cy));
    h.settle();
    let mut bounds = (i32::MAX, i32::MAX, 0, 0);
    let s = h.snapshot();
    for y in cy as i32 - 13..=cy as i32 + 13 {
        for x in cx as i32 - 13..=cx as i32 + 13 {
            let index = y as usize * s.width as usize + x as usize;
            if s.pixels[index] != idle[index] {
                bounds = (
                    bounds.0.min(x),
                    bounds.1.min(y),
                    bounds.2.max(x + 1),
                    bounds.3.max(y + 1),
                );
            }
        }
    }
    let (l, t, r, b) = bounds;
    assert_eq!((r - l, b - t), (22, 22), "{name} {bounds:?}");
    assert!(
        (cx - (l + r) as f32 / 2.).abs() <= 0.5 && (cy - (t + b) as f32 / 2.).abs() <= 0.5,
        "{name} {cx},{cy} {bounds:?}"
    );
    bounds
}

#[test]
fn pin_dirty_close_and_panel_icons_hold_their_columns() {
    let mut h = desktop("default");
    let editor = h.app.last_layout.editor_rect;
    let positions =
        |h: &Desktop| ["lib.rs", "editor_groups.rs"].map(|name| label(h, editor, name).rect().x);
    let initial = positions(&h);
    let icons = VsCodeIconTheme::builtin_for_appearance(true);
    let glyph = |name| icons.codicon_char(name).unwrap().to_string();
    h.app
        .editor_groups
        .active_group_mut()
        .unwrap()
        .set_sticky(0, true);
    h.settle();
    let pin = label(&h, editor, &glyph("pinned")).center().0;
    assert_eq!(positions(&h), initial);
    h.app.editor_groups.active_group_mut().unwrap().tabs[0].is_dirty = true;
    h.settle();
    assert_eq!(label(&h, editor, &glyph("pinned-dirty")).center().0, pin);
    h.app
        .editor_groups
        .active_group_mut()
        .unwrap()
        .set_sticky(0, false);
    h.settle();
    assert_eq!(label(&h, editor, &glyph("circle-filled")).center().0, pin);
    h.move_to(label(&h, editor, "lib.rs").center());
    h.settle();
    assert!(
        h.all(Role::Label)
            .iter()
            .any(|e| e.name() == Some("\u{ecee}")
                && e.center().0 == pin
                && e.center().1 < editor.y + 33.)
    );
    assert_eq!(positions(&h), initial);

    h.app
        .apply_settings_jsonc(Some(r#"{"workbench.panel.showLabels":false}"#), None)
        .unwrap();
    h.settle();
    let panel = h.app.last_layout.panel_rect.unwrap();
    let output = glyph("output");
    let target = label(&h, panel, &output).center();
    h.move_to(target);
    h.settle();
    assert_eq!(label(&h, panel, &output).center(), target);
    h.click_at(target);
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Output);
    assert_eq!(label(&h, panel, &output).center(), target);
}
