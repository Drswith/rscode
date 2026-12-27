//! Integration tests for `ADR-0006` Hard Lock 2 (`DRS-332`):
//! - Deterministic `Rgba8::composite_over` sRGB alpha compositing matching Chromium (`<= 1/255`).
//! - Full ~95-token sub-palette parsing for `Dark 2026`, `Light 2026`, `Dark Modern`, `Light Modern`.
//! - Upstream `Code - OSS 1.151.1` fallback derivation (zero hardcoded `#454545`).
//! - `workbench.colorCustomizations` overlay support for all 7 sub-palettes.

use rscode_theme::{Rgba8, ThemeLoader, ThemePackage, WorkbenchColors};
use serde_json::json;

#[test]
fn minimap_occurrences_inherit_editor_highlights_until_overridden() {
    let base = ThemeLoader::load_from_jsonc("sample", r##"{"colors":{
        "editor.background":"#000000", "editor.selectionBackground":"#ffffff"
    }}"##).unwrap();
    assert_eq!(base.colors.minimap_selection_occurrence_highlight(), Rgba8::rgba(0xb3b3b399));
    let custom = base.with_color_customizations(&json!({
        "editor.selectionHighlightBackground": "#11223344"
    }));
    assert_eq!(custom.colors.minimap_selection_occurrence_highlight(), Rgba8::rgba(0x11223344));
    let scoped = custom.with_color_customizations(&json!({
        "minimap.selectionOccurrenceHighlight": "#55667788",
        "[sample]": { "minimap.selectionOccurrenceHighlight": "#abcdef00" }
    }));
    assert_eq!(scoped.colors.editor_selection_highlight_bg(), Rgba8::rgba(0x11223344));
    assert_eq!(scoped.colors.minimap_selection_occurrence_highlight(), Rgba8::rgba(0xabcdef00));
    let classic = ThemePackage::dark_modern();
    assert_eq!(classic.colors.minimap_selection_occurrence_highlight(), Rgba8::rgba(0xadd6ff26));
}

fn assert_rgb_close(actual: Rgba8, expected: Rgba8, label: &str) {
    let dr = actual.r.abs_diff(expected.r);
    let dg = actual.g.abs_diff(expected.g);
    let db = actual.b.abs_diff(expected.b);
    let da = actual.a.abs_diff(expected.a);
    assert!(
        dr <= 1 && dg <= 1 && db <= 1 && da <= 1,
        "{label}: expected #{:02X}{:02X}{:02X}{:02X}, got #{:02X}{:02X}{:02X}{:02X} (delta {dr},{dg},{db},{da})",
        expected.r, expected.g, expected.b, expected.a,
        actual.r, actual.g, actual.b, actual.a
    );
}

#[test]
fn rgba8_composite_over_matches_chromium_srgb_within_1_lsb() {
    // Dark titlebar `#191A1B` + `rgba(255,255,255,0.05)` (`a=13`) -> `#252526`/`#252627`.
    let dark_titlebar = Rgba8::rgb(0x191A1B);
    assert_rgb_close(
        Rgba8::rgba(0xFFFFFF0D).composite_over(dark_titlebar),
        Rgba8::rgb(0x252626),
        "white@5% over #191A1B",
    );
    // Hover `rgba(255,255,255,0.08)` (`a=20`) over `#191A1B`.
    assert_rgb_close(
        Rgba8::rgba(0xFFFFFF14).composite_over(dark_titlebar),
        Rgba8::rgb(0x2B2C2D),
        "white@8% over #191A1B",
    );

    // Light titlebar `#FAFAFD` + `rgba(0,0,0,0.05)` / `0.08`.
    let light_titlebar = Rgba8::rgb(0xFAFAFD);
    assert_rgb_close(
        Rgba8::rgba(0x0000000D).composite_over(light_titlebar),
        Rgba8::rgb(0xEDEDEF),
        "black@5% over #FAFAFD",
    );
    assert_rgb_close(
        Rgba8::rgba(0x00000014).composite_over(light_titlebar),
        Rgba8::rgb(0xE6E6E9),
        "black@8% over #FAFAFD",
    );

    // Translucent `surface.border` (`rgba(255,255,255,0.15)`) over `#1E1F21` menu bg.
    let menu_bg = Rgba8::rgb(0x1E1F21);
    assert_rgb_close(
        Rgba8::rgba(0xFFFFFF26).composite_over(menu_bg),
        Rgba8::rgb(0x404042),
        "white@15% over #1E1F21",
    );

    // Dark 2026 `menu.selectionBackground` (`#3994BC26`) over `menu.background` (`#202122`).
    assert_rgb_close(
        Rgba8::rgba(0x3994BC26).composite_over(Rgba8::rgb(0x202122)),
        Rgba8::rgb(0x243239),
        "Dark 2026 menu.selectionBackground over menu.background",
    );

    // Identity edge cases & translucent-over-translucent Porter-Duff source-over.
    assert_eq!(Rgba8::rgba(0x112233FF).composite_over(dark_titlebar), Rgba8::rgb(0x112233));
    assert_eq!(Rgba8::rgba(0x11223300).composite_over(dark_titlebar), dark_titlebar);
    let over_trans = Rgba8::rgba(0xFF000080).composite_over(Rgba8::rgba(0x0000FF80));
    assert_rgb_close(over_trans, Rgba8::rgba(0xAA0055C0), "red@50% over blue@50%");
    assert_eq!(Rgba8::rgba(0x00000000).composite_over(Rgba8::rgba(0x00000000)), Rgba8::rgba(0x00000000));
}

#[test]
fn dark_2026_subpalettes_parse_verbatim_with_zero_454545_menu_border() {
    let t = ThemePackage::dark_2026();
    let c = &t.colors;

    // Zero hardcoded #454545 anywhere in Dark 2026 menu chrome.
    assert_eq!(c.menu.border, Rgba8::rgb(0x2A2B2C));
    assert_ne!(c.menu.border, Rgba8::rgb(0x454545));
    assert_eq!(c.menu.separator_background, Rgba8::rgb(0x2A2B2C));
    assert_ne!(c.menu.separator_background, Rgba8::rgb(0x454545));
    assert_eq!(c.menu.background, Rgba8::rgb(0x202122));
    assert_eq!(c.menu.foreground, Rgba8::rgb(0xBFBFBF));
    assert_eq!(c.menu.selection_background, Rgba8::rgba(0x3994BC26));
    assert_eq!(c.menu.selection_foreground, Rgba8::rgb(0xBFBFBF));
    assert_eq!(c.menu.selection_border, Rgba8::rgb(0x3994BC));
    assert_eq!(c.menu.menubar_selection_background, Rgba8::rgb(0x242526));
    assert_eq!(c.menu.menubar_selection_foreground, Rgba8::rgb(0xBFBFBF));

    // Command Center tokens parsed directly from 2026-dark.json.
    assert_eq!(c.command_center.background, Rgba8::rgb(0x191A1B));
    assert_eq!(c.command_center.foreground, Rgba8::rgb(0xBFBFBF));
    assert_eq!(c.command_center.active_background, Rgba8::rgba(0xFFFFFF0F));
    assert_eq!(c.command_center.active_foreground, Rgba8::rgb(0xBFBFBF));
    assert_eq!(c.command_center.border, Rgba8::rgb(0x2E3031));
    assert_eq!(c.command_center.active_border, Rgba8::rgb(0x333536));
    assert_eq!(c.command_center.inactive_foreground, Rgba8::rgb(0x8C8C8C));
    assert_eq!(c.command_center.inactive_border, Rgba8::rgba(0x8C8C8C40));

    // Composited active Command Center swatch over `#191A1B` titlebar.
    assert_rgb_close(
        c.command_center.active_background.composite_over(c.title_bar_bg),
        Rgba8::rgb(0x272829),
        "Dark 2026 commandCenter.activeBackground over titleBar",
    );

    // Input & InputOption tokens synced with flat mirrors.
    assert_eq!(c.input.background, Rgba8::rgb(0x191A1B));
    assert_eq!(c.input.background, c.input_bg);
    assert_eq!(c.input.border, Rgba8::rgb(0x333536));
    assert_eq!(c.input.border, c.input_border);
    assert_eq!(c.input.placeholder_foreground, Rgba8::rgb(0x555555));
    assert_eq!(c.input.focus_border, Rgba8::rgba(0x3994BCB3));
    assert_eq!(c.input.option_active_background, Rgba8::rgb(0x313233));
    assert_eq!(c.input.option_active_border, Rgba8::rgb(0x2A2B2C));
    assert_eq!(c.input.option_active_foreground, Rgba8::rgb(0xBFBFBF));
    assert_eq!(c.input.option_hover_background, Rgba8::rgba(0x5A5D5E80));

    // Button & Toolbar.
    assert_eq!(c.button.background, Rgba8::rgb(0x297AA0));
    assert_eq!(c.button.foreground, Rgba8::rgb(0xFFFFFF));
    assert_eq!(c.button.hover_background, Rgba8::rgb(0x2B7DA3));
    assert_eq!(c.button.border, Rgba8::rgb(0x297AA0));
    assert_eq!(c.button.secondary_hover_background, Rgba8::rgba(0xFFFFFF10));
    assert_eq!(c.button.toolbar_active_background, Rgba8::rgba(0xFFFFFF33));
    assert_eq!(c.button.toolbar_hover_background, Rgba8::rgba(0x5A5D5E4F));

    // Breadcrumbs & Keybinding labels.
    assert_eq!(c.breadcrumb.background, Rgba8::rgb(0x121314));
    assert_eq!(c.breadcrumb.foreground, Rgba8::rgb(0x8C8C8C));
    assert_eq!(c.breadcrumb.focus_foreground, Rgba8::rgb(0xBFBFBF));
    assert_eq!(c.breadcrumb.active_selection_foreground, Rgba8::rgb(0xBFBFBF));
    assert_eq!(c.keybinding_label.foreground, Rgba8::rgb(0xCCCCCC));
    assert_eq!(c.keybinding_label.background, Rgba8::rgba(0x8080802B));
    assert_eq!(c.keybinding_label.border, Rgba8::rgba(0x33333399));
    assert_eq!(c.keybinding_label.bottom_border, Rgba8::rgba(0x44444499));

    // Widget & Surface.
    assert_eq!(c.widget_surface.surface_background, Rgba8::rgb(0x191A1B));
    assert_eq!(c.widget_surface.surface_border, Rgba8::rgb(0x242526));
    assert_eq!(c.widget_surface.editor_widget_background, Rgba8::rgb(0x202122));
    assert_eq!(c.widget_surface.editor_widget_foreground, Rgba8::rgb(0xBFBFBF));
    assert_eq!(c.widget_surface.editor_widget_border, Rgba8::rgb(0x2A2B2C));
    assert_eq!(c.widget_surface.editor_hover_widget_background, Rgba8::rgb(0x202122));
    assert_eq!(c.widget_surface.editor_hover_widget_border, Rgba8::rgb(0x2A2B2C));
    assert_eq!(c.widget_surface.badge_background, Rgba8::rgb(0x307E9F));
    assert_eq!(c.widget_surface.badge_foreground, Rgba8::rgb(0xFFFFFF));
    assert_eq!(c.widget_surface.scrollbar_shadow, Rgba8::rgba(0x191B1D4D));
    assert_eq!(c.widget_surface.scrollbar_slider_background, Rgba8::rgba(0xA8A9AA85));
    assert_eq!(c.widget_surface.scrollbar_slider_hover_background, Rgba8::rgba(0xA8A9AA90));
    assert_eq!(c.widget_surface.scrollbar_slider_active_background, Rgba8::rgba(0xA8A9AA9C));
    assert_eq!(c.widget_surface.sash_hover_border, Rgba8::rgba(0x3994BCB3));
    assert_eq!(c.widget_surface.side_bar_drop_background, Rgba8::rgba(0x3994BC1A));
}

#[test]
fn light_2026_dark_modern_and_light_modern_parse_and_derive_tokens() {
    let l26 = ThemePackage::light_2026().colors;
    assert_eq!(l26.command_center.background, Rgba8::rgb(0xFFFFFF));
    assert_eq!(l26.command_center.border, Rgba8::rgba(0xD8D8D8AA));
    assert_eq!(l26.command_center.active_background, Rgba8::rgba(0xDADADA4F));
    assert_eq!(l26.menu.background, Rgba8::rgb(0xFAFAFD));
    assert_eq!(l26.menu.border, Rgba8::rgb(0xE4E5E6));
    assert_eq!(l26.menu.separator_background, Rgba8::rgb(0xEEEEF1));
    assert_eq!(l26.menu.selection_background, Rgba8::rgba(0x0069CC1A));
    assert_eq!(l26.button.secondary_background, Rgba8::rgb(0xEAEAEA));
    assert_eq!(l26.button.toolbar_hover_background, Rgba8::rgba(0x0000001F));
    assert_eq!(l26.button.toolbar_active_background, Rgba8::rgb(0xD6D6D8));
    assert_eq!(l26.widget_surface.scrollbar_shadow, Rgba8::rgba(0x00000000));
    assert_eq!(l26.widget_surface.widget_shadow, Rgba8::rgba(0x00000000));
    assert_eq!(l26.widget_surface.surface_border, Rgba8::rgb(0xE4E5E6));
    assert_eq!(l26.widget_surface.editor_hover_widget_border, Rgba8::rgb(0xE4E5E6));

    // Dark Modern inherits Command Center defaults (rgba(255,255,255,0.05) / 0.08).
    let dm = ThemePackage::dark_modern().colors;
    assert_eq!(dm.command_center.background, Rgba8::rgba(0xFFFFFF0D));
    assert_eq!(dm.command_center.active_background, Rgba8::rgba(0xFFFFFF14));
    assert_eq!(dm.input.option_active_background, Rgba8::rgba(0x2489DB82));
    assert_eq!(dm.input.option_active_border, Rgba8::rgb(0x2488DB));
    assert_eq!(dm.keybinding_label.foreground, Rgba8::rgb(0xCCCCCC));
    assert_eq!(dm.widget_surface.editor_widget_border, dm.widget_surface.editor_widget_foreground.with_alpha(51));
    // Rust const fallback default must never hardcode #454545.
    assert_ne!(WorkbenchColors::dark_modern().menu.border, Rgba8::rgb(0x454545));

    // Light Modern inherits Command Center light defaults (rgba(0,0,0,0.05) / 0.08).
    let lm = ThemePackage::light_modern().colors;
    assert_eq!(lm.command_center.background, Rgba8::rgba(0x0000000D));
    assert_eq!(lm.command_center.active_background, Rgba8::rgba(0x00000014));
    assert_eq!(lm.menu.border, Rgba8::rgb(0xCECECE));
    assert_eq!(lm.menu.selection_background, Rgba8::rgb(0x005FB8));
    assert_eq!(lm.menu.selection_foreground, Rgba8::rgb(0xFFFFFF));
    assert_eq!(lm.input.option_active_background, Rgba8::rgb(0xBED6ED));
    assert_eq!(lm.keybinding_label.foreground, Rgba8::rgb(0x3B3B3B));
    assert_eq!(lm.widget_surface.surface_border, Rgba8::rgb(0xE5E5E5));
}

#[test]
fn minimal_theme_derives_subpalettes_without_454545() {
    let dark_min = ThemeLoader::load_from_jsonc(
        "min-dark",
        r##"{
            "name": "Min Dark",
            "type": "dark",
            "colors": {
                "foreground": "#D0D0D0",
                "titleBar.activeBackground": "#1A1B1C",
                "sideBar.background": "#1E1F20",
                "editor.background": "#141516",
                "surface.border": "#303336"
            }
        }"##,
    )
    .expect("parse min dark");
    assert_eq!(dark_min.colors.command_center.background, Rgba8::rgba(0xFFFFFF0D));
    assert_eq!(dark_min.colors.command_center.active_background, Rgba8::rgba(0xFFFFFF14));
    assert_eq!(dark_min.colors.command_center.border, Rgba8::rgba(0xD0D0D033));
    assert_eq!(dark_min.colors.menu.border, Rgba8::rgb(0x303336));
    assert_eq!(dark_min.colors.menu.separator_background, Rgba8::rgb(0x303336));
    assert_ne!(dark_min.colors.menu.border, Rgba8::rgb(0x454545));

    let light_min = ThemeLoader::load_from_jsonc(
        "min-light",
        r##"{
            "name": "Min Light",
            "type": "light",
            "colors": {
                "foreground": "#222222",
                "titleBar.activeBackground": "#F5F5F7",
                "sideBar.background": "#F5F5F7",
                "editor.background": "#FFFFFF",
                "surface.border": "#DCDCE0"
            }
        }"##,
    )
    .expect("parse min light");
    assert_eq!(light_min.colors.command_center.background, Rgba8::rgba(0x0000000D));
    assert_eq!(light_min.colors.command_center.active_background, Rgba8::rgba(0x00000014));
    assert_eq!(light_min.colors.menu.border, Rgba8::rgb(0xDCDCE0));
}

#[test]
fn color_customizations_override_all_subpalettes_and_sync_mirrors() {
    let base = ThemePackage::dark_2026();
    let custom = json!({
        "commandCenter.background": "#FFFFFF12",
        "commandCenter.border": "#404244",
        "menu.border": "#303336",
        "menu.separatorBackground": "#2C2E30",
        "input.background": "#101112",
        "focusBorder": "#44AAEE",
        "badge.background": "#CC4422",
        "button.background": "#2288CC",
        "toolbar.hoverBackground": "#FFFFFF1A",
        "breadcrumb.focusForeground": "#EEEEEE",
        "keybindingLabel.bottomBorder": "#555555AA",
        "editorHoverWidget.border": "#3A3D40",
        "scrollbarSlider.hoverBackground": "#BBBBBBAA",
        "sash.hoverBorder": "#55BBFF",
        "sideBar.dropBackground": "#2288CC22",
        "[Dark 2026]": {
            "surface.border": "#323436",
            "inputOption.activeBorder": "#66CCFF",
            "menubar.selectionBackground": "#2A2C2E"
        }
    });

    let next = base.with_color_customizations(&custom);
    let c = &next.colors;

    // Base theme stays completely untouched.
    assert_eq!(base.colors.menu.border, Rgba8::rgb(0x2A2B2C));
    assert_eq!(base.colors.command_center.background, Rgba8::rgb(0x191A1B));

    assert_eq!(c.command_center.background, Rgba8::rgba(0xFFFFFF12));
    assert_eq!(c.command_center.border, Rgba8::rgb(0x404244));
    assert_eq!(c.menu.border, Rgba8::rgb(0x303336));
    assert_eq!(c.menu.separator_background, Rgba8::rgb(0x2C2E30));
    assert_eq!(c.menu.menubar_selection_background, Rgba8::rgb(0x2A2C2E));
    assert_eq!(c.input.background, Rgba8::rgb(0x101112));
    assert_eq!(c.input_bg, Rgba8::rgb(0x101112));
    assert_eq!(c.input.focus_border, Rgba8::rgb(0x44AAEE));
    assert_eq!(c.focus_border, Rgba8::rgb(0x44AAEE));
    assert_eq!(c.input.option_active_border, Rgba8::rgb(0x66CCFF));
    assert_eq!(c.badge_bg, Rgba8::rgb(0xCC4422));
    assert_eq!(c.widget_surface.badge_background, Rgba8::rgb(0xCC4422));
    assert_eq!(c.button.background, Rgba8::rgb(0x2288CC));
    assert_eq!(c.button.toolbar_hover_background, Rgba8::rgba(0xFFFFFF1A));
    assert_eq!(c.breadcrumb.focus_foreground, Rgba8::rgb(0xEEEEEE));
    assert_eq!(c.keybinding_label.bottom_border, Rgba8::rgba(0x555555AA));
    assert_eq!(c.widget_surface.surface_border, Rgba8::rgb(0x323436));
    assert_eq!(c.card_border, Rgba8::rgb(0x323436));
    assert_eq!(c.widget_surface.editor_hover_widget_border, Rgba8::rgb(0x3A3D40));
    assert_eq!(c.widget_surface.scrollbar_slider_hover_background, Rgba8::rgba(0xBBBBBBAA));
    assert_eq!(c.widget_surface.sash_hover_border, Rgba8::rgb(0x55BBFF));
    assert_eq!(c.widget_surface.side_bar_drop_background, Rgba8::rgba(0x2288CC22));
}

#[test]
fn registry_colors_inherit_and_respect_explicit_overrides() {
    for colors in [WorkbenchColors::dark_modern(), WorkbenchColors::light_modern()] {
        let w = colors.widget_surface;
        assert_eq!(w.editor_widget_border, w.editor_widget_foreground.with_alpha(51));
        assert_eq!(w.editor_hover_widget_border, w.editor_widget_border);
    }
    let dark = ThemePackage::dark_2026().colors;
    let light = ThemePackage::light_2026().colors;
    assert_eq!(dark.menu.background, Rgba8::rgb(0x202122));
    assert_eq!(dark.disabled_fg, Rgba8::rgb(0x555555));
    assert_eq!(light.disabled_fg, Rgba8::rgb(0xbbbbbb));
    assert_eq!(dark.icon_fg, Rgba8::rgb(0x8c8c8c));
    assert_eq!(light.icon_fg, Rgba8::rgb(0x606060));
    assert_eq!(dark.quick_input_title_bg, dark.quick_input_bg);
    assert_eq!(light.quick_input_focus_icon_fg, Some(light.quick_input_list_focus_fg));
    assert_eq!(dark.range_highlight_bg, Rgba8::rgba(0xffffff13));
    assert_eq!(light.range_highlight_bg, Rgba8::rgba(0x00000015));
    assert_eq!(dark.symbol_icon_fg("symbol-method"), Rgba8::rgb(0xb180d7));
    assert_eq!(light.symbol_icon_fg("symbol-interface"), Rgba8::rgb(0x007acc));
    assert_eq!(dark.symbol_icon_fg("symbol-enum"), Rgba8::rgb(0xee9d28));
    assert_eq!(light.symbol_icon_fg("symbol-struct"), light.foreground);
    let theme = ThemeLoader::load_from_jsonc("sample", r##"{"type":"light","colors":{
        "foreground":"#182938", "widget.border":"#123456", "editorWidget.foreground":"#01020380",
        "list.activeSelectionIconForeground":"#223344", "dropdown.background":"#102030"
    }}"##).unwrap();
    let c = &theme.colors;
    assert_eq!(c.widget_border, Rgba8::rgb(0x123456));
    assert_eq!(c.widget_surface.editor_widget_border, Rgba8::rgba(0x0102031a));
    assert_eq!(c.dropdown.foreground, c.foreground);
    assert_eq!(c.dropdown.background, Rgba8::rgb(0x102030));
    assert_eq!(c.quick_input_focus_icon_fg.or(c.list_active_icon_fg), Some(Rgba8::rgb(0x223344)));
    let next = theme.with_color_customizations(&json!({
        "symbolIcon.enumeratorMemberForeground":"#456789",
        "symbolIcon.typeParameterForeground":"#555666",
        "editorLightBulb.foreground":"#fe4321",
        "settings.dropdownBackground":"#123456", "settings.dropdownForeground":"#112244",
        "settings.dropdownBorder":"#abcdef", "settings.dropdownListBorder":"#012345",
        "quickInputList.focusIconForeground":"#bbccdd"
    })).colors;
    assert_eq!(next.symbol_icon_fg("symbol-enum-member"), Rgba8::rgb(0x456789));
    assert_eq!(next.symbol_icon_fg("symbol-type-parameter"), Rgba8::rgb(0x555666));
    assert_eq!(next.light_bulb_fg, Rgba8::rgb(0xfe4321));
    assert_eq!(next.dropdown.settings_background, Some(Rgba8::rgb(0x123456)));
    assert_eq!(next.dropdown.settings_foreground, Some(Rgba8::rgb(0x112244)));
    assert_eq!(next.dropdown.settings_border, Some(Rgba8::rgb(0xabcdef)));
    assert_eq!(next.dropdown.settings_list_border, Some(Rgba8::rgb(0x012345)));
    assert_eq!(next.quick_input_focus_icon_fg, Some(Rgba8::rgb(0xbbccdd)));
}

#[test]
fn editor_list_status_and_notification_tokens_follow_the_theme() {
    let dark = ThemePackage::dark_2026();
    let light = ThemePackage::light_2026();
    let classic = ThemePackage::dark_modern();
    for (theme, link, focus, prominent, ruler, whitespace) in [
        (&dark, 0x48A0C7, 0xFFFFFF22, 0x3994BCFF, 0x2A2B2C, 0x8C8C8C4D),
        (&light, 0x0069CC, 0x00000025, 0x0069CCDD, 0xF0F1F2, 0x60606040),
        (&classic, 0x4DAAFC, 0, 0x6E768166, 0x010409, 0xE3E4E229),
    ] {
        let c = &theme.colors;
        assert_eq!(c.text_link_fg, Rgba8::rgb(link));
        assert_eq!(c.list_focus_bg, Rgba8::rgba(focus));
        assert_eq!(c.status_bar_prominent_bg, Rgba8::rgba(prominent));
        assert_eq!(c.editor_overview_ruler_border, Rgba8::rgb(ruler));
        assert_eq!(c.editor_whitespace_fg, Rgba8::rgba(whitespace));
    }
    let c = &dark.colors;
    assert_eq!(classic.colors.picker_group_fg, Rgba8::rgb(0x3794FF));
    assert_eq!(c.picker_group_fg, Rgba8::rgb(0xBFBFBF));
    assert_eq!(c.menu.background, Rgba8::rgb(0x202122));
    assert_eq!(c.editor_indent_guide, Some(Rgba8::rgba(0x8384854D)));
    assert_eq!(c.status_bar_prominent_fg, Some(Rgba8::rgb(0xFFFFFF)));
    assert_eq!(c.notification_bg(), Rgba8::rgb(0x202122));
    assert_eq!(c.notification_fg(), Rgba8::rgb(0xBFBFBF));
    assert_eq!(c.notification_header_bg(true), Rgba8::rgb(0x242526));
    let n = &c.notifications;
    assert_eq!(n.header_fg, Some(c.notification_fg()));
    assert_eq!(n.toast_border, Some(Rgba8::rgb(0x2A2B2C)));
    assert_eq!(n.center_border, n.toast_border);
    assert_eq!(n.border, n.toast_border);
    assert_eq!(n.link_fg, Some(Rgba8::rgb(0x3A94BC)));
    assert_eq!(n.info, n.link_fg);
    assert_eq!(n.warning, Some(Rgba8::rgb(0xCCA700)));
    assert_eq!(n.error, Some(Rgba8::rgb(0xF48771)));
    assert_eq!(c.settings_header_fg, Rgba8::rgb(0xFFFFFF));
    assert_eq!(c.settings_modified, Rgba8::rgba(0xBB800966));
    assert_eq!(c.dropdown.checkbox_bg, Some(Rgba8::rgb(0x242526)));
    assert_eq!(c.dropdown.checkbox_fg, Some(Rgba8::rgb(0x8C8C8C)));
    assert_eq!(c.dropdown.checkbox_border, Some(Rgba8::rgb(0x707070)));
}

#[test]
fn notification_fallbacks_follow_widget_overlays_and_preserve_explicit_tokens() {
    let base = ThemeLoader::load_from_jsonc("custom", r#"{"type":"dark","colors":{}}"#).unwrap();
    let custom = base.with_color_customizations(&json!({
        "editorWidget.background": "#646464",
        "editorWidget.foreground": "#ABCDEF",
        "editorInfo.foreground": "#000102",
        "settings.checkboxBackground": "#010203",
        "settings.checkboxForeground": "#040506",
        "settings.checkboxBorder": "#070809",
        "notificationToast.border": "#12345678",
        "list.focusBackground": "#01020304"
    }));
    let c = &custom.colors;
    assert_eq!(c.notification_bg(), Rgba8::rgb(0x646464));
    assert_eq!(c.notification_fg(), Rgba8::rgb(0xABCDEF));
    assert_eq!(c.notification_header_bg(true), Rgba8::rgb(0x828282));
    assert_eq!(c.notification_header_bg(false), Rgba8::rgb(0x5F5F5F));
    assert_eq!(c.editor_info_fg, Rgba8::rgb(0x000102));
    assert_eq!(c.dropdown.settings_checkbox_bg, Some(Rgba8::rgb(0x010203)));
    assert_eq!(c.dropdown.settings_checkbox_fg, Some(Rgba8::rgb(0x040506)));
    assert_eq!(c.dropdown.settings_checkbox_border, Some(Rgba8::rgb(0x070809)));
    assert_eq!(c.notifications.toast_border, Some(Rgba8::rgba(0x12345678)));
    assert_eq!(c.list_focus_bg, Rgba8::rgba(0x01020304));
    assert_eq!(c.status_bar_prominent_bg, Rgba8::rgba(0x00000080));
    assert_eq!(c.editor_overview_ruler_border, Rgba8::rgba(0x7F7F7F4D));
}
