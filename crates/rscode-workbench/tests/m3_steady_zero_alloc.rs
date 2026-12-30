//! M3-AC4: A settled workbench frame (Side Bar + Split Editor + Bottom Terminal + Status Bar)
//! must request zero continuous repaints and perform ZERO heap allocations.

#![allow(unsafe_code)] // The counting global allocator.

#[path = "support/counting.rs"]
mod counting;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use counting::{ALLOCATIONS, COUNTING};
use std::cell::Cell;

use cpui::{Context, Offscreen, Theme};
use rscode_workbench::WorkbenchApp;
use rscode_workspace::CommandId;

#[test]
fn settled_user_task_picker_allocates_zero() {
    let tmp = support::fixture();
    let root = tmp.0.join("folder");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(tmp.0.join("tasks.json"), r#"{"tasks":[{"label":"lint","command":"echo ok"}]}"#).unwrap();
    let mut app = WorkbenchApp::with_settings_path(vec![root], tmp.0.join("settings.json"));
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut renderer = Offscreen::with_fonts(1024.0, 768.0, 1.0, &fonts).unwrap();
    let mut ctx = Context::new(Theme::dark());
    app.open_task_picker();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.tasks_ui().tasks.is_empty() || ctx.frame(&mut renderer, &mut app).repaint {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.poll_background_updates();
    }
    assert_eq!(app.quick_input_items()[0].detail, "User");
    for _ in 0..8 {
        ctx.frame(&mut renderer, &mut app);
    }
    ALLOCATIONS.with(|n| n.set(0));
    COUNTING.with(|on| on.set(true));
    for _ in 0..16 {
        ctx.frame(&mut renderer, &mut app);
    }
    COUNTING.with(|on| on.set(false));
    assert!(app.quick_input_open);
    assert_eq!(ALLOCATIONS.with(Cell::get), 0);
}

#[test]
fn settled_grouped_search_and_timeline_allocate_zero() {
    use rscode_workbench::ViewContainerId::{Explorer, Problems, Search, Timeline};
    let mut app = WorkbenchApp::new(Vec::new());
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut renderer = Offscreen::with_fonts(1280., 800., 1., &fonts).unwrap();
    let mut ctx = Context::new(Theme::dark());
    app.dock_view_in(Search, Explorer);
    app.dock_view_in(Timeline, Problems);
    for _ in 0..16 {
        app.poll_background_updates();
        ctx.frame(&mut renderer, &mut app);
    }
    assert!(app.side_bar_visible && app.panel_visible);
    ALLOCATIONS.with(|n| n.set(0));
    COUNTING.with(|on| on.set(true));
    for _ in 0..16 {
        ctx.frame(&mut renderer, &mut app);
    }
    COUNTING.with(|on| on.set(false));
    assert_eq!(ALLOCATIONS.with(Cell::get), 0);
}

#[test]
fn settled_full_workbench_steady_frames_allocate_zero() {
    measure_full_workbench(false, false);
}

#[test]
fn m25_custom_terminal_title_steady_frames_allocate_zero() {
    measure_full_workbench(true, false);
}

#[test]
fn settled_open_editors_across_groups_allocate_zero() {
    measure_full_workbench(false, true);
}

fn measure_full_workbench(custom_title: bool, open_editors: bool) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();

    let mut ctx = Context::new(Theme::dark());
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    // Show ALL major zones simultaneously: Side Bar + Split Frame::cell_* Editor +
    // Bottom Frame::cell_* Terminal Panel + Status Bar.
    app.side_bar_visible = true;
    app.panel_visible = true;
    app.execute_command(CommandId::SPLIT_EDITOR);
    if open_editors {
        app.apply_settings_jsonc(
            Some(r#"{"explorer.openEditors.sortOrder":"alphabetical"}"#), None,
        ).unwrap();
        app.explorer_panes.set_visible(rscode_workbench::ExplorerPaneId::OpenEditors, true);
        assert!(app.apply_edit_for_test(rscode_core::EditCommand::InsertText("x".into())));
        app.execute_command(CommandId::PIN_EDITOR);
        assert!(app.editor_groups.active_group().unwrap().active_tab_ref().unwrap().is_sticky);
    }

    if custom_title {
        app.apply_settings_jsonc(
            Some(r#"{"terminal.integrated.tabs.title":"${process}${separator}${sequence}"}"#),
            None,
        ).unwrap();
        assert_eq!(app.terminal_settings().tabs_title, "${process}${separator}${sequence}");
        app.panel_tab = rscode_workbench::PanelTab::Terminal;
        if app.terminals().is_empty() {
            app.new_terminal();
        }
        assert_eq!(app.terminals().len(), 1);
        app.active_terminal_mut().unwrap().feed_output(b"\x1b]2;steady\x07");
    }

    // Warm up caches and settle layout/fonts/syntax worker.
    let mut last_out = ctx.frame(&mut renderer, &mut app);
    for _ in 0..5 {
        last_out = ctx.frame(&mut renderer, &mut app);
    }
    // Give background syntax worker a tiny window to settle initial ParseFull, then render twice.
    std::thread::sleep(std::time::Duration::from_millis(250));
    for _ in 0..3 {
        last_out = ctx.frame(&mut renderer, &mut app);
    }
    assert!(
        !last_out.repaint,
        "settled workbench must request zero continuous repaints (0% idle CPU)"
    );

    // Verify allocator hook is active.
    COUNTING.with(|on| on.set(true));
    std::hint::black_box(Box::new(42_u64));
    COUNTING.with(|on| on.set(false));
    assert_eq!(ALLOCATIONS.with(Cell::get), 1);
    ALLOCATIONS.with(|n| n.set(0));

    // Measure 16 steady frames with Side Bar + Split Editor + Terminal Panel + Status Bar visible.
    let mut outputs = Vec::with_capacity(16);
    COUNTING.with(|on| on.set(true));
    for _ in 0..16 {
        outputs.push(ctx.frame(&mut renderer, &mut app));
    }
    COUNTING.with(|on| on.set(false));

    let allocations = ALLOCATIONS.with(Cell::get);
    eprintln!("BENCHMARK steady_frames=16 allocations={allocations}");
    assert!(outputs.iter().all(|o| !o.repaint));
    assert_eq!(
        allocations, 0,
        "expected 0 heap allocations across 16 steady frames, got {allocations}"
    );
}

#[test]
fn settled_workspace_split_markdown_preview_allocates_zero() {
    let dir = std::env::temp_dir().join(format!("rscode-m8-zero-alloc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(
        dir.join("README.md"),
        "# Zero Alloc\n\nPure-CPU **Markdown** preview.\n",
    )
    .expect("write md");

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();

    let mut ctx = Context::new(Theme::dark());
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);
    app.side_bar_visible = false;
    app.panel_visible = false;
    assert!(app.open_file(std::path::Path::new("README.md"), false));
    app.execute_command(CommandId::PREVIEW_MARKDOWN_SIDE);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        app.poll_background_updates();
        let _ = ctx.frame(&mut renderer, &mut app);
        if app.preview.markdown_doc(std::path::Path::new("README.md")).is_some() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "timed out waiting for md preview");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let mut last_out = ctx.frame(&mut renderer, &mut app);
    for _ in 0..8 {
        last_out = ctx.frame(&mut renderer, &mut app);
        if !last_out.repaint {
            break;
        }
    }
    assert!(
        !last_out.repaint,
        "workspace + split MarkdownPreview must settle without requesting continuous repaints"
    );

    let mut outputs = Vec::with_capacity(16);
    ALLOCATIONS.with(|n| n.set(0));
    COUNTING.with(|on| on.set(true));
    for _ in 0..16 {
        outputs.push(ctx.frame(&mut renderer, &mut app));
    }
    COUNTING.with(|on| on.set(false));

    let allocations = ALLOCATIONS.with(Cell::get);
    let _ = std::fs::remove_dir_all(&dir);
    eprintln!("BENCHMARK workspace_preview_steady_frames=16 allocations={allocations}");
    assert!(outputs.iter().all(|o| !o.repaint));
    assert_eq!(
        allocations, 0,
        "expected 0 heap allocations across 16 workspace + preview steady frames, got {allocations}"
    );
}

#[test]
fn settled_multi_root_explorer_allocates_zero() {
    let base = std::env::temp_dir().join(format!("rscode-m17-zero-alloc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let alpha = base.join("alpha");
    let beta = base.join("beta");
    std::fs::create_dir_all(&alpha).unwrap();
    std::fs::create_dir_all(&beta).unwrap();
    std::fs::write(alpha.join("a.rs"), "pub fn a() {}\n").unwrap();
    std::fs::write(beta.join("b.rs"), "pub fn b() {}\n").unwrap();

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();

    let mut ctx = Context::new(Theme::dark());
    let mut app = WorkbenchApp::new_desktop_isolated(vec![alpha], Some(&base), None, None);
    app.timeline_state.local_history_mut().set_history_root(base.join("History"));
    app.set_font_kinds(kinds);
    let r_beta = app.add_root_folder(beta, None);
    let timeline = rscode_workbench::ExplorerPaneId::Timeline;
    app.explorer_panes.set_visible(timeline, true);

    // Secondary-root tabs store absolute paths, primary-root tabs can be relative.
    assert!(app.open_file_in_root(r_beta, std::path::Path::new("b.rs"), false));
    app.explorer_panes.set_expanded(timeline, false);
    measure_timeline(&mut ctx, &mut renderer, &mut app, None);
    app.explorer_panes.set_expanded(timeline, true);
    measure_timeline(&mut ctx, &mut renderer, &mut app, Some("b.rs"));
    assert!(app.open_file(std::path::Path::new("a.rs"), false));
    measure_timeline(&mut ctx, &mut renderer, &mut app, Some("a.rs"));
    app.explorer_panes.set_expanded(rscode_workbench::ExplorerPaneId::Outline, true);
    measure_timeline(&mut ctx, &mut renderer, &mut app, Some("a.rs"));
    assert!(!app.outline_state.cached_rows().is_empty());
    drop(app);
    let _ = std::fs::remove_dir_all(&base);
}

fn measure_timeline(ctx: &mut Context, renderer: &mut Offscreen, app: &mut WorkbenchApp, target: Option<&str>) {
    let file = target.unwrap_or("collapsed");
    app.poll_background_updates();
    let _ = ctx.frame(renderer, app);
    assert_eq!(app.timeline_state.active_rel_path(), target.map(std::path::Path::new));
    // Wait for frame-spawned background glyph caches (e.g. editor decorations) to finish
    // before entering the 16-frame zero-allocation measurement window.
    std::thread::sleep(std::time::Duration::from_millis(250));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        app.poll_background_updates();
        if !ctx.frame(renderer, app).repaint && !app.timeline_state.is_loading() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "Timeline did not settle for {file}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    ALLOCATIONS.with(|n| n.set(0));
    COUNTING.with(|on| on.set(true));
    for _ in 0..16 {
        let out = ctx.frame(renderer, app);
        assert!(!out.repaint);
    }
    COUNTING.with(|on| on.set(false));

    let allocations = ALLOCATIONS.with(Cell::get);
    let outline = app.explorer_panes.is_expanded(rscode_workbench::ExplorerPaneId::Outline);
    eprintln!("BENCHMARK multi_root_explorer_steady_frames=16 allocations={allocations} file={file} outline={outline}");
    assert_eq!(
        allocations, 0,
        "expected 0 heap allocations across 16 multi-root Explorer steady frames, got {allocations}"
    );
}

#[test]
fn settled_zh_cn_workbench_steady_frames_allocate_zero() {
    let zh_json = r#"{
      "version": "1.0.0",
      "contents": {
        "vs/workbench/browser/parts/titlebar/menubar.contribution": {
          "mFile": "文件(&&F)",
          "mEdit": "编辑(&&E)",
          "mSelection": "选择(&&S)",
          "mView": "查看(&&V)",
          "mGoto": "转到(&&G)",
          "mTerminal": "终端(&&T)",
          "mHelp": "帮助(&&H)"
        },
        "vs/workbench/contrib/debug/browser/debug.contribution": {
          "run": "运行(&&R)",
          "run and debug": "运行和调试",
          "debugPanel": "调试控制台"
        },
        "vs/workbench/contrib/files/browser/explorerViewlet": { "explore": "资源管理器" },
        "vs/workbench/contrib/search/browser/search.contribution": { "search": "搜索" },
        "vs/workbench/contrib/scm/browser/activity": { "status.scm": "源代码管理" },
        "vs/workbench/contrib/extensions/browser/extensions.contribution": { "extensions": "扩展" },
        "vs/workbench/contrib/markers/browser/markers.contribution": { "miMarker": "问题(&&P)" },
        "vs/workbench/contrib/output/browser/output.contribution": { "output": "输出" },
        "vs/workbench/contrib/terminal/browser/terminal.contribution": { "terminal": "终端" },
        "vs/workbench/contrib/files/browser/views/openEditorsView": { "openEditors": "打开的编辑器" },
        "vs/workbench/contrib/outline/browser/outline.contribution": { "name": "大纲" },
        "vs/workbench/contrib/preferences/browser/settingsLayout": { "timeline": "时间线" }
      }
    }"#;

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();

    let mut ctx = Context::new(Theme::dark());
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    let catalog = rscode_workspace::nls::NlsCatalog::from_main_i18n_json("zh-cn", zh_json)
        .expect("parse zh-cn catalog");
    app.set_nls_catalog(std::sync::Arc::new(catalog));
    app.side_bar_visible = true;
    app.panel_visible = true;
    app.execute_command(CommandId::SPLIT_EDITOR);

    let mut last_out = ctx.frame(&mut renderer, &mut app);
    for _ in 0..5 {
        last_out = ctx.frame(&mut renderer, &mut app);
    }
    std::thread::sleep(std::time::Duration::from_millis(250));
    for _ in 0..3 {
        last_out = ctx.frame(&mut renderer, &mut app);
    }
    assert!(
        !last_out.repaint,
        "settled zh-cn workbench must request zero continuous repaints"
    );

    ALLOCATIONS.with(|n| n.set(0));
    COUNTING.with(|on| on.set(true));
    for _ in 0..16 {
        let out = ctx.frame(&mut renderer, &mut app);
        assert!(!out.repaint);
    }
    COUNTING.with(|on| on.set(false));

    let allocations = ALLOCATIONS.with(Cell::get);
    eprintln!("BENCHMARK zh_cn_steady_frames=16 allocations={allocations}");
    assert_eq!(
        allocations, 0,
        "expected 0 heap allocations across 16 settled zh-cn frames, got {allocations}"
    );
}

#[test]
fn settled_goto_line_preview_allocates_zero() {
    let mut app = WorkbenchApp::new(Vec::new());
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut renderer = Offscreen::with_fonts(1024., 768., 1., &fonts).unwrap();
    let mut ctx = Context::new(Theme::dark());
    app.open_memory_buffer("go.txt".into(), "a\n\t文x\n😀z", false);
    app.open_quick_input(rscode_workbench::QuickInputMode::GotoLine, ":2:7".into());
    for _ in 0..16 {
        app.poll_background_updates();
        ctx.frame(&mut renderer, &mut app);
    }
    assert_eq!(app.active_tab_view().unwrap().preview_line, Some(2));
    ALLOCATIONS.with(|n| n.set(0));
    COUNTING.with(|on| on.set(true));
    for _ in 0..16 {
        ctx.frame(&mut renderer, &mut app);
    }
    COUNTING.with(|on| on.set(false));
    assert_eq!(ALLOCATIONS.with(Cell::get), 0);
}
