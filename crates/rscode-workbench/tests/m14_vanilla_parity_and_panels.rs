//! Integration & visual parity tests for M14 Wave 14b (`DRS-322`, `ADR-0004` Decision G):
//! 1. Multi-terminal vertical right/left instance tree (`terminal.integrated.tabs.location`),
//!    split connector pairs, removal of the old 25px debug sub-bar, and Panel Maximize toggle.
//! 2. Global Search inline `Aa`/`ab`/`.*`/`AB` toggles, `...` details drawer, and per-file Dismiss.
//! 3. Extensions funnel presets, `INSTALLED`/`POPULAR` accordions, and click-to-open
//!    `TabKind::ExtensionDetail` main-editor tab with off-thread README/Changelog Markdown.
//! 4. 10-scenario `1280x800` headless parity PNG dumper (writes PNGs only when
//!    `RSCODE_PARITY_OUT_DIR` is set, zero focus stealing).

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::{Shortcut, Snapshot};
use cpui_test::{Harness, Role, Setup};
use rscode_workbench::extensions::{ExtensionDetailSubTab, MarketplaceRow};
use rscode_workbench::layout::MAX_PANEL_HEIGHT;
use rscode_workbench::search_view::apply_preserve_case;
use rscode_workbench::settings::runtime::TerminalTabsLocation;
use rscode_workbench::{ActivityView, PanelTab, TabKind, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};

fn make_setup() -> (Setup, rscode_workbench::WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    (setup, kinds)
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rscode-m14b-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn save_snapshot_png(snap: &Snapshot, path: &std::path::Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let mut rgba = Vec::with_capacity((snap.width * snap.height * 4) as usize);
    for &px in &snap.pixels {
        let r = ((px >> 16) & 0xFF) as u8;
        let g = ((px >> 8) & 0xFF) as u8;
        let b = (px & 0xFF) as u8;
        let a = ((px >> 24) & 0xFF) as u8;
        rgba.extend_from_slice(&[r, g, b, a]);
    }
    let mut png = Vec::new();
    png_encode(&mut png, snap.width, snap.height, &rgba);
    fs::write(path, png).unwrap();
}

/// Minimal pure-Rust uncompressed zlib PNG writer (zero extra crate dependencies).
fn png_encode(out: &mut Vec<u8>, width: u32, height: u32, rgba: &[u8]) {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &b in bytes {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let m = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & m);
            }
        }
        !crc
    }
    fn adler32(bytes: &[u8]) -> u32 {
        let (mut s1, mut s2) = (1_u32, 0_u32);
        for &b in bytes {
            s1 = (s1 + u32::from(b)) % 65521;
            s2 = (s2 + s1) % 65521;
        }
        (s2 << 16) | s1
    }
    fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc_buf = Vec::with_capacity(4 + data.len());
        crc_buf.extend_from_slice(kind);
        crc_buf.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_buf).to_be_bytes());
    }

    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    write_chunk(out, b"IHDR", &ihdr);

    let row_bytes = (width as usize) * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0);
        let start = y * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }
    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut pos = 0;
    while pos < raw.len() {
        let len = (raw.len() - pos).min(65535);
        let is_last = pos + len == raw.len();
        zlib.push(u8::from(is_last));
        let len_u16 = len as u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + len]);
        pos += len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    write_chunk(out, b"IDAT", &zlib);
    write_chunk(out, b"IEND", &[]);
}

fn with_rendered_snapshot(mut app: WorkbenchApp, f: impl FnOnce(&Snapshot)) {
    let (setup, kinds) = make_setup();
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);
    harness.frame();
    harness.frame();
    f(harness.snapshot());
}

#[test]
fn m14_multi_terminal_vertical_instance_tree_and_tabs_location() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);

    // Open terminal -> old 25px debug sub-bar MUST NOT be present.
    harness.shortcut(Shortcut::new('`').ctrl());
    assert!(harness.app.panel_visible);
    assert_eq!(harness.app.panel_tab, PanelTab::Terminal);
    assert_eq!(harness.app.terminals().len(), 1);
    assert!(
        harness
            .find(Role::Label, "Integrated Terminal Panel (80x24)")
            .is_none(),
        "non-standard 25px debug sub-bar must be removed"
    );

    // Split creates 2nd instance linked to 1st, showing vertical instance tree.
    harness.app.split_terminal(None);
    harness.frame();
    assert_eq!(harness.app.terminals().len(), 2);
    assert_eq!(harness.app.terminal_split_pairs().len(), 1);

    // Verify `terminal.integrated.tabs.location` setting promotes & switches Left/Right live.
    harness
        .app
        .apply_settings_jsonc(Some(r#"{ "terminal.integrated.tabs.location": "left" }"#), None)
        .unwrap();
    harness.frame();
    assert_eq!(
        harness.app.terminal_settings().tabs_location,
        TerminalTabsLocation::Left
    );

    // Toggle maximize expands panel to full available workbench height (above MAX_PANEL_HEIGHT).
    harness.app.toggle_panel_maximized();
    harness.frame();
    assert!(harness.app.is_panel_maximized());
    assert!(harness.app.layout_config().panel_height.is_infinite());
    let max_pr = harness
        .app
        .last_layout
        .panel_rect
        .expect("maximized panel_rect");
    assert!(
        max_pr.h > MAX_PANEL_HEIGHT,
        "maximized panel height ({}) must exceed MAX_PANEL_HEIGHT ({MAX_PANEL_HEIGHT})",
        max_pr.h
    );
    harness.app.toggle_panel_maximized();
    harness.frame();
    assert!(!harness.app.is_panel_maximized());

    // Kill 2nd instance -> returns to 1 session & full-width canvas.
    harness.app.kill_terminal_at(1);
    harness.frame();
    assert_eq!(harness.app.terminals().len(), 1);
    assert!(harness.app.terminal_split_pairs().is_empty());
}

#[test]
fn m14_search_inline_toggles_details_drawer_and_dismiss() {
    assert_eq!(apply_preserve_case("FOO", "bar"), "BAR");
    assert_eq!(apply_preserve_case("Foo", "bar"), "Bar");
    assert_eq!(apply_preserve_case("foo", "BAR"), "bar");

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);

    harness.shortcut(Shortcut::command('f').shift());
    assert_eq!(harness.app.activity_view, ActivityView::Search);
    assert!(harness.find(Role::Label, "Aa").is_some());
    assert!(harness.find(Role::Label, "ab").is_some());
    assert!(harness.find(Role::Label, ".*").is_some());

    // Toggle Replace row and confirm embedded `AB` preserve-case chip renders.
    harness.app.search_view.replace_expanded = true;
    harness.frame();
    assert!(harness.find(Role::Label, "AB").is_some());

    // Toggle `...` details drawer and confirm include/exclude labels render.
    harness.app.search_view.filters_expanded = true;
    harness.frame();
    assert!(harness.find(Role::Label, "files to include").is_some());
    assert!(harness.find(Role::Label, "files to exclude").is_some());

    // Search seeded files and verify per-file Dismiss removes the file group.
    harness.app.search_view.query = "rscode".to_owned();
    harness.app.start_project_search();
    harness.frame();
    let before = harness.app.search_view.results.total_files();
    assert!(before >= 1, "expected seeded search results");
    let first_path = harness.app.search_view.results.groups()[0].rel_path.clone();
    harness.app.search_view.results.dismiss_file(&first_path);
    assert_eq!(harness.app.search_view.results.total_files(), before - 1);

    // Defect 1: `use_exclude_settings = false` disables `files.exclude` / `search.exclude` / ignore files.
    let dir = temp_dir("search-defects");
    fs::write(dir.join(".ignore"), "ignored.rs\n").unwrap();
    fs::write(dir.join("ignored.rs"), "fn needle_hit() {}\n").unwrap();
    fs::write(dir.join("trace.log"), "needle_hit\n").unwrap();
    fs::write(dir.join("main.rs"), "fn main() { ALPHA alpha Alpha }\n").unwrap();
    let mut ws_app = WorkbenchApp::with_platform(vec![dir.clone()], Platform::host());
    ws_app.apply_settings_jsonc(
        Some(r#"{ "search.useIgnoreFiles": true, "files.exclude": { "*.log": true } }"#),
        None,
    ).unwrap();
    ws_app.search_view.query = "needle_hit".to_owned();
    ws_app.search_view.use_exclude_settings = true;
    ws_app.start_project_search();
    let deadline = Instant::now() + Duration::from_secs(3);
    while ws_app.search_view.is_searching() && Instant::now() < deadline {
        ws_app.poll_background_updates();
        std::thread::sleep(Duration::from_millis(10));
    }
    ws_app.poll_background_updates();
    assert_eq!(
        ws_app.search_view.results.total_matches(),
        0,
        "with use_exclude_settings=true, gitignored & excluded files must be skipped"
    );
    ws_app.search_view.use_exclude_settings = false;
    ws_app.start_project_search();
    let deadline = Instant::now() + Duration::from_secs(3);
    while ws_app.search_view.is_searching() && Instant::now() < deadline {
        ws_app.poll_background_updates();
        std::thread::sleep(Duration::from_millis(10));
    }
    ws_app.poll_background_updates();
    assert!(
        ws_app.search_view.results.total_matches() >= 2,
        "with use_exclude_settings=false, gitignored & excluded files must be included"
    );

    // Defect 2: `AB` preserve_case works in Replace All AND respects dismissed matches!
    ws_app.search_view.use_exclude_settings = true;
    ws_app.search_view.query = "alpha".to_owned();
    ws_app.search_view.case_sensitive = false;
    ws_app.search_view.preserve_case = true;
    ws_app.search_view.replace_text = "beta".to_owned();
    ws_app.start_project_search();
    let deadline = Instant::now() + Duration::from_secs(3);
    while ws_app.search_view.is_searching() && Instant::now() < deadline {
        ws_app.poll_background_updates();
        std::thread::sleep(Duration::from_millis(10));
    }
    ws_app.poll_background_updates();
    let matches = ws_app.search_view.results.groups()[0].matches.clone();
    assert_eq!(matches.len(), 3);
    // Dismiss middle lowercase match (`alpha`) so only `ALPHA` and `Alpha` are replaced.
    ws_app
        .search_view
        .results
        .dismiss_match(&matches[1].rel_path, matches[1].match_id);
    assert_eq!(ws_app.execute_project_replace_all(), 2);
    let after = fs::read_to_string(dir.join("main.rs")).unwrap();
    assert_eq!(after, "fn main() { BETA alpha Beta }\n");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn m14_extensions_funnel_accordions_and_detail_tab() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.set_font_kinds(kinds);
    let mut harness = Harness::with(setup, app);

    harness.shortcut(Shortcut::command('x').shift());
    assert_eq!(harness.app.activity_view, ActivityView::Extensions);
    assert!(harness.find(Role::Label, "INSTALLED").is_some());
    assert!(harness.find(Role::Label, "POPULAR").is_some());

    // Verify Filter Extensions preset filtering works without pushing list down inline
    // (`ADR-0009` Decision D uses an anchored `VscFloatingMenu` for the funnel dropdown).
    harness.app.extensions.search_query = "@installed".to_owned();
    harness.frame();
    assert!(harness.find(Role::Label, "INSTALLED").is_some());
    assert!(harness.find(Role::Label, "POPULAR").is_none());
    harness.app.extensions.search_query = "@category:themes".to_owned();
    harness.frame();
    assert!(harness.find(Role::Label, "INSTALLED").is_some());
    harness.app.extensions.search_query.clear();
    harness.frame();

    // Seed a marketplace row and click it to open `TabKind::ExtensionDetail`.
    harness.app.extensions.marketplace_rows.push(MarketplaceRow {
        namespace: "catppuccin".to_owned(),
        name: "catppuccin-vsc".to_owned(),
        version: "3.16.0".to_owned(),
        title: "Catppuccin Theme".to_owned(),
        meta_line: "catppuccin.catppuccin-vsc · v3.16.0".to_owned(),
        dir_key: "catppuccin.catppuccin-vsc".to_owned(),
        description: "Soothing pastel theme for code editors.".to_owned(),
    });
    harness.frame();
    assert!(harness.find(Role::Label, "Catppuccin Theme").is_some());
    harness.click(Role::Label, "Catppuccin Theme");
    harness.frame();

    let active_tab = harness
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    let TabKind::ExtensionDetail { detail_id } = active_tab.kind else {
        panic!("expected TabKind::ExtensionDetail, got {:?}", active_tab.kind);
    };
    assert_eq!(active_tab.title, "Extension: Catppuccin Theme");

    // Wait for off-thread README/Changelog Markdown loader to finish.
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        harness.app.poll_background_updates();
        harness.frame();
        if harness
            .app
            .extensions
            .detail_tabs
            .get(&detail_id)
            .is_some_and(|d| d.readme_doc.is_some() && d.changelog_doc.is_some())
        {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for off-thread extension README");
        std::thread::sleep(Duration::from_millis(10));
    }

    // Switch through all 3 sub-tabs cleanly.
    harness.click(Role::Label, "Feature Contributions");
    harness.frame();
    assert_eq!(
        harness.app.extensions.detail_tabs[&detail_id].sub_tab,
        ExtensionDetailSubTab::FeatureContributions
    );
    harness.click(Role::Label, "Changelog");
    harness.frame();
    assert_eq!(
        harness.app.extensions.detail_tabs[&detail_id].sub_tab,
        ExtensionDetailSubTab::Changelog
    );
    harness.click(Role::Label, "Details");
    harness.frame();
    assert_eq!(
        harness.app.extensions.detail_tabs[&detail_id].sub_tab,
        ExtensionDetailSubTab::Details
    );
}

#[test]
fn dump_parity_report_scenarios() {
    let out_dir = std::env::var_os("RSCODE_PARITY_OUT_DIR").map(PathBuf::from);
    let tmp = temp_dir("parity-scenarios");
    let save_if_requested = |slug: &str, snap: &Snapshot| {
        assert_eq!((snap.width, snap.height), (1280, 800));
        if let Some(dir) = &out_dir {
            save_snapshot_png(snap, &dir.join(format!("{slug}.png")));
        }
    };

    // 01: Default Dark 2026 Modern UI (Explorer + Editor + 1 full-width Terminal)
    let mut app = WorkbenchApp::new(Vec::new());
    app.panel_visible = true;
    app.panel_tab = PanelTab::Terminal;
    assert_eq!(app.terminals().len(), 1);
    with_rendered_snapshot(app, |snap| save_if_requested("01_dark_2026_modern_ui", snap));

    // 02: Light 2026 Modern UI
    let mut app = WorkbenchApp::new(Vec::new());
    app.commit_theme("light-2026");
    with_rendered_snapshot(app, |snap| save_if_requested("02_light_2026_modern_ui", snap));

    // 03: Modern Compact density
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.apply_settings_jsonc(Some(r#"{ "window.density.layout": "compact" }"#), None).unwrap();
    with_rendered_snapshot(app, |snap| save_if_requested("03_modern_compact_density", snap));

    // 04: Classic Dark Modern
    let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::host());
    app.apply_settings_jsonc(
        Some(r#"{ "workbench.experimental.modernUI": false, "workbench.colorTheme": "Dark Modern" }"#),
        None,
    ).unwrap();
    with_rendered_snapshot(app, |snap| save_if_requested("04_classic_dark_modern", snap));

    // 05: Split Editor (2 groups)
    let mut app = WorkbenchApp::new(Vec::new());
    app.execute_command(CommandId::SPLIT_EDITOR);
    with_rendered_snapshot(app, |snap| save_if_requested("05_split_editor_groups", snap));

    // 06: Global Search (inline Aa/ab/.* + Replace + Details drawer)
    let mut app = WorkbenchApp::new(Vec::new());
    app.activity_view = ActivityView::Search;
    app.search_view.replace_expanded = true;
    app.search_view.filters_expanded = true;
    app.search_view.case_sensitive = true;
    app.search_view.query = "rscode".to_owned();
    app.start_project_search();
    with_rendered_snapshot(app, |snap| save_if_requested("06_global_search_inline_drawer", snap));

    // 07: Source Control & Dual-Pane Diff
    let mut app = WorkbenchApp::new(Vec::new());
    app.activity_view = ActivityView::SourceControl;
    with_rendered_snapshot(app, |snap| save_if_requested("07_scm_and_dual_pane_diff", snap));

    // 08: Multi-Terminal right-side vertical instance tree (exact 2-session split pair)
    let mut app = WorkbenchApp::new(Vec::new());
    app.panel_visible = true;
    app.panel_tab = PanelTab::Terminal;
    app.split_terminal(None);
    assert_eq!(app.terminals().len(), 2);
    with_rendered_snapshot(app, |snap| save_if_requested("08_multi_terminal_right_tree", snap));

    // 09: Extensions sidebar + Extension Detail main-editor tab (wait deterministically for README)
    let mut app = WorkbenchApp::new(Vec::new());
    app.activity_view = ActivityView::Extensions;
    app.extensions.marketplace_rows.push(MarketplaceRow {
        namespace: "catppuccin".to_owned(),
        name: "catppuccin-vsc".to_owned(),
        version: "3.16.0".to_owned(),
        title: "Catppuccin Theme".to_owned(),
        meta_line: "catppuccin.catppuccin-vsc · v3.16.0".to_owned(),
        dir_key: "catppuccin.catppuccin-vsc".to_owned(),
        description: "Soothing pastel theme for code editors.".to_owned(),
    });
    let detail_id = app.open_extension_detail_tab(
        rscode_vsix::ExtensionId::new("catppuccin", "catppuccin-vsc"),
        "Catppuccin Theme".to_owned(),
        "3.16.0".to_owned(),
        "Soothing pastel theme for code editors.".to_owned(),
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while !app
        .extensions
        .detail_tabs
        .get(&detail_id)
        .is_some_and(|d| d.readme_doc.is_some() && d.changelog_doc.is_some())
        && Instant::now() < deadline
    {
        app.poll_background_updates();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.extensions.detail_tabs[&detail_id].readme_doc.is_some());
    with_rendered_snapshot(app, |snap| save_if_requested("09_extensions_and_detail_tab", snap));

    // 10: Command Center / Quick Access & Settings Editor
    let mut app = WorkbenchApp::new(Vec::new());
    app.execute_command(CommandId::OPEN_SETTINGS);
    app.open_quick_input_from_command_center();
    with_rendered_snapshot(app, |snap| save_if_requested("10_command_center_and_layout", snap));

    let _ = fs::remove_dir_all(&tmp);
}
