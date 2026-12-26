//! M22 Wave 1A (`DRS-353`) headless verification tests for sidebar list margins,
//! modified folder dot vs file letter `M` decorator, consistent tree indent guides,
//! and Modern UI `8px` inset accordion top borders.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use cpui::Snapshot;
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::focus_zone::reset_focus_zone_state;
use rscode_workbench::shell_metrics::ShellMode;
use rscode_workbench::{ExplorerPaneId, WorkbenchApp, WorkbenchFontKinds};
use rscode_workspace::GitFileStatus;

fn make_setup(w: u32, h: u32) -> (Setup, WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(w, h).scale(1.0).fonts(fonts).motion(false);
    (setup, kinds)
}

fn temp_workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rscode-m22-w1a-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src/modules")).unwrap();
    fs::write(dir.join("src/lib.rs"), "pub mod modules;\n").unwrap();
    fs::write(dir.join("src/modules/mod.rs"), "pub fn init() {}\n").unwrap();
    fs::write(dir.join("README.md"), "# M22 W1A\n").unwrap();
    dir
}

fn pixel_rgb(snap: &Snapshot, x: u32, y: u32) -> (u8, u8, u8) {
    let argb = snap.pixels[(y * snap.width + x) as usize];
    (
        ((argb >> 16) & 0xFF) as u8,
        ((argb >> 8) & 0xFF) as u8,
        (argb & 0xFF) as u8,
    )
}

fn rgb_near(a: (u8, u8, u8), b: (u8, u8, u8), tol: i16) -> bool {
    (a.0 as i16 - b.0 as i16).abs() <= tol
        && (a.1 as i16 - b.1 as i16).abs() <= tol
        && (a.2 as i16 - b.2 as i16).abs() <= tol
}

fn rgba_to_rgb(c: rscode_theme::Rgba8) -> (u8, u8, u8) {
    (c.r, c.g, c.b)
}

fn composite_over(fg: rscode_theme::Rgba8, bg: rscode_theme::Rgba8) -> (u8, u8, u8) {
    let a = f32::from(fg.a) / 255.0;
    let r = (f32::from(fg.r) * a + f32::from(bg.r) * (1.0 - a)).round() as u8;
    let g = (f32::from(fg.g) * a + f32::from(bg.g) * (1.0 - a)).round() as u8;
    let b = (f32::from(fg.b) * a + f32::from(bg.b) * (1.0 - a)).round() as u8;
    (r, g, b)
}

fn count_labels(h: &Harness<WorkbenchApp>, text: &str) -> usize {
    h.all(Role::Label)
        .into_iter()
        .filter(|el| el.name() == Some(text))
        .count()
}

#[test]
fn explorer_selected_row_has_4px_horizontal_inset_margins() {
    reset_focus_zone_state();
    let dir = temp_workspace("inset");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    app.apply_settings_jsonc(
        Some(r#"{ "workbench.colorTheme": "Light 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default" }"#),
        None,
    )
    .expect("apply modern light settings");
    app.side_bar_visible = true;
    app.panel_visible = false;
    if let Some(idx) = &mut app.workspace_index {
        idx.expand_ancestors(Path::new("src/lib.rs"));
    }

    let mut h = Harness::with(setup, app);
    h.settle();

    let lib_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("lib.rs") && e.rect().x > 40.0 && e.rect().x < 340.0)
        .expect("lib.rs row in Explorer");
    h.click_at(lib_el.center());
    h.settle();

    let sb = h.app.last_layout.side_bar_rect.expect("side_bar_rect");
    let row_mid_y = (lib_el.rect().y + lib_el.rect().h * 0.5) as u32;
    let side_bar_bg = rgba_to_rgb(h.app.colors.side_bar_bg);
    let active_sel_bg = composite_over(
        h.app.colors.list_active_selection_bg,
        h.app.colors.side_bar_bg,
    );
    let snap = h.snapshot();

    // Left 4px margin (`sb.x + 2`) and right 4px margin (`sb.x + sb.w - 3`) must remain side_bar_bg.
    let left_margin_px = pixel_rgb(snap, (sb.x + 2.0) as u32, row_mid_y);
    let right_margin_px = pixel_rgb(snap, (sb.x + sb.w - 3.0) as u32, row_mid_y);
    assert!(
        rgb_near(left_margin_px, side_bar_bg, 6),
        "left 4px inset at x={} y={} should be side_bar_bg {:?}, got {:?}",
        (sb.x + 2.0) as u32,
        row_mid_y,
        side_bar_bg,
        left_margin_px
    );
    assert!(
        rgb_near(right_margin_px, side_bar_bg, 6),
        "right 4px inset at x={} y={} should be side_bar_bg {:?}, got {:?}",
        (sb.x + sb.w - 3.0) as u32,
        row_mid_y,
        side_bar_bg,
        right_margin_px
    );

    // Interior of selected row (well right of text/icon, well left of right edge) must be selection bg.
    let interior_x = (sb.x + sb.w - 40.0) as u32;
    let interior_px = pixel_rgb(snap, interior_x, row_mid_y);
    assert!(
        rgb_near(interior_px, active_sel_bg, 10),
        "selected row interior at x={interior_x} y={row_mid_y} should be active_selection_bg {active_sel_bg:?} (raw {:?}), got {interior_px:?}",
        h.app.colors.list_active_selection_bg
    );
    assert!(
        !rgb_near(interior_px, side_bar_bg, 6),
        "selected row interior at x={interior_x} y={row_mid_y} must differ from side_bar_bg {side_bar_bg:?}, got {interior_px:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn modified_folder_renders_dot_decorator_while_file_keeps_letter_m() {
    reset_focus_zone_state();
    let dir = temp_workspace("git-dot");
    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    app.commit_theme("2026-dark");
    app.side_bar_visible = true;
    app.panel_visible = false;
    if let Some(idx) = &mut app.workspace_index {
        idx.expand_ancestors(Path::new("src/modules/mod.rs"));
        let mut statuses = HashMap::new();
        statuses.insert(PathBuf::from("src/lib.rs"), GitFileStatus::Modified);
        statuses.insert(PathBuf::from("src"), GitFileStatus::Modified);
        idx.set_git_statuses(statuses);
    }

    let mut h = Harness::with(setup, app);
    h.settle();

    // Only the modified FILE (`lib.rs`) should emit the "M" label; the modified FOLDER (`src`)
    // renders `codicon-circle-small-filled` (`●`) instead of "M".
    assert_eq!(
        count_labels(&h, "M"),
        1,
        "Expected exactly 1 'M' badge (for modified file src/lib.rs); modified folder src must render dot instead"
    );

    // Confirm the `src` row still renders an amber pixel on the right side (the dot decorator).
    let src_el = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("src") && e.rect().x > 40.0 && e.rect().x < 340.0)
        .expect("src folder row");
    let sb = h.app.last_layout.side_bar_rect.expect("side_bar_rect");
    let snap = h.snapshot();
    // Live Electron 1.151.1 `05_02`/`05_03` renders the modified folder dot at 0.55 alpha
    // (`0.55 * #E2C08D + 0.45 * #181818 = #877458`, dark_2026 `#E5BA7D` blends near `#897251`).
    let amber = (0xE2, 0xC0, 0x8D);
    let amber_muted = (0x88, 0x74, 0x56);
    let mut amber_dot_px = 0_usize;
    let y0 = (src_el.rect().y).max(0.0) as u32;
    let y1 = (src_el.rect().y + src_el.rect().h + 2.0).min(snap.height as f32) as u32;
    let x0 = (sb.x + sb.w - 28.0) as u32;
    let x1 = (sb.x + sb.w - 4.0) as u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let px = pixel_rgb(snap, x, y);
            if rgb_near(px, amber, 28) || rgb_near(px, amber_muted, 28) {
                amber_dot_px += 1;
            }
        }
    }
    assert!(
        amber_dot_px > 0,
        "modified folder row `src` must paint amber dot pixels on the right edge (x={x0}..{x1}, y={y0}..{y1})"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn modern_pane_stack_top_border_is_inset_8px_while_classic_is_full_width() {
    let dir = temp_workspace("pane-border");

    // 1. Modern mode: Outline header top border is inset 8px from sidebar left & right edges.
    {
        let (setup, kinds) = make_setup(1280, 800);
        let mut app = WorkbenchApp::new(vec![dir.clone()]);
        app.set_font_kinds(kinds);
        app.apply_settings_jsonc(
            Some(r#"{ "workbench.colorTheme": "Light 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default" }"#),
            None,
        )
        .expect("apply modern light settings");
        assert!(app.shell_metrics().is_modern());
        app.side_bar_visible = true;
        app.panel_visible = false;
        let mut h = Harness::with(setup, app);
        h.settle();
        h.frame(); // Sync immediate-mode prev-frame header_rects after initial height convergence.

        let sb = h.app.last_layout.side_bar_rect.expect("side_bar_rect");
        let outline_ord = h
            .app
            .explorer_panes
            .visible_ordinal(ExplorerPaneId::Outline, true, true)
            .expect("Outline ordinal");
        let outline_hdr = h.app.explorer_panes.stack.header_rects[outline_ord];
        let border_y = outline_hdr.y.round() as u32;
        let side_bar_bg = rgba_to_rgb(h.app.colors.side_bar_bg);
        let border_rgb = composite_over(h.app.colors.side_bar_border, h.app.colors.side_bar_bg);
        let snap = h.snapshot();
        let center_x = (sb.x + sb.w * 0.5) as u32;
        let left_gap_px = pixel_rgb(snap, (sb.x + 3.0) as u32, border_y);
        let right_gap_px = pixel_rgb(snap, (sb.x + sb.w - 4.0) as u32, border_y);
        let center_px = pixel_rgb(snap, center_x, border_y);

        assert!(
            rgb_near(left_gap_px, side_bar_bg, 6),
            "Modern accordion divider left 8px margin at x={} y={} should be side_bar_bg {side_bar_bg:?}, got {left_gap_px:?}",
            (sb.x + 3.0) as u32,
            border_y
        );
        assert!(
            rgb_near(right_gap_px, side_bar_bg, 6),
            "Modern accordion divider right 8px margin at x={} y={} should be side_bar_bg {side_bar_bg:?}, got {right_gap_px:?}",
            (sb.x + sb.w - 4.0) as u32,
            border_y
        );
        assert!(
            rgb_near(center_px, border_rgb, 6),
            "Modern accordion divider center at x={center_x} y={border_y} should be header_border {border_rgb:?}, got {center_px:?}"
        );
    }

    // 2. Classic mode: Outline header top border spans full width (no 8px inset).
    {
        let (setup, kinds) = make_setup(1280, 800);
        let mut app = WorkbenchApp::new(vec![dir.clone()]);
        app.set_font_kinds(kinds);
        app.apply_settings_jsonc(
            Some(r#"{ "workbench.colorTheme": "Default Dark Modern", "workbench.experimental.modernUI": false }"#),
            None,
        )
        .expect("apply classic dark settings");
        assert_eq!(app.shell_metrics().mode, ShellMode::Classic);
        app.side_bar_visible = true;
        app.panel_visible = false;
        let mut h = Harness::with(setup, app);
        h.settle();
        h.frame(); // Sync immediate-mode prev-frame header_rects after initial height convergence.

        let sb = h.app.last_layout.side_bar_rect.expect("side_bar_rect");
        let outline_ord = h
            .app
            .explorer_panes
            .visible_ordinal(ExplorerPaneId::Outline, true, true)
            .expect("Outline ordinal");
        let outline_hdr = h.app.explorer_panes.stack.header_rects[outline_ord];
        let border_y = outline_hdr.y.round() as u32;
        let border_rgb = composite_over(h.app.colors.side_bar_border, h.app.colors.side_bar_bg);
        let snap = h.snapshot();

        let left_edge_px = pixel_rgb(snap, (sb.x + 2.0) as u32, border_y);
        assert!(
            rgb_near(left_edge_px, border_rgb, 6),
            "Classic accordion divider must span full width (x={} y={} expected {border_rgb:?}, got {left_edge_px:?})",
            (sb.x + 2.0) as u32,
            border_y
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn outline_expanded_renders_visible_symbol_ink_pixels() {
    reset_focus_zone_state();
    let dir = temp_workspace("outline-ink");
    let ts_src = "export interface Greeting {\n  name: string;\n}\n\nexport function greet(g: Greeting): string {\n  return g.name;\n}\n";
    fs::write(dir.join("src/app.ts"), ts_src).unwrap();

    let (setup, kinds) = make_setup(1280, 800);
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    app.apply_settings_jsonc(
        Some(r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default" }"#),
        None,
    )
    .expect("apply modern dark settings");
    app.side_bar_visible = true;
    app.panel_visible = false;
    assert!(app.open_file(Path::new("src/app.ts"), false));
    app.explorer_panes.set_expanded(ExplorerPaneId::Outline, true);
    let mut h = Harness::with(setup, app);
    let mut badge_el = None;
    for _ in 0..300 {
        h.advance(Duration::from_millis(10));
        let sb = h.app.last_layout.side_bar_rect.expect("side_bar_rect");
        if let Some(el) = h.all(Role::Label).into_iter().find(|el| {
            el.name() == Some(":1")
                && el.rect().x >= sb.x
                && el.rect().x <= sb.x + sb.w
                && el.rect().y >= sb.y
        }) {
            badge_el = Some(el);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let sb = h.app.last_layout.side_bar_rect.expect("side_bar_rect");
    let badge_el = badge_el.expect("Outline `:1` line badge");
    let br = badge_el.rect();
    let y0 = (br.y - 3.0).max(0.0) as u32;
    let y1 = (br.y + br.h + 3.0).min(799.0) as u32;
    let x0 = (sb.x + 12.0) as u32;
    let x1 = (sb.x + 160.0) as u32;
    let side_bar_bg = rgba_to_rgb(h.app.colors.side_bar_bg);
    let sel_bg = composite_over(
        h.app.colors.list_active_selection_bg,
        h.app.colors.side_bar_bg,
    );
    let hover_bg = composite_over(
        h.app.colors.list_hover_bg,
        h.app.colors.side_bar_bg,
    );
    let snap = h.snapshot();
    let mut ink_pixels = 0usize;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let px = pixel_rgb(snap, x, y);
            let dist_bg = |c: (u8, u8, u8)| {
                (px.0 as i16 - c.0 as i16).abs()
                    + (px.1 as i16 - c.1 as i16).abs()
                    + (px.2 as i16 - c.2 as i16).abs()
            };
            if dist_bg(side_bar_bg) > 80 && dist_bg(sel_bg) > 80 && dist_bg(hover_bg) > 80 {
                ink_pixels += 1;
            }
        }
    }
    assert!(
        ink_pixels >= 20,
        "Outline symbol row must render visible icon/name ink pixels (found {ink_pixels} in x={x0}..={x1}, y={y0}..={y1})"
    );

    let _ = fs::remove_dir_all(&dir);
}
