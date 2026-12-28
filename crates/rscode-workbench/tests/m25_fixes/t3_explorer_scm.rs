//! Deterministic M25-T3 (`ADR-0013` §2.3, §2.7 / `DRS-378`) verification suite:
//! 1. Explorer fixed-width icon slot `center_x` (`0.0px`) and folder/file `label_x` (`0.0px`)
//!    alignment across mixed root files (`.gitignore`, `AGENTS.md`, `Cargo.lock`, `Cargo.toml`,
//!    `LICENSE`, `mise.toml`, `VERSION`) and nested folders in Classic, Modern, folder-icon theme,
//!    and `hidesExplorerArrows` modes.
//! 2. SCM `Graph` header horizontal alignment (`|center_y - header_rect.center_y()| <= 0.5px`) for
//!    chevron, title, `Auto`, and ALL right-side toolbar buttons (incl. `more`).
//! 3. Real temporary Git repository with branching & merge (`>= 4` commits): waits for background
//!    `GitScmWorker` -> asserts `>= 4` commit rows rendered, non-empty swimlane segments/dots,
//!    `main` ref badge, and click-to-inspect commit details loading off-thread.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cpui::{Context, Offscreen, Theme};
use rscode_theme::{IconThemeProvider, VsCodeIconTheme};
use rscode_workbench::{
    ActivityView, DiffSource, WorkbenchApp, begin_explorer_geom_capture,
    begin_scm_graph_geom_capture, take_explorer_geom_capture, take_scm_graph_geom_capture,
};
use rscode_workspace::{GitScmWorker, Platform};

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rscode-m25-t3-{label}-{}-{nanos}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn build_mixed_explorer_workspace(label: &str) -> PathBuf {
    let ws = unique_temp_dir(label);
    fs::create_dir_all(ws.join("crates/alpha/src/deep")).unwrap();
    fs::create_dir_all(ws.join("docs")).unwrap();
    fs::create_dir_all(ws.join("scripts")).unwrap();
    for file in [
        ".gitignore",
        "AGENTS.md",
        "Cargo.lock",
        "Cargo.toml",
        "LICENSE",
        "mise.toml",
        "VERSION",
        "crates/root.rs",
        "crates/alpha/src/deep/mod.rs",
        "crates/alpha/lib.rs",
        "crates/alpha/Cargo.toml",
        "docs/guide.md",
        "scripts/check.sh",
    ] {
        let p = ws.join(file);
        fs::write(&p, format!("// {file}\n")).unwrap();
    }
    ws
}

fn make_app_with_workspace(ws: &Path, theme_id: &str) -> (WorkbenchApp, Context, Offscreen) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();
    let mut ctx = Context::new(Theme::dark());
    let mut app =
        WorkbenchApp::with_options(vec![ws.to_path_buf()], Platform::MacOs, None, None, false);
    app.set_font_kinds(kinds);
    let jsonc = match theme_id {
        "dark-2026" => {
            r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUI": true }"#
        }
        "dark-modern" => {
            r#"{ "workbench.colorTheme": "Default Dark Modern", "workbench.experimental.modernUI": false }"#
        }
        other => panic!("unknown theme_id `{other}`"),
    };
    app.apply_settings_jsonc(Some(jsonc), None)
        .expect("apply settings");
    app.side_bar_visible = true;
    // Warm up layout and let WorkspaceIndex deliver initial tree snapshot.
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let _ = ctx.frame(&mut renderer, &mut app);
        if app
            .workspace_index
            .as_ref()
            .is_some_and(|idx| idx.file_count() > 0)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = ctx.frame(&mut renderer, &mut app);
    (app, ctx, renderer)
}

struct Tree {
    app: WorkbenchApp,
    compact: bool,
    ux: rscode_workbench::explorer::ExplorerUxState,
}

impl cpui::App for Tree {
    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        use rscode_workbench::explorer::tree::{
            render_explorer_tree, render_explorer_tree_compact,
        };
        let app = &self.app;
        let index = app.workspace_index.as_ref().unwrap();
        if self.compact {
            render_explorer_tree_compact(
                ui,
                index.compact_tree_rows(),
                &mut self.ux,
                None,
                &Default::default(),
                &mut None,
                app.active_theme(),
                app.icon_theme(),
                &Default::default(),
                app.font_kinds(),
                &app.keymap,
                Default::default(),
                None,
                &Default::default(),
            );
        } else {
            render_explorer_tree(
                ui,
                Some(index.visible_tree_rows()),
                &[],
                None,
                &Default::default(),
                &mut None,
                app.active_theme(),
                app.icon_theme(),
                &Default::default(),
                app.font_kinds(),
                &app.keymap,
                Default::default(),
                None,
                &Default::default(),
            );
        }
    }
}

fn check_trees(mode: &str, mut app: WorkbenchApp, renderer: &mut Offscreen) {
    app.workspace_index
        .as_mut()
        .unwrap()
        .set_expanded_paths(vec!["crates".into(), "crates/alpha".into()]);
    let mut tree = Tree {
        app,
        compact: true,
        ux: Default::default(),
    };
    for compact in [true, false] {
        tree.compact = compact;
        let mut ctx = Context::new(Theme::dark());
        ctx.frame(renderer, &mut tree);
        ctx.frame(renderer, &mut tree);
        begin_explorer_geom_capture();
        ctx.frame(renderer, &mut tree);
        let rows = take_explorer_geom_capture();
        assert_eq!(rows.iter().any(|r| r.name == "src/deep"), compact);
        assert_explorer_depth_alignment(
            &format!("{mode} compact={compact}"),
            &rows,
            &mut ctx,
            tree.app.icon_theme().has_folder_icons(),
        );
    }
}

fn assert_explorer_depth_alignment(
    mode_label: &str,
    rows: &[rscode_workbench::ExplorerRowGeom],
    ctx: &mut Context,
    folders: bool,
) {
    assert!(
        rows.len() >= 10,
        "{mode_label}: expected >= 10 Explorer rows captured, got {}",
        rows.len()
    );
    let mut by_depth: BTreeMap<u16, Vec<&rscode_workbench::ExplorerRowGeom>> = BTreeMap::new();
    for row in rows {
        by_depth.entry(row.depth).or_default().push(row);
    }
    let root_rows = by_depth.get(&0).expect("depth 0 rows");
    for required in [
        ".gitignore",
        "AGENTS.md",
        "Cargo.lock",
        "Cargo.toml",
        "LICENSE",
        "mise.toml",
        "VERSION",
    ] {
        assert!(
            root_rows.iter().any(|r| r.name == required),
            "{mode_label}: missing root file `{required}` in captured Explorer rows: {:?}",
            root_rows.iter().map(|r| &r.name).collect::<Vec<_>>()
        );
    }

    let nested = &by_depth[&2];
    assert!(nested.iter().any(|row| row.is_dir));
    assert!(nested.iter().filter(|row| !row.is_dir).count() >= 2);
    // Plain cpui text has no hit target, so its Response rect is empty. Read the
    // actual text nodes after layout, including the first compact folder segment.
    let nodes = ctx.accessibility().nodes;
    for (depth, group) in by_depth {
        let mut label_x = None;
        let mut center_x = None;
        for row in group {
            let slot = row.slot_rect;
            assert_eq!(slot.w, 20.0);
            let cy = f64::from(slot.y + slot.h * 0.5);
            let mut labels = nodes.iter().filter_map(|(_, node)| {
                let bounds = node.bounds()?;
                let value = node.value()?;
                (bounds.y0 <= cy && cy < bounds.y1 && bounds.x1 > bounds.x0)
                    .then_some((value, bounds))
            });
            let name = row.name.split('/').next().unwrap();
            let (_, label) = labels
                .clone()
                .find(|(text, _)| *text == name)
                .unwrap_or_else(|| {
                    panic!(
                        "{mode_label} missing {row:?} {:?}",
                        labels.clone().collect::<Vec<_>>()
                    )
                });
            assert_eq!(
                label.x0,
                *label_x.get_or_insert(label.x0),
                "{mode_label} {depth} {row:?}"
            );
            assert_eq!(label.x0, f64::from(slot.right()), "{mode_label} {row:?}");
            assert_eq!(row.icon_rect.is_some(), !row.is_dir || folders);
            if let Some(icon) = row.icon_rect {
                let cx = f64::from(icon.x + icon.w * 0.5);
                assert_eq!(cx, *center_x.get_or_insert(cx));
                let (_, glyph) = labels
                    .find(|(text, bounds)| {
                        text.starts_with(|ch| ('\u{e000}'..='\u{f8ff}').contains(&ch))
                            && bounds.x0 < cx
                            && bounds.x1 > cx
                    })
                    .unwrap_or_else(|| panic!("missing glyph {mode_label} {row:?}"));
                assert_eq!(glyph.x1, label.x0);
                assert_eq!(
                    (glyph.x0 + glyph.x1) * 0.5,
                    cx,
                    "{mode_label} {row:?} {glyph:?}"
                );
            }
        }
    }
}

fn synthetic_folder_icon_theme(hides_arrows: bool) -> VsCodeIconTheme {
    let json = serde_json::json!({
        "hidesExplorerArrows": hides_arrows,
        "iconDefinitions": {
            "_file": { "fontCharacter": "\\E023", "fontColor": "#a0a0a0" },
            "_folder": { "fontCharacter": "\\E031", "fontColor": "#dcb67a" },
            "_folder_open": { "fontCharacter": "\\E032", "fontColor": "#dcb67a" }
        },
        "fonts": [{
            "id": "seti",
            "src": [{ "path": "./seti.woff", "format": "woff" }],
            "weight": "normal",
            "style": "normal",
            "size": "150%"
        }],
        "file": "_file",
        "folder": "_folder",
        "folderExpanded": "_folder_open"
    })
    .to_string();
    VsCodeIconTheme::from_icon_theme_jsonc(&json, Some(Path::new("/synthetic")), true, None)
        .expect("parse folder icon theme")
}

#[test]
fn m25_t3_explorer_icon_center_and_label_alignment_all_modes() {
    let ws = build_mixed_explorer_workspace("explorer-align");

    // 1. Default Seti (no folder icons) in Dark Modern + Dark Classic.
    for theme_id in ["dark-2026", "dark-modern"] {
        let (mut app, mut ctx, mut renderer) = make_app_with_workspace(&ws, theme_id);
        let _ = ctx.frame(&mut renderer, &mut app);
        check_trees(theme_id, app, &mut renderer);
    }

    // 2. Theme with folder icons + visible arrows.
    {
        let (mut app, mut ctx, mut renderer) = make_app_with_workspace(&ws, "dark-2026");
        let theme_icons = synthetic_folder_icon_theme(false);
        assert!(theme_icons.has_folder_icons());
        assert!(!theme_icons.hides_explorer_arrows());
        app.set_icon_theme_for_test(theme_icons);
        let _ = ctx.frame(&mut renderer, &mut app);
        check_trees("folder-icons-with-arrows", app, &mut renderer);
    }

    // 3. Theme with folder icons + hidesExplorerArrows = true.
    {
        let (mut app, mut ctx, mut renderer) = make_app_with_workspace(&ws, "dark-2026");
        let theme_icons = synthetic_folder_icon_theme(true);
        assert!(theme_icons.has_folder_icons());
        assert!(theme_icons.hides_explorer_arrows());
        app.set_icon_theme_for_test(theme_icons);
        let _ = ctx.frame(&mut renderer, &mut app);
        check_trees("folder-icons-hidden-arrows", app, &mut renderer);
    }

    // 4. Default Seti with hidesExplorerArrows = true.
    {
        let raw = serde_json::json!({
            "hidesExplorerArrows": true,
            "iconDefinitions": {
                "_file": { "fontCharacter": "\\E023", "fontColor": "#a0a0a0" }
            },
            "fonts": [{
                "id": "seti",
                "src": [{ "path": "./seti.woff", "format": "woff" }],
                "weight": "normal",
                "style": "normal",
                "size": "150%"
            }],
            "file": "_file"
        });
        let (mut app, mut ctx, mut renderer) = make_app_with_workspace(&ws, "dark-2026");
        let icons = VsCodeIconTheme::from_icon_theme_jsonc(
            &raw.to_string(),
            Some(Path::new("/synthetic")),
            true,
            None,
        )
        .unwrap();
        app.set_icon_theme_for_test(icons);
        let _ = ctx.frame(&mut renderer, &mut app);
        check_trees("seti-hidden-arrows", app, &mut renderer);
    }

    let _ = fs::remove_dir_all(&ws);
}

#[path = "../support/merge_repo.rs"]
mod merge_repo;

fn click(ctx: &mut Context, renderer: &mut Offscreen, app: &mut WorkbenchApp, rect: cpui::Rect) {
    assert!(rect.w > 0.0 && rect.h > 0.0);
    ctx.input.pointer = Some((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
    ctx.frame(renderer, app);
    (ctx.input.pressed, ctx.input.down) = (true, true);
    ctx.frame(renderer, app);
    (ctx.input.released, ctx.input.down) = (true, false);
    ctx.frame(renderer, app);
}

#[test]
fn m25_t3_scm_graph_header_alignment_and_branch_merge_history() {
    let ws = unique_temp_dir("scm-graph");
    merge_repo::build_branch_merge_repo(&ws);

    for theme_id in ["dark-2026", "dark-modern"] {
        let (mut app, mut ctx, mut renderer) = make_app_with_workspace(&ws, theme_id);
        app.activity_view = ActivityView::SourceControl;
        let worker = GitScmWorker::open(ws.clone(), Box::new(|| {})).expect("open GitScmWorker");
        app.attach_git_scm_worker(worker);

        // Wait for background worker to deliver both status snapshot and `git log` history.
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let _ = ctx.frame(&mut renderer, &mut app);
            if app
                .scm_view()
                .history()
                .is_some_and(|h| h.commits.len() >= 4)
                && app.scm_view().snapshot().is_some()
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        let hist = app
            .scm_view()
            .history()
            .expect("background git log history must arrive");
        assert!(
            hist.commits.len() >= 4,
            "{theme_id}: expected >= 4 commits in history, got {}",
            hist.commits.len()
        );
        assert!(
            hist.max_lanes >= 2,
            "{theme_id}: branching+merge repo must use >= 2 swimlane columns, got {}",
            hist.max_lanes
        );
        let top_hash = hist.commits[0].hash.clone();

        // Capture Graph header & body geometry for one settled frame.
        let _ = ctx.frame(&mut renderer, &mut app);
        begin_scm_graph_geom_capture();
        let _ = ctx.frame(&mut renderer, &mut app);
        let geom = take_scm_graph_geom_capture();

        let hdr = geom
            .header_rect
            .unwrap_or_else(|| panic!("{theme_id}: missing Graph header_rect"));
        let hdr_cy = hdr.y + hdr.h * 0.5;

        let chev = geom
            .chevron_rect
            .unwrap_or_else(|| panic!("{theme_id}: missing Graph chevron_rect"));
        let chev_cy = chev.y + chev.h * 0.5;
        assert!(
            (chev_cy - hdr_cy).abs() <= 0.5,
            "{theme_id}: Graph chevron center_y={chev_cy} vs header center_y={hdr_cy} (diff={})",
            (chev_cy - hdr_cy).abs()
        );

        // Read the actual label bounds without adding a hit target inside the pane header.
        let title = ctx
            .accessibility()
            .nodes
            .into_iter()
            .find_map(|(_, node)| {
                let text = node.label().or_else(|| node.value())?;
                let rect = node.bounds()?;
                (text.eq_ignore_ascii_case("Graph")
                    && rect.y0 >= f64::from(hdr.y)
                    && rect.y1 <= f64::from(hdr.bottom()))
                .then_some(rect)
            })
            .unwrap_or_else(|| panic!("{theme_id}: missing Graph title label"));
        let title_cy = ((title.y0 + title.y1) * 0.5) as f32;
        assert!(
            (title_cy - hdr_cy).abs() <= 0.5,
            "{theme_id}: Graph title center_y={title_cy} vs header center_y={hdr_cy}"
        );

        let auto_r = geom
            .auto_rect
            .unwrap_or_else(|| panic!("{theme_id}: missing Graph Auto filter rect"));
        let auto_cy = auto_r.y + auto_r.h * 0.5;
        assert!(
            (auto_cy - hdr_cy).abs() <= 0.5,
            "{theme_id}: Graph Auto center_y={auto_cy} vs header center_y={hdr_cy}"
        );

        assert!(
            geom.toolbar_buttons.len() >= 5,
            "{theme_id}: expected >= 5 Graph toolbar buttons, got {:?}",
            geom.toolbar_buttons
                .iter()
                .map(|(n, _)| n)
                .collect::<Vec<_>>()
        );
        for (name, rect) in &geom.toolbar_buttons {
            let cy = rect.y + rect.h * 0.5;
            assert!(
                (cy - hdr_cy).abs() <= 0.5,
                "{theme_id}: Graph toolbar button `{name}` center_y={cy} vs header center_y={hdr_cy} (diff={})",
                (cy - hdr_cy).abs()
            );
        }

        // Body assertions: >= 4 commits rendered, non-empty swimlane segments & dots, `main` ref badge.
        assert!(
            geom.commit_row_count >= 4,
            "{theme_id}: expected >= 4 rendered Graph commit rows, got {}",
            geom.commit_row_count
        );
        assert!(
            geom.dot_count >= 4,
            "{theme_id}: expected >= 4 rendered commit dots, got {}",
            geom.dot_count
        );
        assert!(
            geom.segment_count > 0,
            "{theme_id}: expected non-empty swimlane segments"
        );
        assert!(
            geom.ref_badges.iter().any(|b| b == "main"),
            "{theme_id}: expected `main` ref badge, got {:?}",
            geom.ref_badges
        );

        // Click-to-inspect commit details asynchronously.
        assert_eq!(geom.head_bullseye_count, 1);
        assert_eq!(geom.dot_count, geom.commit_row_count);
        assert!(
            geom.ref_badges.iter().any(|name| name == "v1"),
            "{:?}",
            geom.ref_badges
        );
        click(&mut ctx, &mut renderer, &mut app, geom.commit_rows[0]);
        let details_deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < details_deadline {
            let _ = ctx.frame(&mut renderer, &mut app);
            if app.scm_view().selected_commit_details().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let det = app
            .scm_view()
            .selected_commit_details()
            .expect("commit details must load asynchronously");
        assert_eq!(det.hash, top_hash);
        assert!(
            !det.files.is_empty(),
            "merge commit must list changed files"
        );
        let rel_path = det.files[0].rel_path.clone();
        assert_eq!(rel_path, Path::new("feature.rs"));
        begin_scm_graph_geom_capture();
        ctx.frame(&mut renderer, &mut app);
        let details = take_scm_graph_geom_capture();
        assert_eq!(details.details_file_count, 1);
        click(&mut ctx, &mut renderer, &mut app, details.detail_rows[0]);
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.active_diff_tab().is_none() && Instant::now() < deadline {
            let _ = ctx.frame(&mut renderer, &mut app);
            std::thread::sleep(Duration::from_millis(20));
        }
        let tab = app.active_diff_tab().expect("async commit diff");
        assert_eq!(tab.rel_path, rel_path);
        assert_eq!(tab.source, DiffSource::Timeline);
        assert_eq!(tab.left_rope.len_bytes(), 0);
        assert_eq!(
            tab.right_rope_override.as_ref().unwrap().to_string(),
            "pub fn feat() -> u32 { 1 }\n"
        );
        assert_eq!(tab.aligned.hunks.len(), 1);
    }

    let _ = fs::remove_dir_all(&ws);
}
