//! Deterministic `M25-T2` (`ADR-0013` §2.1, §2.2, §2.6, §2.9 / `DRS-377`) tests.

use cpui_test::{Harness, Role, Setup};
use rscode_theme::{IconThemeProvider, Rgba8, ThemeLoader, ThemePackage, VsCodeIconTheme};
use rscode_workbench::vsc_ui::{VscPalette, rgba_to_color};
use rscode_workbench::{PanelTab, WorkbenchApp};

#[derive(Clone)]
struct Snap {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

fn capture(h: &Harness<WorkbenchApp>) -> Snap {
    let s = h.snapshot();
    Snap {
        width: s.width as usize,
        height: s.height as usize,
        pixels: s.pixels.clone(),
    }
}

fn make_app(theme_id: &str, modern: bool) -> Harness<WorkbenchApp> {
    let mut app = WorkbenchApp::with_platform(Vec::new(), rscode_workspace::Platform::MacOs);
    let json = format!(
        r#"{{ "workbench.colorTheme": "{theme_id}", "workbench.experimental.modernUI": {modern}, "workbench.experimental.enableFrozenViews": true }}"#
    );
    app.apply_settings_jsonc(Some(&json), None)
        .expect("apply settings");
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    h
}

fn px_rgb(snap: &Snap, x: f32, y: f32) -> (u8, u8, u8) {
    let ix = (x.round() as i32).clamp(0, snap.width as i32 - 1) as usize;
    let iy = (y.round() as i32).clamp(0, snap.height as i32 - 1) as usize;
    let p = snap.pixels[iy * snap.width + ix];
    (((p >> 16) & 0xFF) as u8, ((p >> 8) & 0xFF) as u8, (p & 0xFF) as u8)
}

fn rgb_dist(a: (u8, u8, u8), b: (u8, u8, u8)) -> i32 {
    (a.0 as i32 - b.0 as i32)
        .abs()
        .max((a.1 as i32 - b.1 as i32).abs())
        .max((a.2 as i32 - b.2 as i32).abs())
}

fn find_panel_label(h: &Harness<WorkbenchApp>, text: &str) -> cpui_test::Element {
    let panel = h.app.last_layout.panel_rect.expect("panel rect");
    h.all(Role::Label)
        .into_iter()
        .find(|el| {
            el.name() == Some(text)
                && el.center().0 >= panel.x
                && el.center().0 <= panel.right()
                && el.center().1 >= panel.y
                && el.center().1 <= panel.y + 40.0
        })
        .unwrap_or_else(|| panic!("panel header label `{text}` not found"))
}

/// ADR-0013 §2.1 (#1): Terminal `+` button is a symmetric 22x22 rounded(4) hit target with
/// centered codicon and non-overlapping boundary before the profile dropdown `▾`.
#[test]
fn t2_terminal_plus_button_is_symmetric_22x22_and_non_clipping() {
    let mut h = make_app("Dark 2026", true);
    h.app.panel_visible = true;
    h.app.panel_tab = PanelTab::Terminal;
    h.app.new_terminal();
    h.settle();

    let icons = VsCodeIconTheme::builtin_for_appearance(true);
    let add_glyph = icons.codicon_char("add").unwrap().to_string();
    let chev_glyph = icons.codicon_char("chevron-down").unwrap().to_string();

    let add_el = find_panel_label(&h, &add_glyph);
    let (add_cx, add_cy) = add_el.center();
    let chev_el = h
        .all(Role::Label)
        .into_iter()
        .find(|el| {
            el.name() == Some(chev_glyph.as_str())
                && el.center().0 > add_cx
                && (el.center().1 - add_cy).abs() < 4.0
        })
        .expect("chevron-down label next to add");

    let panel = h.app.last_layout.panel_rect.expect("panel rect");
    let hdr_y_lo = panel.y.round() as i32;
    let hdr_y_hi = (panel.y + 34.0).round() as i32;
    let idle = capture(&h);

    // Hover `+` to paint its rounded hover background and measure exact rendered bounds.
    h.move_to((add_cx, add_cy));
    h.frame();
    let hovered = capture(&h);
    let sample_y = (add_cy - 8.0).round() as i32;
    assert!(sample_y >= hdr_y_lo && sample_y <= hdr_y_hi);

    let mut xs = Vec::new();
    for x in (add_cx as i32 - 20)..=(add_cx as i32 + 20) {
        if rgb_dist(px_rgb(&hovered, x as f32, sample_y as f32), px_rgb(&idle, x as f32, sample_y as f32)) > 4 {
            xs.push(x);
        }
    }
    let plus_left = *xs.first().expect("left edge of hovered + button") as f32;
    let plus_right = (*xs.last().expect("right edge of hovered + button") + 1) as f32;
    let plus_w = plus_right - plus_left;
    let plus_center_x = (plus_left + plus_right) * 0.5;

    assert!(
        (plus_w - 22.0).abs() <= 0.5,
        "terminal + button width must be 22.0px, got {plus_w} ({plus_left}..{plus_right})"
    );
    assert!(
        (add_cx - plus_center_x).abs() <= 0.5,
        "terminal + icon center_x ({add_cx}) must match button center_x ({plus_center_x})"
    );

    // Measure chevron hit rect boundary by hovering the chevron glyph.
    let (chev_cx, chev_cy) = chev_el.center();
    h.move_to((chev_cx, chev_cy));
    h.frame();
    let chev_hov = capture(&h);
    let mut cxs = Vec::new();
    for x in (chev_cx as i32 - 16)..=(chev_cx as i32 + 16) {
        if rgb_dist(px_rgb(&chev_hov, x as f32, sample_y as f32), px_rgb(&idle, x as f32, sample_y as f32)) > 4 {
            cxs.push(x);
        }
    }
    let chev_left = *cxs.first().expect("left edge of hovered chevron button") as f32;
    assert!(
        plus_right <= chev_left + 0.5,
        "terminal + right edge ({plus_right}) must not overlap chevron left edge ({chev_left})"
    );
}

/// ADR-0013 §2.2 (#2): Decouple terminal `${process}` title from OSC `0`/`2` `${sequence}`.
#[cfg(unix)]
#[test]
fn t2_terminal_osc_title_preserves_process_title_in_panel_header() {
    use rscode_terminal::{TerminalPalette, TerminalSession};
    use rscode_workbench::terminal_panel::format_terminal_tab_title;
    use std::path::Path;

    assert!(
        Path::new("/bin/zsh").exists(),
        "OSC title test requires /bin/zsh"
    );
    let osc_title = "drs@Drs-MacBook-Pro:~/workspaces/personal/rscode";
    let seq = format!("\x1b]2;{osc_title}\x07");

    let mut h = make_app("Dark 2026", true);
    h.app.panel_visible = true;
    h.app.panel_tab = PanelTab::Terminal;
    if h.app.terminals().is_empty() {
        h.app.new_terminal();
    }
    assert_eq!(h.app.terminals().len(), 1);
    let id = h.app.active_terminal().unwrap().id;
    let mut sess = TerminalSession::spawn_with_options(
        Path::new("."),
        rscode_terminal::TerminalSpawnOptions {
            id,
            shell: Some("/bin/zsh".into()),
            args: vec!["-f".into()],
            title: None,
            cols: 80,
            rows: 24,
            palette: TerminalPalette::dark_modern(),
            scrollback_limit: 1000,
            wake: Box::new(|| {}),
        },
    )
    .expect("spawn /bin/zsh -f without user startup scripts");
    sess.feed_output(seq.as_bytes());
    assert_eq!(sess.process_title(), "zsh");
    assert_eq!(sess.sequence_title(), osc_title);
    assert_eq!(format_terminal_tab_title("${process}", &sess, " - "), "zsh");
    assert_eq!(
        format_terminal_tab_title("${process}${separator}${sequence}", &sess, " - "),
        format!("zsh - {osc_title}")
    );
    assert_eq!(format_terminal_tab_title("${sequence}", &sess, " - "), osc_title);

    *h.app.active_terminal_mut().unwrap() = sess;
    h.settle();
    assert_eq!(find_panel_label(&h, "zsh").name(), Some("zsh"));
    assert!(
        h.all(Role::Label).iter().all(|el| el.name() != Some(osc_title)),
        "panel header must not render raw OSC sequence title by default"
    );
    assert_eq!(h.app.active_terminal().unwrap().sequence_title(), osc_title);
    h.app.apply_settings_jsonc(Some(r#"{"terminal.integrated.tabs.title":"${process}${separator}${sequence}","terminal.integrated.tabs.separator":" / "}"#), None).unwrap();
    h.settle();
    find_panel_label(&h, &format!("zsh / {osc_title}"));
    h.app
        .active_terminal_mut()
        .unwrap()
        .feed_output(b"\x1b]0;next\x07");
    h.settle();
    find_panel_label(&h, "zsh / next");
    h.app.active_terminal_mut().unwrap().feed_output(b"\x1b]2;\x07");
    h.settle();
    assert_eq!(h.app.active_terminal().unwrap().sequence_title(), "");
    find_panel_label(&h, "zsh");
    h.app
        .active_terminal_mut()
        .unwrap()
        .feed_output(b"\x1b]2;tree\x07");
    h.app.new_terminal();
    h.settle();
    assert!(h.find(Role::Label, "zsh / tree").is_some());
    h.app.kill_active_terminal();
    h.app.kill_active_terminal();
}

/// ADR-0013 §2.6 (#6): Hovering an inactive Modern panel tab hides BOTH adjacent `|` dividers
/// with symmetric horizontal slot margins around the hover pill.
#[test]
fn t2_panel_tab_hover_hides_both_adjacent_dividers_with_symmetric_margins() {
    let mut h = make_app("Dark 2026", true);
    h.app.panel_visible = true;
    h.app.panel_tab = PanelTab::Terminal;
    h.settle();

    let panel = h.app.last_layout.panel_rect.expect("panel rect");
    let divider_c = h.app.colors.tab_divider;
    let divider_rgb = (divider_c.r, divider_c.g, divider_c.b);
    let hover_c = h
        .app
        .colors
        .modern_tab_hover_bg
        .blend_over(h.app.colors.connected_tabs_bg);
    let hover_rgb = (hover_c.r, hover_c.g, hover_c.b);

    let output_el = find_panel_label(&h, "Output");
    let debug_el = find_panel_label(&h, "Debug Console");
    let term_el = find_panel_label(&h, "Terminal");
    let problems_el = find_panel_label(&h, "Problems");

    let y_lo = (panel.y + 8.0).round() as i32;
    let y_hi = (panel.y + 24.0).round() as i32;
    let prob_out_x0 = problems_el.rect().right().round() as i32;
    let prob_out_x1 = output_el.rect().x.round() as i32;
    let out_dbg_x0 = output_el.rect().right().round() as i32;
    let out_dbg_x1 = debug_el.rect().x.round() as i32;
    let dbg_term_x0 = debug_el.rect().right().round() as i32;
    let dbg_term_x1 = term_el.rect().x.round() as i32;

    // Locate exact 1px divider column in idle frame (a column differing from rail_bg along >= 14/17 rows).
    let rail_c = h.app.colors.connected_tabs_bg;
    let rail_rgb = (rail_c.r, rail_c.g, rail_c.b);
    let find_divider_col = |snap: &Snap, x0: i32, x1: i32| -> Option<i32> {
        (x0..=x1).find(|&x| {
            let line_hits = (y_lo..=y_hi)
                .filter(|&y| {
                    let c = px_rgb(snap, x as f32, y as f32);
                    rgb_dist(c, divider_rgb) <= 2 && rgb_dist(c, rail_rgb) > 4
                })
                .count();
            let above = px_rgb(snap, x as f32, (y_lo - 3) as f32);
            line_hits >= 14 && rgb_dist(above, rail_rgb) <= 2
        })
    };

    // Idle state MUST render the 1x16 vertical dividers between adjacent inactive tabs.
    let idle = capture(&h);
    let left_div_x = find_divider_col(&idle, prob_out_x0, prob_out_x1)
        .expect("idle panel tab bar must draw | divider between Problems and Output");
    let right_div_x = find_divider_col(&idle, out_dbg_x0, out_dbg_x1)
        .expect("idle panel tab bar must draw | divider between Output and Debug Console");

    // Hover `Output`: BOTH left (Problems|Output) and right (Output|Debug Console) dividers vanish.
    h.move_to(output_el.center());
    h.frame();
    let hov_out = capture(&h);
    assert_eq!(
        find_divider_col(&hov_out, left_div_x - 2, left_div_x + 2),
        None,
        "hovering Output must hide left | divider at x={left_div_x}"
    );
    assert_eq!(
        find_divider_col(&hov_out, right_div_x - 2, right_div_x + 2),
        None,
        "hovering Output must hide right | divider at x={right_div_x}"
    );

    // Hover `Debug Console` (adjacent to active `Terminal`): no left `|` divider, no right `|` divider,
    // and symmetric horizontal pill padding inside its slot.
    h.move_to(debug_el.center());
    h.frame();
    let hov_dbg = capture(&h);
    assert_eq!(
        find_divider_col(&hov_dbg, right_div_x - 2, right_div_x + 2),
        None,
        "hovering Debug Console must hide left | divider at x={right_div_x}"
    );
    assert_eq!(
        find_divider_col(&hov_dbg, dbg_term_x0, dbg_term_x1),
        None,
        "hovering Debug Console must not leave any | divider adjacent to active Terminal"
    );

    // Measure horizontal pill edges above glyph ink by diffing against idle frame.
    let py = (panel.y + 7.0).round() as usize;
    let seam = dbg_term_x1 - 16;
    // The 7px concave arc starts at different rows in each column. Compare the
    // actual idle shoulder to the last solid pill pixel above it, including AA.
    let top = panel.y.round() as i32;
    let mut overlap_columns = 0;
    for x in seam - 7..seam {
        let color = |snap: &Snap, y: i32| px_rgb(snap, x as f32, y as f32);
        let shoulder_top = (top + 26..=top + 32)
            .find(|&y| color(&idle, y) != rail_rgb)
            .expect("visible shoulder or bottom stroke");
        let is_pill = |y| rgb_dist(color(&hov_dbg, y), hover_rgb) <= 1;
        if let Some(pill_bottom) = (top + 16..=top + 32).rev().find(|&y| is_pill(y)) {
            assert!(pill_bottom < shoulder_top, "pill touches shoulder at {x}");
            overlap_columns += 1;
        }
        for y in shoulder_top..=top + 32 {
            assert!(!is_pill(y));
            assert_eq!(color(&hov_dbg, y), color(&idle, y), "shoulder changed at {x},{y}");
        }
    }
    assert!(overlap_columns >= 4);
    let mut pill_xs = Vec::new();
    for x in out_dbg_x0..dbg_term_x1 {
        if rgb_dist(
            px_rgb(&hov_dbg, x as f32, py as f32),
            px_rgb(&idle, x as f32, py as f32),
        ) > 4
        {
            pill_xs.push(x);
        }
    }
    assert!(
        !pill_xs.is_empty(),
        "hovered Debug Console pill must render hover_bg"
    );
    let pill_left = *pill_xs.first().unwrap() as f32;
    let pill_right = (*pill_xs.last().unwrap() + 1) as f32;
    let (dbg_left_edge, dbg_right_edge) = (debug_el.rect().x, debug_el.rect().right());
    let left_pad = dbg_left_edge - pill_left;
    let right_pad = pill_right - dbg_right_edge;
    assert!(
        (left_pad - right_pad).abs() <= 1.0,
        "hovered Debug Console pill must have symmetric horizontal padding: left_pad={left_pad}, right_pad={right_pad}"
    );
}

/// ADR-0013 §2.9 (#9): Parse `statusBarItem.hoverForeground` and brighten text/icons on hover
/// across both 2026 and both Modern themes.
#[test]
fn t2_status_bar_hover_foreground_brightens_item_text() {
    let d26 = ThemePackage::dark_2026();
    let l26 = ThemePackage::light_2026();
    let dm = ThemePackage::dark_modern();
    let lm = ThemePackage::light_modern();

    assert_eq!(d26.colors.status_bar_item_hover_fg, Rgba8::rgb(0xFFFFFF));
    assert_eq!(d26.colors.status_bar_fg, Rgba8::rgb(0x8C8C8C));
    assert_eq!(l26.colors.status_bar_item_hover_fg, Rgba8::rgb(0x000000));
    assert_eq!(l26.colors.status_bar_fg, Rgba8::rgb(0x606060));
    assert_eq!(dm.colors.status_bar_item_hover_fg, Rgba8::rgb(0xFFFFFF));
    assert_eq!(lm.colors.status_bar_item_hover_fg, Rgba8::rgb(0x000000));

    // Verify fallback when a theme omits `statusBarItem.hoverForeground`.
    let fallback_theme = ThemeLoader::load_from_jsonc(
        "no-hover-fg",
        r##"{"type":"dark","colors":{"statusBar.foreground":"#778899"}}"##,
    )
    .expect("load minimal theme");
    assert_eq!(
        fallback_theme.colors.status_bar_item_hover_fg,
        Rgba8::rgb(0x778899)
    );

    assert_eq!(fallback_theme.colors.status_bar_remote_fg, Rgba8::rgb(0x778899));
    assert_eq!(
        fallback_theme.colors.status_bar_remote_hover_fg,
        Rgba8::rgb(0x778899)
    );
    assert_eq!(l26.colors.status_bar_remote_hover_bg, Rgba8::rgb(0x0063C1));
    assert_eq!(l26.colors.status_bar_remote_hover_fg, Rgba8::rgb(0xffffff));
    assert_eq!(l26.colors.status_bar_debugging_fg, Rgba8::rgb(0xffffff));

    let special = ThemeLoader::load_from_jsonc(
        "special",
        r##"{"colors":{
        "statusBarItem.hoverForeground":"#abcdef",
        "statusBarItem.hoverBackground":"#12345678",
        "statusBarItem.remoteBackground":"#123123",
        "statusBarItem.prominentBackground":"#321321",
        "statusBarItem.remoteForeground":"#102030",
        "statusBarItem.prominentForeground":"#456789"
    }}"##,
    )
    .unwrap()
    .colors;
    assert_eq!(special.status_bar_remote_hover_fg, Rgba8::rgb(0xabcdef));
    assert_eq!(special.status_bar_prominent_hover_fg, Rgba8::rgb(0xabcdef));

    assert_eq!(special.status_bar_remote_hover_bg, Rgba8::rgba(0x12345678));
    assert_eq!(
        special.status_bar_prominent_hover_bg,
        Rgba8::rgba(0x12345678)
    );

    // theme-defaults/themes/*.json and theme.ts Remote/Prominent inheritance.
    for (theme, modern, dark, item_bg, remote_bg, prominent_bg) in [
        ("Dark 2026", true, true, 0x323233ff, 0x2b718fff, 0x3994bcff),
        ("Light 2026", true, false, 0xe3e3e5ff, 0x0063c1ff, 0x0069ccff),
        ("Dark Modern", false, true, 0xf1f1f133, 0xf1f1f133, 0xf1f1f133),
        ("Light Modern", false, false, 0x1f1f1f11, 0x1f1f1f11, 0x1f1f1f11),
    ] {
        let mut h = make_app(theme, modern);
        let json = format!(
            r#"{{"workbench.colorTheme":"{theme}","workbench.experimental.modernUI":{modern},"editor.accessibilitySupport":"on"}}"#
        );
        h.app.apply_settings_jsonc(Some(&json), None).unwrap();
        h.app
            .open_memory_buffer("sample.rs".into(), "fn main() {}", false);
        h.app
            .ext_ui_mut()
            .status_bar_items
            .push(rscode_workbench::ExtensionStatusBarItem {
                plugin_id: "example".into(),
                item_id: "test".into(),
                text: "Extension".into(),
                tooltip: None,
                command: None,
            });
        h.settle();
        let c = h.app.colors.clone();
        let expected = Rgba8::rgb(if dark { 0xffffff } else { 0 });
        assert_eq!(c.status_bar_item_hover_fg, expected);
        let item_bg = Rgba8::rgba(item_bg);
        let prominent_bg = Rgba8::rgba(prominent_bg);
        let special_fg = Rgba8::rgb(if theme == "Light Modern" { 0 } else { 0xffffff });
        assert_eq!(c.status_bar_item_hover_bg, item_bg);
        let pal = VscPalette::current();
        assert_eq!(pal.status_bar_remote_hover_fg, rgba_to_color(special_fg));
        assert_eq!(
            pal.status_bar_remote_hover_bg,
            rgba_to_color(Rgba8::rgba(remote_bg))
        );
        assert_eq!(pal.status_bar_prominent_hover_fg, rgba_to_color(special_fg));
        assert_eq!(
            pal.status_bar_prominent_hover_bg,
            rgba_to_color(prominent_bg)
        );
        assert_eq!(
            pal.status_bar_item_hover_fg,
            cpui::Color::hex(expected.to_rgb_u32())
        );
        let icons = VsCodeIconTheme::builtin_for_appearance(dark);
        let glyph = |name| icons.codicon_char(name).unwrap().to_string();
        for label in [
            "Rust",
            "Ln 1, Col 1",
            "main",
            "Extension",
            "UTF-8",
            "LF",
            "Spaces: 4",
            &glyph("git-branch"),
            &glyph("bell"),
            &glyph("bracket"),
            &glyph("error"),
        ] {
            check_hover(&mut h, label, expected, None);
        }
        check_hover(
            &mut h,
            "Screen Reader Optimized",
            special_fg,
            Some(prominent_bg.blend_over(c.status_bar_bg)),
        );
        h.app.debug.status = rscode_workbench::debug::DebugSessionStatus::Running;
        h.settle();
        let bar = h.app.last_layout.status_bar_rect.unwrap();
        let bg = c.status_bar_debugging_bg;
        assert_eq!(px_rgb(&capture(&h), 640.0, bar.y + 8.0), (bg.r, bg.g, bg.b));
        check_hover(&mut h, "Rust", expected, Some(item_bg.blend_over(bg)));
    }
}

// Repaint the identical glyph at rest with the specified ink on the sampled
// hover surface. Exact pixel equality includes every antialiased edge.
fn check_hover(h: &mut Harness<WorkbenchApp>, label: &str, expected: Rgba8, bg: Option<Rgba8>) {
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    let el = h
        .all(Role::Label)
        .into_iter()
        .find(|el| el.name() == Some(label) && bar.contains(el.center().0, el.center().1))
        .unwrap_or_else(|| panic!("missing {label}"));
    let r = el.rect();
    let crop = |snap: &Snap| {
        let mut pixels = Vec::new();
        for y in r.y.ceil() as i32 + 1..r.bottom().floor() as i32 - 1 {
            for x in r.x.ceil() as i32..r.right().floor() as i32 {
                pixels.push(px_rgb(snap, x as f32, y as f32));
            }
        }
        pixels
    };
    let saved = h.app.colors.clone();
    let debug = h.app.debug.status;
    h.move_to(el.center());
    h.frame();
    let actual = capture(h);
    let surface = px_rgb(&actual, r.x - 2.0, el.center().1);
    if let Some(bg) = bg {
        assert!(
            rgb_dist(surface, (bg.r, bg.g, bg.b)) <= 1,
            "{label} {surface:?} vs {bg:?}"
        );
    }
    let pixels = crop(&actual);
    assert!(
        pixels.iter().any(|&p| rgb_dist(p, surface) > 20),
        "missing ink {label}"
    );
    h.move_to((640.0, 400.0));
    h.app.debug.status = rscode_workbench::debug::DebugSessionStatus::Idle;
    h.app.colors.status_bar_bg = Rgba8 {
        r: surface.0,
        g: surface.1,
        b: surface.2,
        a: 255,
    };
    h.app.colors.status_bar_fg = expected;
    h.app.colors.status_bar_prominent_fg = Some(expected);
    h.app.colors.status_bar_prominent_bg = h.app.colors.status_bar_bg;
    h.frame();
    let reference = crop(&capture(h));
    let delta = pixels
        .iter()
        .zip(reference)
        .map(|(&a, b)| rgb_dist(a, b))
        .max()
        .unwrap();
    assert_eq!(delta, 0, "{label} expected {expected:?} over {surface:?}");
    // A fixed or ignored ink color must not pass by matching itself.
    h.app.colors.status_bar_fg = h.app.colors.status_bar_bg;
    h.app.colors.status_bar_prominent_fg = Some(h.app.colors.status_bar_bg);
    h.frame();
    assert!(
        crop(&capture(h)).iter().all(|&p| rgb_dist(p, surface) <= 1),
        "{label}"
    );
    h.app.colors = saved;
    h.app.debug.status = debug;
    h.frame();
}
