use super::super::{FloatingMenuState, MenuKey, VscFloatingMenu, VscMenuBuilder};
use super::*;

#[test]
fn terminal_backdrop_follows_split_order_and_inset_selection() {
    struct Probe(WorkbenchApp);
    impl cpui::App for Probe {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let app = &self.0;
            let panel = app.last_layout.panel_rect.unwrap();
            let top = panel.y + STROKE_THICKNESS + app.shell_metrics.panel_header_height();
            let mut area = 0.;
            terminal::sample(app, ui, |_, y, coverage, fg, _| {
                if fg == app.colors.list_inactive_selection_bg {
                    // The third session is the second row, beside its split parent.
                    assert_eq!(y, top + 4. + 22. + 11.);
                    area += coverage;
                }
            });
            assert_eq!(area, (app.terminal_tabs_width - 2. * 4.) * 22.);
        }
    }

    let mut app = WorkbenchApp::new(Vec::new());
    app.new_terminal();
    app.split_terminal(Some(0));
    app.last_layout.panel_rect = Some(Rect::new(0., 0., 800., 300.));
    let mut target = cpui::Offscreen::with_fonts(800., 300., 1., &cpui_test::fonts()).unwrap();
    cpui::Context::new(cpui::Theme::dark()).frame(&mut target, &mut Probe(app));
}

// menu.ts:1816–1826. Change the entire backing image, leaving the shadow identical.
#[test]
fn backdrop_never_changes_the_border_corners_or_outer_shadow() {
    #[derive(Default)]
    struct Menu(Rect);

    impl cpui::App for Menu {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let mut menu = VscMenuBuilder::new();
            menu.item("Copy");
            let state = FloatingMenuState {
                open_key: Some(MenuKey {
                    id: ui.text("editor").response().id(),
                    is_dropdown: false,
                }),
                anchor: cpui::Rect::new(24., 24., 2., 2.),
                ..Default::default()
            };
            self.0 = VscFloatingMenu::render(ui, &menu.into_entries(), &state, false)
                .0
                .menu_rect;
        }
    }

    for scale in [1., 2.] {
        let bounds = Rect::new(0., 0., 240., 96.);
        let draw = |pixel| {
            let mut target =
                cpui::Offscreen::with_fonts(bounds.w, bounds.h, scale, &cpui_test::fonts())
                    .unwrap();
            let mut ctx = cpui::Context::new(cpui::Theme::dark());
            let mut app = Menu::default();
            BACKDROP.replace(Some((
                bounds,
                Bitmap::from_rgba(1, 1, vec![pixel, pixel, pixel, 255]).unwrap(),
            )));
            ctx.frame(&mut target, &mut app);
            BACKDROP.replace(None);
            (app.0, target)
        };
        let (r, a) = draw(0);
        let (_, b) = draw(255);
        let (a, b) = (a.snapshot(), b.snapshot());
        let radius = FLOATING_MENU_OUTER_RADIUS;
        let mut changed = 0;
        for (i, (p, q)) in a.pixels.iter().zip(&b.pixels).enumerate() {
            if p == q {
                continue;
            }
            changed += 1;
            let x = (i % a.width as usize) as f32 / scale;
            let y = (i / a.width as usize) as f32 / scale;
            let dx = (r.x + radius - x - scale.recip())
                .max(x - r.right() + radius)
                .max(0.);
            let dy = (r.y + radius - y - scale.recip())
                .max(y - r.bottom() + radius)
                .max(0.);
            assert!(
                dx.hypot(dy) < radius - STROKE_THICKNESS,
                "leak at {x},{y} in {r:?}"
            );
        }
        assert!(changed > 0);
    }
}

#[test]
fn gaussian_preserves_coverage_and_orientation() {
    let mut grid = [0.; 19 * 15];
    grid[7 * 19 + 10] = 1.;
    let out = blur(&grid, 19, 15);
    assert!((out.iter().sum::<f32>() - 1.).abs() < 0.001);
    assert_eq!(out[7 * 19 + 9], out[7 * 19 + 11]);
    assert!(out[7 * 19 + 10] > out[6 * 19 + 10]);
}

#[test]
fn classic_anchor_only_applies_to_the_clicked_panel_item() {
    let action = Rect::new(8.0, 30.5, 84.0, 35.0);
    let icon = Rect::new(0.0, 90.0, 36.0, 36.0);
    CLASSIC_ITEM.set(Some(action));
    assert_eq!(action_rect(icon), icon);
    assert_eq!(action_rect(Rect::new(8.0, 31.0, 81.0, 34.0)), action);
    CLASSIC_ITEM.set(None);
}

#[test]
fn sidebar_glass_follows_layout_and_theme_without_an_editor() {
    struct Probe(WorkbenchApp, Option<(usize, u8)>);
    impl cpui::App for Probe {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            capture(&self.0, ui);
            BACKDROP.with_borrow(|image| {
                let Some((start, channel)) = self.1 else {
                    assert!(image.is_none());
                    return;
                };
                let (_, bitmap) = image.as_ref().unwrap();
                for (x, &pixel) in bitmap.rgba().as_chunks::<4>().0.iter().take(20).enumerate() {
                    if (start..start + 8).contains(&x) {
                        assert_eq!(pixel, [channel, channel, channel, 255]);
                    } else {
                        assert_eq!(pixel, [0; 4]);
                    }
                }
            });
        }
    }

    let mut probe = Probe(WorkbenchApp::new(Vec::new()), None);
    let mut target = cpui::Offscreen::with_fonts(120., 60., 1., &cpui_test::fonts()).unwrap();
    let mut ctx = cpui::Context::new(cpui::Theme::dark());
    probe.0.last_layout.bounds = Rect::new(0., 0., 120., 60.);
    for (theme, start, channel) in [("dark-modern", 1, 30), ("light-modern", 11, 254)] {
        assert!(probe.0.preview_theme(theme));
        probe.0.last_layout.side_bar_rect =
            Some(Rect::new(start as f32 * STEP, 0., 8. * STEP, 60.));
        probe.1 = Some((start, channel));
        ctx.frame(&mut target, &mut probe);
    }
    probe.1 = None;
    probe.0.active_theme =
        rscode_theme::ThemeLoader::load_from_jsonc("custom", r#"{"type":"hcDark"}"#).unwrap();
    ctx.frame(&mut target, &mut probe);
    assert!(probe.0.preview_theme("dark-modern"));
    for setting in [
        r#"{"workbench.modernUIFrostedGlass":false}"#,
        r#"{"workbench.reduceTransparency":"on"}"#,
        r#"{"workbench.modernUIFrostedGlassOpacity":100}"#,
    ] {
        probe.0.apply_settings_jsonc(Some(setting), None).unwrap();
        ctx.frame(&mut target, &mut probe);
    }
}
