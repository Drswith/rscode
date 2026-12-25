//! Verification tests for `VscPalette::from_workbench_colors` direct lossless mapping (`DRS-332`).

use cpui::Color;
use rscode_theme::{ThemePackage, WorkbenchColors};
use rscode_workbench::vsc_ui::{VscPalette, rgba_to_color};

#[test]
fn vsc_palette_maps_dark_and_light_2026_without_454545() {
    let dark_colors = ThemePackage::dark_2026().colors;
    let dark = VscPalette::from_workbench_colors(&dark_colors, true);
    assert!(dark.modern_ui);
    assert!(dark.is_dark);
    assert_eq!(dark.menu_bg, rgba_to_color(dark_colors.menu.background));
    assert_eq!(dark.menu_fg, rgba_to_color(dark_colors.menu.foreground));
    assert_eq!(dark.menu_border, rgba_to_color(dark_colors.menu.border));
    assert_ne!(dark.menu_border, Color::hex(0x454545));
    assert_ne!(dark.menu_sep, Color::hex(0x454545));
    assert_eq!(dark.menu_sel_bg, rgba_to_color(dark_colors.menu.selection_background));
    assert_eq!(dark.menu_sel_fg, rgba_to_color(dark_colors.menu.selection_foreground));
    assert_eq!(dark.cmd_bg, rgba_to_color(dark_colors.command_center.background));
    assert_eq!(dark.cmd_border, rgba_to_color(dark_colors.command_center.border));
    assert_eq!(dark.kbd_bottom_border, rgba_to_color(dark_colors.keybinding_label.bottom_border));
    assert_eq!(dark.hover_widget_border, rgba_to_color(dark_colors.widget_surface.editor_hover_widget_border));

    let light_colors = ThemePackage::light_2026().colors;
    let light = VscPalette::from_workbench_colors(&light_colors, false);
    assert!(!light.modern_ui);
    assert!(!light.is_dark);
    assert_eq!(light.menu_border, rgba_to_color(light_colors.menu.border));
    assert_eq!(light.menu_sep, rgba_to_color(light_colors.menu.separator_background));
    assert_eq!(light.cmd_bg, rgba_to_color(light_colors.command_center.background));
    assert_eq!(light.btn_bg, rgba_to_color(light_colors.button.background));

    let dm_default = VscPalette::from_workbench_colors(&WorkbenchColors::dark_modern(), true);
    assert_ne!(dm_default.menu_border, Color::hex(0x454545));
}
