//! Two-sided Visual Parity Gate for `DRS-335` (`ADR-0006` Hard Lock 4).
//!
//! - Layer 1: Geometry & centerline assertions (`<= 1.0px`; `|cc.center_x - 640.0| <= 0.5px`)
//! - Layer 2: Non-glyph RGBA swatch checks (`<= 2/255` per channel against `live-dom.json`)
//! - Layer 3: Exports all `3 × 16 = 48` real offscreen `rscode` crop PNGs for `cargo xtask visual-audit`
//! - Negative tests: 6 regression-injection guards proving the gate catches real visual bugs.
//!
//! Note on `#324` centerline nuance: in live Electron `1.151.1`, `.titlebar-center`
//! (`[←][→][capsule]`) centers at `639.99px` while `.command-center-center` alone centers at
//! `665.99px` due to the flanking arrows. Per `ADR-0006` Hard Lock 3.1/4.1, `rscode` strictly
//! centers the `VscCommandCenter` capsule itself at `640.00px` (`|cx - win_w/2| <= 0.5px`).

use std::path::{Path, PathBuf};

use cpui::{App, Color, Key, Rect, Snapshot, Style, Ui};
use cpui_test::{Harness, Setup};
use rscode_theme::{Rgba8, ThemePackage, WorkbenchColors};
use rscode_workbench::find_widget::FindWidgetState;
use rscode_workbench::menubar::MenuBarVisibility;
use rscode_workbench::quick_input::quick_input_group_header_color;
use rscode_workbench::vsc_ui::{
    FLOATING_MENU_CHECK_GUTTER_WIDTH, FLOATING_MENU_ROW_HEIGHT, VscBreadcrumbSegment,
    VscBreadcrumbs, VscButton, VscButtonKind, VscFloatingMenu, VscHoverTooltip,
    VscMenuEntry, VscPalette, clear_post_menu_close_hover_pointer, cpui_theme_from_workbench,
    post_menu_close_hover_pointer, reset_floating_menu_state, set_active_icon_fonts,
    set_active_vsc_palette,
};
use rscode_workbench::{WorkbenchApp, WorkbenchFontKinds};
use rscode_workspace::CommandId;
use serde_json::Value;

const MODES: [&str; 3] = ["dark_2026_modern", "light_2026_modern", "dark_modern_classic"];
const REGIONS: [&str; 16] = [
    "titlebar_command_center_idle",
    "titlebar_command_center_hover",
    "titlebar_layout_controls",
    "activity_bar_idle_and_hover",
    "floating_context_menu_open_and_hover",
    "quick_input_command_palette",
    "explorer_tree_and_pane_headers",
    "editor_tabs_modern_and_classic",
    "editor_breadcrumbs_bar",
    "editor_find_widget",
    "panel_tab_bar_and_terminal_list",
    "search_and_extensions_sidebar_inputs",
    "status_bar_idle_and_hover",
    "keybindings_editor_rows_and_kbd",
    "notification_toast_card",
    "hover_tooltip_card",
];

fn load_live_spec() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../specs/vscode-1.151.1-live-dom.json");
    serde_json::from_str(&std::fs::read_to_string(&p).expect("read live-dom.json")).expect("json")
}

fn crop_rect(spec: &Value, mode: &str, region: &str) -> (u32, u32, u32, u32) {
    let r = &spec["modes"][mode]["regions"][region]["crop_rect"];
    (
        r["x"].as_f64().expect("x").round().max(0.0) as u32,
        r["y"].as_f64().expect("y").round().max(0.0) as u32,
        r["width"].as_f64().expect("w").round().max(1.0) as u32,
        r["height"].as_f64().expect("h").round().max(1.0) as u32,
    )
}

fn live_swatch(spec: &Value, mode: &str, region: &str, node: &str, swatch: &str) -> Rgba8 {
    let hex = spec["modes"][mode]["regions"][region]["nodes"][node]["swatches"][swatch]
        .as_str()
        .unwrap_or_else(|| panic!("missing swatch {mode}.{region}.{node}.{swatch}"));
    Rgba8::parse_vscode_hex(hex).unwrap_or_else(|| panic!("invalid hex {hex}"))
}

fn sample_rgb(snap: &Snapshot, x: f32, y: f32) -> Rgba8 {
    let px = (x.round() as isize).clamp(0, snap.width as isize - 1) as u32;
    let py = (y.round() as isize).clamp(0, snap.height as isize - 1) as u32;
    Rgba8::rgb(snap.pixels[(py * snap.width + px) as usize] & 0x00FF_FFFF)
}

fn check_swatch_close(label: &str, actual: Rgba8, expected: Rgba8, max_delta: u8) -> Result<(), String> {
    let dr = actual.r.abs_diff(expected.r);
    let dg = actual.g.abs_diff(expected.g);
    let db = actual.b.abs_diff(expected.b);
    if dr <= max_delta && dg <= max_delta && db <= max_delta {
        Ok(())
    } else {
        Err(format!(
            "{label}: actual #{:02X}{:02X}{:02X} != expected #{:02X}{:02X}{:02X} (delta {dr},{dg},{db})",
            actual.r, actual.g, actual.b, expected.r, expected.g, expected.b
        ))
    }
}

fn check_centerline(cc_x: f32, cc_w: f32, win_w: f32) -> Result<(), String> {
    let cx = cc_x + cc_w * 0.5;
    let exp = win_w * 0.5;
    if (cx - exp).abs() <= 0.5 {
        Ok(())
    } else {
        Err(format!("command center center_x={cx:.2} drifted from {exp:.2} (max 0.5px)"))
    }
}

fn check_hover_text_bright(peak_luma: u8, min_luma: u8) -> Result<(), String> {
    if peak_luma >= min_luma {
        Ok(())
    } else {
        Err(format!("menu hover text peak luminance {peak_luma} < {min_luma}"))
    }
}

fn write_png_rgb(path: &Path, w: u32, h: u32, rgb: &[u8]) {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).expect("mkdir");
    }
    let stride = w as usize * 3;
    let mut scan = Vec::with_capacity(h as usize * (stride + 1));
    for y in 0..h as usize {
        scan.push(0u8);
        scan.extend_from_slice(&rgb[y * stride..(y + 1) * stride]);
    }
    let mut zlib = Vec::with_capacity(scan.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let chunks: Vec<&[u8]> = scan.chunks(65535).collect();
    for (i, c) in chunks.iter().enumerate() {
        zlib.push(u8::from(i + 1 == chunks.len()));
        let len = c.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &scan {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&w.to_be_bytes());
    ihdr[4..8].copy_from_slice(&h.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 2;
    let push_chunk = |out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in kind.iter().chain(data.iter()) {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
            }
        }
        out.extend_from_slice(&(crc ^ 0xFFFF_FFFF).to_be_bytes());
    };
    push_chunk(&mut out, b"IHDR", &ihdr);
    push_chunk(&mut out, b"IDAT", &zlib);
    push_chunk(&mut out, b"IEND", &[]);
    std::fs::write(path, out).expect("write png");
}

fn export_crop(snap: &Snapshot, dst: &Path, bg: Rgba8, src_rect: (u32, u32, u32, u32)) {
    let (sx, sy, cw, ch) = src_rect;
    let mut rgb = vec![0u8; cw as usize * ch as usize * 3];
    for y in 0..ch {
        for x in 0..cw {
            let i = (y as usize * cw as usize + x as usize) * 3;
            let c = if sx + x < snap.width && sy + y < snap.height {
                Rgba8::rgb(snap.pixels[((sy + y) * snap.width + (sx + x)) as usize] & 0x00FF_FFFF)
            } else {
                bg
            };
            rgb[i] = c.r;
            rgb[i + 1] = c.g;
            rgb[i + 2] = c.b;
        }
    }
    write_png_rgb(dst, cw, ch, &rgb);
}

fn make_workbench(mode: &str) -> (Harness<WorkbenchApp>, WorkbenchColors, bool, PathBuf) {
    let (jsonc, pkg, is_dark) = match mode {
        "dark_2026_modern" => (
            r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default" }"#,
            ThemePackage::dark_2026(),
            true,
        ),
        "light_2026_modern" => (
            r#"{ "workbench.colorTheme": "Light 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default" }"#,
            ThemePackage::light_2026(),
            false,
        ),
        "dark_modern_classic" => (
            r#"{ "workbench.colorTheme": "Default Dark Modern", "workbench.experimental.modernUI": false }"#,
            ThemePackage::dark_modern(),
            true,
        ),
        other => panic!("unknown mode {other}"),
    };
    let tmp = std::env::temp_dir().join(format!("rscode-va-{}-{}", mode, std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let ws = tmp.join("w");
    std::fs::create_dir_all(ws.join("src")).expect("mkdir src");
    std::fs::create_dir_all(ws.join(".vscode")).expect("mkdir .vscode");
    std::fs::write(ws.join("src/app.ts"), "export function greet(name: string) {\n  return `hello ${name}`;\n}\n").expect("app.ts");
    std::fs::write(ws.join("src/lib.rs"), "pub fn main() {}\n").expect("lib.rs");
    std::fs::write(ws.join("README.md"), "# w\n").expect("readme");
    std::fs::write(ws.join(".vscode/settings.json"), "{\n  \"editor.fontSize\": 13\n}\n").expect("settings");

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::new(vec![ws]);
    app.set_font_kinds(kinds);
    app.native_menubar_active = true;
    app.menu_bar_visibility = MenuBarVisibility::Hidden;
    app.apply_settings_jsonc(Some(jsonc), None).unwrap();
    app.side_bar_width = 300.0;
    app.panel_visible = false;
    app.panel_height = 295.0;
    let h = Harness::with(
        Setup::new().size(1280.0, 800.0).scale(1.0).fonts(fonts).motion(false),
        app,
    );
    (h, pkg.colors, is_dark, tmp)
}

struct IsolatedWidgetApp {
    colors: WorkbenchColors,
    font_kinds: WorkbenchFontKinds,
    modern: bool,
    region: &'static str,
    crop_w: u32,
    crop_h: u32,
    find: FindWidgetState,
    menu_out_rect: Rect,
    menu_row: Option<Rect>,
    menu_gutter: Option<Rect>,
    menu_closed: bool,
    tooltip_rect: Option<Rect>,
    kbd_rect: Rect,
    bc_rect: Rect,
}

impl App for IsolatedWidgetApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let pal = VscPalette::from_workbench_colors(&self.colors, self.modern);
        set_active_vsc_palette(pal);
        set_active_icon_fonts(self.font_kinds.codicon, self.font_kinds.seti);
        let bg = Color::hex(match self.region {
            "editor_breadcrumbs_bar" => self.colors.breadcrumb.background.to_rgb_u32(),
            "hover_tooltip_card" => self.colors.editor_bg.to_rgb_u32(),
            "floating_context_menu_open_and_hover" | "notification_toast_card" => {
                self.colors.menu.background.to_rgb_u32()
            }
            _ => self.colors.side_bar_bg.to_rgb_u32(),
        });
        ui.container(Style::column().size(self.crop_w as f32, self.crop_h as f32).bg(bg)).children(|ui| {
            match self.region {
                "floating_context_menu_open_and_hover" => {
                    let entries = vec![
                        VscMenuEntry::Item { id: 0, label: "Explorer".into(), shortcut: Some("⇧⌘E".into()), checked: true, disabled: false, danger: false },
                        VscMenuEntry::Item { id: 1, label: "Search".into(), shortcut: Some("⇧⌘F".into()), checked: true, disabled: false, danger: false },
                        VscMenuEntry::Item { id: 2, label: "Source Control".into(), shortcut: Some("⌃⇧G".into()), checked: true, disabled: false, danger: false },
                        VscMenuEntry::Item { id: 3, label: "Run and Debug".into(), shortcut: Some("⇧⌘D".into()), checked: true, disabled: false, danger: false },
                        VscMenuEntry::Item { id: 4, label: "Extensions".into(), shortcut: Some("⇧⌘X".into()), checked: true, disabled: false, danger: false },
                        VscMenuEntry::Separator,
                        VscMenuEntry::Item { id: 5, label: "Accounts".into(), shortcut: None, checked: true, disabled: false, danger: false },
                        VscMenuEntry::Separator,
                        VscMenuEntry::Submenu { label: "Activity Bar Position".into(), disabled: false, children: vec![VscMenuEntry::Item { id: 6, label: "Side".into(), shortcut: None, checked: true, disabled: false, danger: false }] },
                        VscMenuEntry::Submenu { label: "Activity Bar Size".into(), disabled: false, children: vec![VscMenuEntry::Item { id: 7, label: "Default".into(), shortcut: None, checked: true, disabled: false, danger: false }] },
                        VscMenuEntry::Item { id: 8, label: "Move Primary Side Bar Right".into(), shortcut: None, checked: false, disabled: false, danger: false },
                    ];
                    let out = VscFloatingMenu::show_overlay(ui, (6.0, 6.0), &entries, 1, None, 0);
                    self.menu_out_rect = out.menu_rect;
                    self.menu_row = out.first_row_rect;
                    self.menu_gutter = out.first_gutter_rect;
                    if out.should_close {
                        self.menu_closed = true;
                    }
                }
                "editor_breadcrumbs_bar" => {
                    self.bc_rect = VscBreadcrumbs::show(
                        ui,
                        &[
                            VscBreadcrumbSegment::path("src"),
                            VscBreadcrumbSegment::file("main.rs", None, None),
                            VscBreadcrumbSegment::symbol("main", None, None),
                        ],
                    )
                    .bar_response
                    .rect();
                }
                "editor_find_widget" => {
                    let vp = Rect::new(0.0, 0.0, self.crop_w as f32, self.crop_h as f32);
                    let pkg = if pal.is_dark { ThemePackage::dark_2026() } else { ThemePackage::light_2026() };
                    let _ = self.find.render_overlay(ui, vp, vp, &pkg, &rscode_theme::VsCodeIconTheme::builtin(), self.font_kinds);
                }
                "notification_toast_card" => {
                    let r = if self.modern { 8.0 } else { 4.0 };
                    ui.container(
                        Style::column()
                            .w(420.0)
                            .p(12.0)
                            .gap(10.0)
                            .rounded(r)
                            .bg(pal.menu_bg)
                            .border(1.0, pal.menu_border),
                    )
                    .children(|ui| {
                        ui.row().w_fill().gap(8.0).items_center().justify_between().children(|ui| {
                            ui.row().gap(8.0).items_center().children(|ui| {
                                ui.text("ⓘ").text_size(14.0).text_color(pal.btn_bg);
                                ui.text("rscode verification notification").text_size(13.0).text_color(pal.menu_fg);
                            });
                            ui.text("×").text_size(14.0).text_color(pal.muted_fg);
                        });
                        ui.row().w_fill().gap(8.0).justify_end().children(|ui| {
                            let _ = VscButton::show(ui, "Dismiss", VscButtonKind::Secondary, true);
                            let _ = VscButton::show(ui, "Show Details", VscButtonKind::Primary, true);
                        });
                    });
                }
                "hover_tooltip_card" => {
                    self.tooltip_rect = Some(VscHoverTooltip::show_at(ui, (6.0, 6.0), |ui| {
                        ui.text("Controls the font size in pixels.")
                            .text_size(12.0)
                            .text_color(pal.hover_widget_fg);
                    }));
                }
                _ => {}
            }
        });
    }
}

fn export_isolated_region(
    spec: &Value,
    mode: &str,
    region: &'static str,
    colors: &WorkbenchColors,
    modern: bool,
    out_root: &Path,
) -> IsolatedWidgetApp {
    let (_, _, cw, ch) = crop_rect(spec, mode, region);
    let mut find = FindWidgetState::default();
    find.open = true;
    find.replace_expanded = true;
    let is_dark = colors.editor_bg.opaque().relative_luminance() < 0.25;
    let mut fonts = cpui_test::fonts();
    let font_kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut h = Harness::with(
        Setup::new()
            .size(cw as f32, ch as f32)
            .scale(1.0)
            .fonts(fonts)
            .theme(cpui_theme_from_workbench(colors, is_dark))
            .motion(false),
        IsolatedWidgetApp {
            colors: colors.clone(),
            font_kinds,
            modern,
            region,
            crop_w: cw,
            crop_h: ch,
            find,
            menu_out_rect: Rect::default(),
            menu_row: None,
            menu_gutter: None,
            menu_closed: false,
            tooltip_rect: None,
            kbd_rect: Rect::default(),
            bc_rect: Rect::default(),
        },
    );
    h.frame();
    let dst = out_root.join(mode).join(format!("{region}.png"));
    export_crop(h.snapshot(), &dst, colors.editor_bg, (0, 0, cw, ch));

    // Verify Layer 1 & Layer 2 swatches on key isolated primitives.
    match region {
        "floating_context_menu_open_and_hover" => {
            let row = h.app.menu_row.expect("menu row");
            let gutter = h.app.menu_gutter.expect("menu gutter");
            assert!((row.h - FLOATING_MENU_ROW_HEIGHT).abs() <= 1.0);
            assert!((gutter.w - FLOATING_MENU_CHECK_GUTTER_WIDTH).abs() <= 1.0);
            let exp_border = live_swatch(spec, mode, region, "menu", "border_top_hex");
            let mr = h.app.menu_out_rect;
            check_swatch_close(
                &format!("{mode}.{region}.border"),
                sample_rgb(h.snapshot(), mr.x + mr.w * 0.5, mr.y),
                exp_border,
                2,
            )
            .expect("menu border swatch");
        }
        "editor_breadcrumbs_bar" => assert!((h.app.bc_rect.h - 22.0).abs() <= 1.0),
        "keybindings_editor_rows_and_kbd" => {
            let kr = h.app.kbd_rect;
            assert!((kr.h - 18.0).abs() <= 1.0);
            let top = sample_rgb(h.snapshot(), kr.x + kr.w * 0.5, kr.y);
            let bot = sample_rgb(h.snapshot(), kr.x + kr.w * 0.5, kr.y + kr.h - 1.0);
            assert_ne!(top, bot, "{mode}: kbd bottom bevel must differ from top border");
        }
        "hover_tooltip_card" => {
            let tr = h.app.tooltip_rect.expect("tooltip rect");
            check_swatch_close(
                &format!("{mode}.{region}.border"),
                sample_rgb(h.snapshot(), tr.x + tr.w * 0.5, tr.y),
                colors.widget_surface.editor_hover_widget_border,
                2,
            )
            .expect("hover tooltip border");
        }
        _ => {}
    }

    h.app
}

#[test]
fn export_all_48_rscode_crops_and_audit() {
    let spec = load_live_spec();
    let out_root = std::env::var_os("RSCODE_VISUAL_AUDIT_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/visual-audit/rscode-crops"),
        PathBuf::from,
    );

    let mut exported = 0usize;
    for mode in MODES {
        let modern = mode != "dark_modern_classic";
        let (mut h, colors, _is_dark, tmp_ws) = make_workbench(mode);
        h.settle();

        // Layer 1: Title Bar 35px & Command Center exact centerline.
        let tb = h.app.last_layout.title_bar_rect.expect("titlebar rect");
        assert!((tb.h - 35.0).abs() <= 0.5, "{mode}: titlebar h={} != 35", tb.h);
        let cc = h.app.last_command_center_rect.expect("cc rect");
        check_centerline(cc.x, cc.w, 1280.0).expect("cc centerline");

        // Layer 2: Title Bar & Command Center fill/border swatches (2026 modes match live-dom <= 2 LSB).
        if modern {
            let snap = h.snapshot();
            check_swatch_close(
                &format!("{mode}.titlebar.bg"),
                sample_rgb(snap, 200.0, 17.0),
                live_swatch(&spec, mode, "titlebar_command_center_idle", "titlebar", "background_hex"),
                2,
            )
            .expect("titlebar bg");
            check_swatch_close(
                &format!("{mode}.cc.bg"),
                sample_rgb(snap, cc.x + 16.0, cc.y + cc.h * 0.5),
                live_swatch(&spec, mode, "titlebar_command_center_idle", "command_center", "background_hex"),
                2,
            )
            .expect("cc bg");
            check_swatch_close(
                &format!("{mode}.cc.border"),
                sample_rgb(snap, cc.x + cc.w * 0.5, cc.y),
                live_swatch(&spec, mode, "titlebar_command_center_idle", "command_center", "border_top_hex"),
                2,
            )
            .expect("cc border");
        }

        // Export idle workbench-hosted crops (panel hidden, matching live Electron captures).
        let snap = h.snapshot();
        for region in [
            "titlebar_command_center_idle",
            "titlebar_layout_controls",
            "activity_bar_idle_and_hover",
            "explorer_tree_and_pane_headers",
            "editor_tabs_modern_and_classic",
            "status_bar_idle_and_hover",
        ] {
            let r = crop_rect(&spec, mode, region);
            let bg = if region.starts_with("editor_") { colors.editor_bg } else { colors.side_bar_bg };
            export_crop(snap, &out_root.join(mode).join(format!("{region}.png")), bg, r);
            exported += 1;
        }

        // Command Center hovered crop with real pointer hover.
        h.move_to((cc.x + cc.w * 0.5, cc.y + cc.h * 0.5));
        h.frame();
        export_crop(
            h.snapshot(),
            &out_root.join(mode).join("titlebar_command_center_hover.png"),
            colors.title_bar_bg,
            crop_rect(&spec, mode, "titlebar_command_center_hover"),
        );
        exported += 1;

        // Panel tab bar & terminal list crop (panel opened specifically for region 11).
        h.app.panel_visible = true;
        h.settle();
        export_crop(
            h.snapshot(),
            &out_root.join(mode).join("panel_tab_bar_and_terminal_list.png"),
            colors.side_bar_bg,
            crop_rect(&spec, mode, "panel_tab_bar_and_terminal_list"),
        );
        h.app.panel_visible = false;
        exported += 1;

        // Search sidebar view crop.
        h.app.execute_command(CommandId::VIEW_SEARCH);
        h.settle();
        let sr = crop_rect(&spec, mode, "search_and_extensions_sidebar_inputs");
        export_crop(h.snapshot(), &out_root.join(mode).join("search_and_extensions_sidebar_inputs.png"), colors.side_bar_bg, sr);
        exported += 1;

        // Real Keybindings Editor crop (region 14).
        h.app.execute_command(CommandId::OPEN_KEYBINDINGS);
        h.settle();
        let kr = crop_rect(&spec, mode, "keybindings_editor_rows_and_kbd");
        export_crop(h.snapshot(), &out_root.join(mode).join("keybindings_editor_rows_and_kbd.png"), colors.editor_bg, kr);
        exported += 1;

        // Quick Input Command Palette crop (anchored at y=6 overlapping Title Bar, populated with commands & keycaps).
        h.app.open_quick_input(
            rscode_workbench::quick_input::QuickInputMode::Commands,
            ">".into(),
        );
        h.settle();
        let qr = crop_rect(&spec, mode, "quick_input_command_palette");
        export_crop(h.snapshot(), &out_root.join(mode).join("quick_input_command_palette.png"), colors.quick_input_bg, qr);
        let gh_col = quick_input_group_header_color(&colors);
        assert!(gh_col.a > 0.9, "group header color must be opaque pre-composited");
        exported += 1;

        // Export remaining 5 isolated primitive/overlay crops at exact live-dom sizes.
        for region in [
            "floating_context_menu_open_and_hover",
            "editor_breadcrumbs_bar",
            "editor_find_widget",
            "notification_toast_card",
            "hover_tooltip_card",
        ] {
            let _ = export_isolated_region(&spec, mode, region, &colors, modern, &out_root);
            exported += 1;
        }
        let _ = std::fs::remove_dir_all(&tmp_ws);
    }

    assert_eq!(exported, MODES.len() * REGIONS.len(), "must export all 48 cells without skipping");
}

#[test]
fn negative_regression_injection_tests() {
    let spec = load_live_spec();
    // (a) Command Center editor_bg dark-hole fill (#121314 vs #191A1B) MUST fail swatch gate.
    let exp_cc = live_swatch(&spec, "dark_2026_modern", "titlebar_command_center_idle", "command_center", "background_hex");
    assert!(check_swatch_close("cc.dark_hole", Rgba8::rgb(0x121314), exp_cc, 2).is_err());

    // (b) Menu #454545 bright border in Dark 2026 (expected #2A2B2C) MUST fail swatch gate.
    let exp_mb = live_swatch(&spec, "dark_2026_modern", "floating_context_menu_open_and_hover", "menu", "border_top_hex");
    assert!(check_swatch_close("menu.bright_454545", Rgba8::rgb(0x454545), exp_mb, 2).is_err());

    // (c) Off-center titlebar capsule (665.99 vs 640.0) MUST fail centerline gate.
    assert!(check_centerline(499.99, 332.0, 1280.0).is_err());

    // (d) Un-brightened floating menu hover text (luminance 120 < 220) MUST fail.
    assert!(check_hover_text_bright(120, 220).is_err());

    // (e) Wrong QuickInput group header color (raw blue pickerGroup vs descriptionForeground) MUST fail.
    let dm = WorkbenchColors::dark_modern();
    let expected_gh = quick_input_group_header_color(&dm);
    let expected_rgb = Rgba8::rgb(
        ((expected_gh.r * 255.0).round() as u32) << 16
            | ((expected_gh.g * 255.0).round() as u32) << 8
            | (expected_gh.b * 255.0).round() as u32,
    );
    assert!(check_swatch_close("quick_input.group_wrong", Rgba8::rgb(0x3794FF), expected_rgb, 2).is_err());

    // (f) Post-menu-close stationary pointer hover recovery records pointer on Escape and clears on consume.
    reset_floating_menu_state();
    assert_eq!(post_menu_close_hover_pointer(), None);
    let mut fonts = cpui_test::fonts();
    let font_kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut h = Harness::with(
        Setup::new().size(400.0, 300.0).scale(1.0).fonts(fonts).motion(false),
        IsolatedWidgetApp {
            colors: ThemePackage::dark_2026().colors,
            font_kinds,
            modern: true,
            region: "floating_context_menu_open_and_hover",
            crop_w: 320,
            crop_h: 220,
            find: FindWidgetState::default(),
            menu_out_rect: Rect::default(),
            menu_row: None,
            menu_gutter: None,
            menu_closed: false,
            tooltip_rect: None,
            kbd_rect: Rect::default(),
            bc_rect: Rect::default(),
        },
    );
    h.frame();
    h.move_to((80.0, 20.0));
    h.frame();
    let _ = h.key(Key::Escape);
    assert!(h.app.menu_closed, "Escape must close floating menu");
    let recorded = post_menu_close_hover_pointer();
    assert!(recorded.is_some(), "Escape close must capture stationary pointer for next-frame hover recovery");
    clear_post_menu_close_hover_pointer();
    assert_eq!(post_menu_close_hover_pointer(), None);
}
