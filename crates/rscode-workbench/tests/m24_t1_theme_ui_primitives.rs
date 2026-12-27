//! Headless `cpui-test` geometry & token tests for `M24-T1` (`DRS-361` / `ADR-0012`):
//! - Zero `28%` pure-black shell blend (`shell_bg == side_bar_bg` when omitted; verbatim when set)
//! - `tab.hover*`, `panelTitle.*`, `menu.*`, `button.separator` plumbed through `VscPalette`
//! - `VscInputOptionToggle` real Codicon codepoints (`60081`, `60286`, `60216`, `60206`)
//! - `VscTextInput::show_autogrow` height `26.0px ± 0.5px` empty/single-line, capped at `max_height_px`
//! - `VscSplitButton` height `26.0px ± 0.5px`, `22px` chevron trigger, independent hover/click
//! - `VscInsetTabPill` uniform inset pill with `0px` neighbor shift

use cpui::{App, Color, Rect, Style, Ui};
use cpui_test::{Harness, Setup};
use rscode_theme::{Rgba8, ThemeLoader, ThemePackage, WorkbenchColors};
use rscode_workbench::vsc_ui::{
    VscInsetTabPill, VscInsetTabPillStyle, VscPalette, VscSplitButton, VscTextInput,
    codicon_glyph, rgba_to_color, set_active_vsc_palette,
};

struct AutogrowApp {
    colors: WorkbenchColors,
    text: String,
    outer_rect: Rect,
}

impl App for AutogrowApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        set_active_vsc_palette(VscPalette::from_workbench_colors(&self.colors, true));
        ui.container(Style::column().w(260.0).p(8.0).bg(Color::hex(0x191A1B)))
            .children(|ui| {
                let out = VscTextInput::show_autogrow(
                    ui,
                    "scm_commit_test",
                    &mut self.text,
                    "Message (⌘Enter to commit)",
                    26.0,
                    134.0,
                    false,
                );
                self.outer_rect = out.outer_rect;
            });
    }
}

#[test]
fn autogrow_text_input_heights_match_26px_min_and_134px_cap() {
    let colors = ThemePackage::dark_2026().colors;
    let mut h = Harness::with(
        Setup::new()
            .size(320.0, 220.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        AutogrowApp {
            colors,
            text: String::new(),
            outer_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
        },
    );
    h.frame();
    h.frame();
    let empty_h = h.app.outer_rect.h;
    assert!(
        (empty_h - 26.0).abs() <= 0.5,
        "empty autogrow height must be 26.0 ± 0.5px, got {empty_h}"
    );

    h.app.text = "feat: initial commit".to_owned();
    h.frame();
    h.frame();
    let single_h = h.app.outer_rect.h;
    assert!(
        (single_h - 26.0).abs() <= 0.5,
        "single-line autogrow height must be 26.0 ± 0.5px, got {single_h}"
    );

    h.app.text = "line1\nline2\nline3".to_owned();
    h.frame();
    h.frame();
    let multi_h = h.app.outer_rect.h;
    assert!(
        multi_h > 26.5 && multi_h < 134.0,
        "3-line autogrow height must grow above 26px and stay below 134px, got {multi_h}"
    );

    h.app.text = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12".to_owned();
    h.frame();
    h.frame();
    let capped_h = h.app.outer_rect.h;
    assert!(
        (capped_h - 134.0).abs() <= 0.5,
        "overflowing autogrow height must cap at 134.0 ± 0.5px, got {capped_h}"
    );
}

struct SplitButtonApp {
    colors: WorkbenchColors,
    outer_rect: Rect,
    primary_rect: Rect,
    chevron_rect: Rect,
    primary_clicks: usize,
    chevron_clicks: usize,
}

impl App for SplitButtonApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        set_active_vsc_palette(VscPalette::from_workbench_colors(&self.colors, true));
        ui.container(Style::column().w(260.0).p(8.0).bg(Color::hex(0x191A1B)))
            .children(|ui| {
                let out = VscSplitButton::show(ui, "Commit", Some("check"), true);
                self.outer_rect = out.outer_rect;
                self.primary_rect = out.primary_resp.rect();
                self.chevron_rect = out.chevron_resp.rect();
                if out.primary_clicked {
                    self.primary_clicks += 1;
                }
                if out.chevron_clicked {
                    self.chevron_clicks += 1;
                }
            });
    }
}

#[test]
fn split_button_height_is_28px_with_independent_22px_chevron_trigger() {
    let colors = ThemePackage::dark_2026().colors;
    let mut h = Harness::with(
        Setup::new()
            .size(320.0, 120.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        SplitButtonApp {
            colors,
            outer_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            primary_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            chevron_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            primary_clicks: 0,
            chevron_clicks: 0,
        },
    );
    h.frame();
    h.frame();
    assert!(
        (h.app.outer_rect.h - 26.0).abs() <= 0.5,
        "VscSplitButton height must be 26.0 ± 0.5px, got {}",
        h.app.outer_rect.h
    );
    assert!(
        (h.app.chevron_rect.w - 22.0).abs() <= 0.5,
        "VscSplitButton chevron width must be 22.0 ± 0.5px, got {}",
        h.app.chevron_rect.w
    );

    let px = h.app.primary_rect.x + h.app.primary_rect.w * 0.5;
    let py = h.app.primary_rect.y + h.app.primary_rect.h * 0.5;
    h.click_at((px, py));
    assert_eq!(h.app.primary_clicks, 1);
    assert_eq!(h.app.chevron_clicks, 0);

    let cx = h.app.chevron_rect.x + h.app.chevron_rect.w * 0.5;
    let cy = h.app.chevron_rect.y + h.app.chevron_rect.h * 0.5;
    h.click_at((cx, cy));
    assert_eq!(h.app.primary_clicks, 1);
    assert_eq!(h.app.chevron_clicks, 1);
}

struct InsetPillApp {
    rects: [Rect; 2],
}

impl App for InsetPillApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::row().w(300.0).h(32.0).bg(Color::hex(0x191A1B)).items_center())
            .children(|ui| {
                let s = VscInsetTabPillStyle {
                    slot_height: 32.0,
                    inset_y: 3.5,
                    pad_x: 8.0,
                    radius: 4.0,
                    bg: Color::hex(0x000000).alpha(0.0),
                    hover_bg: Color::hex(0x202122),
                    fg: Color::hex(0x8C8C8C),
                    hover_fg: Color::hex(0xBFBFBF),
                    active: false,
                };
                self.rects[0] = VscInsetTabPill::show(ui, 1, s, |ui, fg| {
                    ui.text("lib.rs").text_size(12.0).text_color(fg);
                })
                .rect();
                self.rects[1] = VscInsetTabPill::show(ui, 2, s, |ui, fg| {
                    ui.text("mod.rs").text_size(12.0).text_color(fg);
                })
                .rect();
            });
    }
}

#[test]
fn inset_tab_pill_keeps_zero_neighbor_shift_on_hover() {
    let mut h = Harness::with(
        Setup::new()
            .size(320.0, 64.0)
            .scale(1.0)
            .fonts(cpui_test::fonts())
            .motion(false),
        InsetPillApp {
            rects: [Rect::new(0.0, 0.0, 0.0, 0.0); 2],
        },
    );
    h.frame();
    h.frame();
    let idle_x1 = h.app.rects[1].x;
    assert!(
        (h.app.rects[0].h - 25.0).abs() <= 0.5,
        "editor inset pill height must be 25.0 ± 0.5px, got {}",
        h.app.rects[0].h
    );

    h.move_to((h.app.rects[0].x + 12.0, h.app.rects[0].y + 12.0));
    h.frame();
    assert!(
        (h.app.rects[1].x - idle_x1).abs() <= 0.01,
        "hovering pill 0 must cause 0px shift on neighbor pill 1 (idle={idle_x1}, hover={})",
        h.app.rects[1].x
    );
}

#[test]
fn palette_plumbs_tab_hover_panel_title_menu_and_input_codicons() {
    let dark_2026 = ThemePackage::dark_2026().colors;
    let pal = VscPalette::from_workbench_colors(&dark_2026, true);
    assert_eq!(pal.editor_placeholder_fg, rgba_to_color(dark_2026.editor_placeholder_fg.unwrap()));
    assert_ne!(pal.editor_placeholder_fg, pal.input_placeholder_fg);
    assert_eq!(pal.tab_hover_bg, rgba_to_color(dark_2026.tab_hover_bg));
    assert_eq!(pal.tab_hover_fg, rgba_to_color(dark_2026.tab_hover_fg));
    assert_eq!(pal.tab_unfocused_hover_bg, rgba_to_color(dark_2026.tab_unfocused_hover_bg));
    assert_eq!(pal.tab_hover_border, rgba_to_color(dark_2026.tab_hover_border));
    assert_eq!(pal.panel_title_active_fg, rgba_to_color(dark_2026.panel_title_active_fg));
    assert_eq!(pal.panel_title_inactive_fg, rgba_to_color(dark_2026.panel_title_inactive_fg));
    assert_eq!(pal.panel_title_active_border, rgba_to_color(dark_2026.panel_title_active_border));
    assert_eq!(pal.btn_separator, rgba_to_color(dark_2026.button.separator));
    assert_eq!(dark_2026.shell_bg, Rgba8::rgb(0x191A1B));
    assert_eq!(ThemePackage::light_2026().colors.shell_bg, Rgba8::rgb(0xFAFAFD));
    assert_eq!(dark_2026.menu.background, Rgba8::rgb(0x202122));
    assert_ne!(dark_2026.menu.background, dark_2026.editor_bg);

    // Theme without modernUI.shellBackground must equal sideBar.background (no 28% black blend).
    let custom = ThemeLoader::load_from_jsonc(
        "no-shell-bg",
        r##"{
            "type": "dark",
            "colors": {
                "sideBar.background": "#222428",
                "titleBar.activeBackground": "#222428",
                "editor.background": "#181A1F"
            }
        }"##,
    )
    .expect("load theme");
    assert_eq!(custom.colors.shell_bg, Rgba8::rgb(0x222428));
    assert_ne!(custom.colors.menu.background, custom.colors.editor_bg);
    assert_eq!(
        VscPalette::from_workbench_colors(&custom.colors, false).editor_placeholder_fg,
        rgba_to_color(custom.colors.editor_ghost_text_fg),
    );

    // Exact codepoints from crates/rscode-theme/assets/icons/codicon_mapping.json.
    assert_eq!(codicon_glyph("case-sensitive"), char::from_u32(60081));
    assert_eq!(codicon_glyph("whole-word"), char::from_u32(60286));
    assert_eq!(codicon_glyph("regex"), char::from_u32(60216));
    assert_eq!(codicon_glyph("preserve-case"), char::from_u32(60206));
}
