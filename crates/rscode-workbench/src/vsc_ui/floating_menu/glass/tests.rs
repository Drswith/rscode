use super::super::{FloatingMenuState, MenuKey, VscFloatingMenu, VscMenuBuilder};
use super::*;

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
                anchor: (24., 24.),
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
