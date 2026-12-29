//! Custom macOS window frame, Code - OSS layout.ts:786–825, 2228–2241 and style.css:111.
use super::{Rect, WorkbenchApp, to_cpui_color};
use rscode_workspace::Platform;

impl WorkbenchApp {
    pub(super) fn window_grid(
        &self,
        mut bounds: Rect,
        ui: Option<&cpui::Ui<'_>>,
    ) -> (Rect, Option<cpui::Color>) {
        let theme = self.active_theme();
        if self.keymap.platform() != Platform::MacOs
            || self.shell_preferences.native_title_bar
            || (self.shell_metrics.is_floating_cards() && !theme.is_high_contrast())
            || theme.window_border(false).is_none()
            // cpui clears title-bar insets on native and fullscreen windows. Offscreen has no position.
            || ui.is_some_and(|ui| ui.title_bar_insets() == cpui::TitleBarInsets::default()
                && ui.window_position().is_some())
        {
            return (bounds, None);
        }
        // The CSS border offsets the grid origin. Grid.layout still receives the full window size.
        bounds.x += 1.;
        bounds.y += 1.;
        let active = ui.is_none_or(cpui::Ui::window_focused);
        let color = theme
            .window_border(active)
            .map_or_else(crate::transparent, to_cpui_color);
        (bounds, Some(color))
    }
}

#[test]
fn mac_window_frame_offsets_the_whole_grid_without_resizing_it() {
    use cpui_test::{Harness, Setup};
    let mut app = WorkbenchApp::with_platform(vec![], Platform::MacOs);
    let plain = Rect::new(0., 0., 1024., 720.);
    assert_eq!(app.window_grid(plain, None), (plain, None));
    let theme = rscode_theme::ThemeLoader::load_from_jsonc("hc", r##"{
        "type":"hcDark", "colors":{"window.activeBorder":"#11dd99","window.inactiveBorder":"#33aacc",
                                   "surface.border":"#bb11ee"}
    }"##).unwrap();
    app.theme_registry.register(theme);
    assert!(app.preview_theme("hc"));
    let expected = app.compute_layout_rects(plain);
    assert_eq!(expected.bounds, Rect::new(1., 1., plain.w, plain.h));
    let mut h = Harness::with(Setup::new().size(1024, 720).motion(false), app);
    h.settle();
    assert_eq!(h.app.last_layout, expected);
    let frame = h.snapshot();
    for x in [0, 1023] {
        assert_eq!(frame.pixels[360 * 1024 + x] & 0xffffff, 0x11dd99);
    }
    for x in [5, 48, 348, 353, 1020] {
        assert_eq!(frame.pixels[360 * 1024 + x] & 0xffffff, 0xbb11ee, "x={x}");
    }
    h.ctx.set_window_focused(false);
    h.settle();
    assert_eq!(h.snapshot().pixels[360 * 1024] & 0xffffff, 0x33aacc);
    assert_eq!(h.app.last_layout, expected);
    h.ctx.set_window_focused(true);
    h.ctx.set_window_position(Some((0., 0.)));
    h.settle();
    assert_eq!(h.app.last_layout.bounds, plain);
    h.ctx
        .set_title_bar_insets(cpui::TitleBarInsets::new(78., 0., 28.));
    h.settle();
    assert_eq!(h.app.last_layout, expected);
    let sash = expected.primary_sash.unwrap();
    let x = sash.x + sash.gap * 0.5;
    let width = h.app.side_bar_width;
    h.drag_at((x, 300.), (x + 30., 300.));
    h.settle();
    assert_eq!(h.app.side_bar_width, width + 30.);
    h.app
        .apply_settings_jsonc(
            Some(r#"{"window.titleBarStyle":"native","workbench.colorTheme":"hc"}"#),
            None,
        )
        .unwrap();
    assert!(h.app.active_theme().is_high_contrast());
    h.settle();
    assert_eq!(h.app.last_layout.bounds, plain);
}
