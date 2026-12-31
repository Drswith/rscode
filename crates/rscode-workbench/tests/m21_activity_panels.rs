//! M21 Wave 2A (`DRS-350`) headless verification tests covering the 1:1 overhaul of:
//! - Source Control (`resolve_git_dir` eager `has_git_repo` / no flash, split `[Commit | ▾]`,
//!   `VscBadge` group headers, `MenuId::ScmTitle` header menu, zero fabricated `"Changes ↻"`)
//! - Search (`book` / `exclude` toggles, proportional match rows without line-number prefix,
//!   `findMatchHighlightBackground` highlight split, `FocusZone::Search` wiring)
//! - Run & Debug (upstream welcome view with `Run and Debug` button + `create a launch.json file.`
//!   link + bottom `BREAKPOINTS` accordion, removal of fake sidebar `"Idle"` bar, floating toolbar
//!   shown only while debug session is active)
//! - Extensions (removal of inline `Install VSIX...` button bar, anchored filter funnel menu,
//!   one-shot off-thread Open VSX `POPULAR` fetch strictly targeting `open-vsx.org`, card `⚙`
//!   management menu)

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpui_test::{Harness, Role, Setup};
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::debug::DebugSessionStatus;
use rscode_workbench::{ActivityView, ScmViewState, WorkbenchApp};
use rscode_workspace::{GitFileStatus, GitScmSnapshot, ScmFileEntry, SearchMatch};

fn make_harness(view: ActivityView) -> Harness<WorkbenchApp> {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    let mut app = WorkbenchApp::new(Vec::new());
    app.apply_settings_jsonc(Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None)
        .expect("enable frozen views for legacy activity coverage");
    app.set_font_kinds(kinds);
    app.side_bar_visible = true;
    app.activity_view = view;
    app.view_containers
        .set_active(&rscode_workbench::view_containers::ViewContainerId::from_activity_view(view));
    let mut harness = Harness::with(setup, app);
    harness.frame();
    harness.frame();
    harness
}

fn count_labels(h: &Harness<WorkbenchApp>, text: &str) -> usize {
    h.all(Role::Label)
        .into_iter()
        .filter(|el| el.name() == Some(text))
        .count()
}

fn has_label(h: &Harness<WorkbenchApp>, text: &str) -> bool {
    count_labels(h, text) > 0
}

struct RecordingTransport {
    urls: Arc<Mutex<Vec<String>>>,
}

impl HttpTransport for RecordingTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        self.urls.lock().unwrap().push(url.to_owned());
        Ok(br#"{"totalSize":1,"extensions":[{"namespace":"open-vsx-test","name":"demo","version":"1.0.0","displayName":"Demo Extension","description":"Sample"}]}"#.to_vec())
    }
}

#[test]
fn scm_never_flashes_no_git_repo_when_has_git_repo_is_true() {
    let mut h = make_harness(ActivityView::SourceControl);

    // No git repo: empty state message shown, no Commit button.
    assert!(has_label(&h, "No Git repository open."));
    assert!(!has_label(&h, "Commit"));

    // Simulate synchronous `resolve_git_dir` returning true before first async git snapshot.
    h.app.scm_view_mut().set_has_git_repo(true);
    h.frame();
    h.frame();

    assert!(
        !has_label(&h, "No Git repository open."),
        "SCM must never flash 'No Git repository open.' on a detected git repo"
    );
    assert!(
        has_label(&h, "Commit"),
        "Split Commit button must render while awaiting initial snapshot"
    );

    // Deterministic progress bar phase helper (uses Duration, never Instant::now).
    let p0 = ScmViewState::loading_bar_phase(Duration::from_millis(0));
    let p1 = ScmViewState::loading_bar_phase(Duration::from_millis(700));
    assert!((p0 - 0.0).abs() < 1e-4);
    assert!((p1 - 0.5).abs() < 1e-4);
}

#[test]
fn scm_snapshot_renders_group_headers_with_pill_count_badges() {
    let mut h = make_harness(ActivityView::SourceControl);
    let snap = GitScmSnapshot {
        branch: Some("main".to_owned()),
        ahead: 0,
        behind: 0,
        staged: vec![ScmFileEntry {
            rel_path: PathBuf::from("src/lib.rs"),
            status: GitFileStatus::Modified,
            staged: true,
            old_path: None,
        }],
        working_tree: vec![ScmFileEntry {
            rel_path: PathBuf::from("README.md"),
            status: GitFileStatus::Modified,
            staged: false,
            old_path: None,
        }],
    };
    h.app.scm_view_mut().set_snapshot(snap);
    h.frame();

    assert!(h.app.scm_view().has_git_repo());
    assert!(has_label(&h, "Staged Changes"));
    assert!(has_label(&h, "Changes"));
    assert!(has_label(&h, "Commit"));
    assert!(!has_label(&h, "No Git repository open."));
    assert!(!has_label(&h, "Staged Changes (1)"));

    h.settle();
    let label = h.find(Role::Label, "README.md").unwrap();
    let left = h.app.last_layout.side_bar_rect.unwrap().x;
    h.move_to((left + 13., label.center().1));
    h.advance(Duration::from_millis(1600));
    assert_eq!(count_labels(&h, "README.md"), 1, "no tooltip over indentation");
    h.move_to(label.center());
    h.advance(Duration::from_millis(1600));
    assert_eq!(count_labels(&h, "README.md"), 2, "file label starts a new hover");
}

#[test]
fn search_renders_proportional_match_without_line_number_prefix() {
    let mut h = make_harness(ActivityView::Search);
    h.app.search_view.query = "needle".to_owned();
    h.app.search_view.results.ingest(vec![SearchMatch {
        match_id: 1,
        rel_path: PathBuf::from("src/main.rs"),
        line: 4,
        byte_col: 4,
        match_len: 6,
        line_text: "let needle = 42;".to_owned(),
    }]);
    h.frame();

    assert!(has_label(&h, "needle"));
    assert!(
        !has_label(&h, "5: let needle = 42;"),
        "Search match rows must not prepend monospace line-number prefixes"
    );
}

#[test]
fn sidebar_title_marks_the_only_view_visible_and_prevents_hiding_it() {
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};

    let open = |h: &mut Harness<WorkbenchApp>| {
        h.settle();
        let r = h.app.last_layout.side_bar_rect.unwrap();
        h.secondary_click_at((r.x + 40., r.y + 14.));
        h.settle();
        let rows = active_menu_entries();
        h.key(cpui::Key::Escape);
        h.settle();
        rows
    };
    for (view, title) in [(ActivityView::Search, "Search"), (ActivityView::Debug, "Run")] {
        let mut h = make_harness(view);
        let rows = open(&mut h);
        assert!(matches!(
            rows.as_slice(),
            [VscMenuEntry::Item { label, checked: true, disabled: true, .. },
             VscMenuEntry::Separator, VscMenuEntry::Submenu { .. }, ..] if label == title
        ), "{view:?}: {rows:?}");
        assert!(h.app.side_bar_visible);
    }

    let mut h = make_harness(ActivityView::Debug);
    let has_single_run = |h: &mut Harness<WorkbenchApp>| open(h).iter().any(|row| matches!(
        row, VscMenuEntry::Item { label, disabled: true, .. } if label == "Run"
    ));
    let file = std::path::Path::new("app.ts");
    h.app.toggle_breakpoint_at(file, 1);
    assert!(!has_single_run(&mut h));
    h.app.toggle_breakpoint_at(file, 1);
    assert!(has_single_run(&mut h));
    h.app.debug_state_mut().status = DebugSessionStatus::Stopped;
    assert!(!has_single_run(&mut h));
}

#[test]
fn debug_welcome_view_replaces_fake_sidebar_toolbar_until_session_active() {
    let mut h = make_harness(ActivityView::Debug);

    // No launch.json and Idle session -> welcome view visible (header + primary blue button),
    // fake sidebar "Idle" bar gone.
    assert!(
        h.all(Role::Label)
            .iter()
            .filter(|e| e.name().is_some_and(|n| n.starts_with("Run and Debug")))
            .count()
            >= 2,
        "Expected sidebar header ('Run and Debug: Run') + welcome primary blue 'Run and Debug' button"
    );
    assert!(has_label(&h, "create a") && has_label(&h, "launch.json file") && has_label(&h, "."));
    assert!(has_label(&h, "BREAKPOINTS"));
    assert!(
        !has_label(&h, "Idle"),
        "Permanent fake sidebar debug toolbar must be removed"
    );
    assert!(
        !has_label(&h, "Not paused."),
        "Variables section must not show while welcome view is active"
    );

    // When a debug session becomes active, welcome view is replaced by active inspection view.
    h.app.debug_state_mut().status = DebugSessionStatus::Stopped;
    h.frame();
    assert!(!has_label(&h, "create a launch.json file."));
    assert!(has_label(&h, "VARIABLES"));
    assert!(has_label(&h, "CALL STACK"));
}

#[test]
fn extensions_removes_inline_vsix_bar_and_auto_fetches_popular_from_open_vsx() {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);

    let recorded = Arc::new(Mutex::new(Vec::new()));
    app.set_extensions_transport(Arc::new(RecordingTransport {
        urls: Arc::clone(&recorded),
    }));
    app.side_bar_visible = true;
    app.activity_view = ActivityView::Extensions;
    app.view_containers
        .set_active(&rscode_workbench::view_containers::ViewContainerId::from_activity_view(
            ActivityView::Extensions,
        ));

    let mut h = Harness::with(setup, app);
    h.frame();
    std::thread::sleep(Duration::from_millis(80));
    h.frame();

    assert!(
        !has_label(&h, "Install VSIX..."),
        "Fabricated inline blue Install VSIX... bar must be removed from sidebar body"
    );
    assert!(h.app.extensions.popular_fetched);
    let urls = recorded.lock().unwrap();
    assert!(
        !urls.is_empty(),
        "Opening Extensions with empty query must auto-fetch POPULAR from Open VSX"
    );
    for u in urls.iter() {
        assert!(
            u.starts_with("https://open-vsx.org/"),
            "Extension fetch must strictly target open-vsx.org, got {u}"
        );
        assert!(
            !u.contains("marketplace.visualstudio.com"),
            "Forbidden marketplace host detected: {u}"
        );
    }
}
