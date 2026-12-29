use super::{labels, preferences, support::icon};
use rscode_workspace::Platform;
use serde_json::json;
const SHELL: &str = "modernUI.shellBackground";
const GLASS: &str = "#0E1116A6";

#[test]
#[ignore = "explicit difference suite"]
fn glass_button_appears_once_per_draw_and_disappears_on_reset() {
    let (_ws, mut h) = preferences(Platform::WindowsLinux, "{}");
    h.app.native_menubar_active = false;
    let mut counts = vec![];
    for custom in [json!({(SHELL):GLASS}), json!({})] {
        h.app.apply_settings_jsonc(Some(&json!({"workbench.colorTheme":"Dark 2026","workbench.colorCustomizations":custom}).to_string()),None).unwrap();
        let glass = !custom.as_object().unwrap().is_empty();
        assert_eq!(h.app.colors.shell_bg.a < 255, glass);
        for _ in 0..if glass { 2 } else { 1 } {
            h.frame();
            h.settle();
            let title = h.app.last_layout.title_bar_rect.unwrap();
            let sliders = icon("settings");
            let count = labels(&h)
                .into_iter()
                .filter(|(s, r)| s == &sliders && title.contains(r.x + r.w / 2., r.y + r.h / 2.))
                .count();
            counts.push(count);
        }
    }
    assert!(
        counts == [1, 1, 0],
        "[RK-6002] title bar glass buttons across redraw and reset {counts:?}"
    );
}
