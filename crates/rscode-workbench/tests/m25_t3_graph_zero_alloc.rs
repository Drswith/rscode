//! Real branch and merge history must settle without allocations or repaint.
#![allow(unsafe_code)] // Shared counting allocator.

#[path = "support/counting.rs"]
mod counting;
#[path = "support/merge_repo.rs"]
mod merge_repo;

use counting::{ALLOCATIONS, COUNTING};
use cpui::{Context, Offscreen, Theme};
use rscode_workbench::{
    ActivityView, WorkbenchApp, begin_scm_graph_geom_capture, take_scm_graph_geom_capture,
};
use rscode_workspace::GitScmWorker;
use std::cell::Cell;
use std::time::{Duration, Instant};

#[test]
fn settled_scm_graph_with_git_history_allocates_zero() {
    let ws = std::env::temp_dir().join(format!(
        "rscode-graph-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&ws).unwrap();
    merge_repo::build_branch_merge_repo(&ws);
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();
    let mut ctx = Context::new(Theme::dark());
    let mut app = WorkbenchApp::new(vec![ws.clone()]);
    app.set_font_kinds(kinds);
    app.side_bar_visible = true;
    app.activity_view = ActivityView::SourceControl;
    app.attach_git_scm_worker(GitScmWorker::open(ws.clone(), Box::new(|| {})).unwrap());
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut settled = 0;
    while settled < 5 {
        assert!(Instant::now() < deadline, "graph did not settle");
        let out = ctx.frame(&mut renderer, &mut app);
        if !out.repaint
            && app
                .scm_view()
                .history()
                .is_some_and(|h| h.commits.len() >= 4 && h.max_lanes >= 2)
        {
            settled += 1;
        } else {
            settled = 0;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    begin_scm_graph_geom_capture();
    assert!(!ctx.frame(&mut renderer, &mut app).repaint);
    assert!(take_scm_graph_geom_capture().dot_count >= 4);
    ALLOCATIONS.with(|n| n.set(0));
    COUNTING.with(|on| on.set(true));
    std::hint::black_box(Box::new(42_u64));
    COUNTING.with(|on| on.set(false));
    assert_eq!(ALLOCATIONS.with(|n| n.replace(0)), 1);
    COUNTING.with(|on| on.set(true));
    for _ in 0..16 {
        assert!(!ctx.frame(&mut renderer, &mut app).repaint);
    }
    COUNTING.with(|on| on.set(false));
    assert_eq!(ALLOCATIONS.with(Cell::get), 0);
    drop(app);
    std::fs::remove_dir_all(ws).unwrap();
}
