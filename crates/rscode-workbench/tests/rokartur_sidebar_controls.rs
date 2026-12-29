//! Sidebar interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{
    ScmGraphGeom, WorkbenchApp, begin_scm_graph_geom_capture, take_scm_graph_geom_capture,
};
use rscode_workspace::{CommandId, GitFileStatus, GitScmSnapshot, Platform, ScmFileEntry};
use std::{fs, path::Path, process::Command, time::Duration};
use support::{Desktop, Fixture, center, desktop, fixture, icon, label, shortcut, wait_for};

fn repo(files: &[(&str, &str)]) -> Fixture {
    let tmp = fixture();
    let root = tmp.0.join("repo");
    fs::create_dir_all(root.join("sub")).unwrap();
    for &(path, text) in files {
        let p = root.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    tmp
}
fn app(tmp: &Fixture, root: bool, platform: Platform) -> WorkbenchApp {
    let mut a = WorkbenchApp::with_options(
        if root {
            vec![tmp.0.join("repo")]
        } else {
            vec![]
        },
        platform,
        Some(tmp.0.join("settings.json")),
        Some(tmp.0.join("session.jsonc")),
        false,
    );
    a.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    a.set_extensions_dir(tmp.0.join("extensions"));
    a
}
fn window(tmp: &Fixture, platform: Platform) -> Desktop {
    let mut h = desktop(app(tmp, true, platform));
    wait_for(&mut h, |app| {
        app.workspace_index
            .as_ref()
            .is_some_and(|index| index.file_count() > 0)
    });
    h
}
fn side(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}
fn labels(h: &Desktop, r: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| r.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}
fn names(h: &Desktop) -> Vec<String> {
    labels(h, side(h))
}
fn row(h: &Desktop, s: &str) -> (f32, f32) {
    center(label(h, side(h), s))
}
fn click(h: &mut Desktop, s: &str) {
    h.click_at(row(h, s));
    h.settle();
}
fn key(h: &mut Desktop, k: Key) {
    h.key(k);
    h.settle();
}
fn run(h: &mut Desktop, id: &'static str) {
    h.app.execute_command(CommandId(id));
    h.settle();
}
fn delay(h: &mut Desktop, ms: u64) {
    h.advance(Duration::from_millis(ms));
    h.frame();
    h.settle();
}
fn leave(h: &mut Desktop) {
    h.leave();
    h.settle();
}
fn pixel(h: &Desktop, x: f32, y: f32) -> u32 {
    let s = h.snapshot();
    s.pixels[y as usize * s.width as usize + x as usize] & 0xffffff
}
fn select(h: &mut Desktop, s: &str) {
    h.secondary_click_at(row(h, s));
    h.settle();
    key(h, Key::Escape);
    leave(h);
}
fn refresh(h: &mut Desktop) {
    run(h, "workbench.files.action.refreshFilesExplorer");
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(10));
        h.frame();
    }
    h.settle();
}
fn short(h: &Desktop) -> Vec<String> {
    let mut items = names(h);
    // Highlighted text is emitted in runs in the accessibility tree.
    if let Some(i) = items.windows(2).position(|w| w == ["needle", ".rs"]) {
        let first = label(h, side(h), "needle");
        let suffix = label(h, side(h), ".rs");
        assert_eq!(first.y, suffix.y);
        items[i].push_str(".rs");
        items.remove(i + 1);
    }
    items
        .into_iter()
        .filter(|s| {
            matches!(
                s.as_str(),
                "sub"
                    | "a.txt"
                    | "other.md"
                    | "needle.rs"
                    | "inner"
                    | "kept.txt"
                    | "added.txt"
                    | "c.txt"
                    | "c copy.txt"
                    | "c copy 2.txt"
            )
        })
        .collect()
}
fn background(h: &Desktop, s: &str) -> u32 {
    pixel(h, side(h).right() - 48., row(h, s).1)
}
#[test]
fn explorer_letter_timeout_moves_focus() {
    let f = repo(&[("a.txt", "")]);
    let mut h = window(&f, Platform::MacOs);
    select(&mut h, "a.txt");
    let colors = |h: &Desktop| ["sub", "a.txt"].map(|name| background(h, name));
    let initial = colors(&h);
    shortcut(&mut h, "s");
    let first = colors(&h);
    shortcut(&mut h, "x");
    let no_match = colors(&h);
    std::thread::sleep(Duration::from_millis(805));
    delay(&mut h, 800);
    shortcut(&mut h, "a");
    let last = colors(&h);
    assert!(
        initial[0] != initial[1]
            && first == [initial[1], initial[0]]
            && no_match == first
            && last == initial,
        "[RK-9400] Expected s, x, 800ms pause and a to move the Explorer highlight to sub, stay there, then return to a.txt"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn explorer_filter_visible_results() {
    let f = repo(&[("a.txt", ""), ("sub/needle.rs", ""), ("other.md", "")]);
    let mut h = window(&f, Platform::MacOs);
    select(&mut h, "a.txt");
    let initial = short(&h);
    assert_eq!(initial, ["sub", "a.txt", "other.md"]);
    shortcut(&mut h, "cmd-alt-f");
    assert!(h.app.explorer_panes.ux.filter.open);
    h.type_text("needle");
    delay(&mut h, 350);
    assert_eq!(h.app.explorer_panes.ux.filter.query, "needle");
    let highlighted = short(&h);
    click(&mut h, &icon("list-filter"));
    delay(&mut h, 350);
    let filtered = short(&h);
    key(&mut h, Key::Escape);
    delay(&mut h, 350);
    let restored = short(&h);
    assert!(!h.app.explorer_panes.ux.filter.open);
    shortcut(&mut h, "cmd-alt-f");
    delay(&mut h, 350);
    let reopened = short(&h);
    assert!(h.app.explorer_panes.ux.filter.open);
    assert!(
        highlighted == initial
            && filtered == ["sub", "needle.rs"]
            && restored == initial
            && reopened == filtered
            && h.app.explorer_panes.ux.filter.query == "needle",
        "[RK-9401] Explorer rows after highlight, filter, Escape and reopen were {highlighted:?}, {filtered:?}, {restored:?}, {reopened:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn explorer_drop_folder_import_keeps_existing_rows() {
    let f = repo(&[("a.txt", ""), ("sub/inner/kept.txt", "kept")]);
    let from = f.0.join("external/inner");
    fs::create_dir_all(&from).unwrap();
    fs::write(from.join("added.txt"), "added").unwrap();
    fs::write(
        f.0.join("settings.json"),
        r#"{"explorer.compactFolders":false}"#,
    )
    .unwrap();
    let mut h = window(&f, Platform::MacOs);
    let at = row(&h, "sub");
    h.ctx.input.file_hover = true;
    h.move_to(at);
    h.ctx.input.file_hover = false;
    h.ctx.input.dropped = vec![from.clone()];
    h.frame();
    h.settle();
    refresh(&mut h);
    if short(&h).contains(&"sub".into()) && !short(&h).contains(&"inner".into()) {
        click(&mut h, "sub");
    }
    if short(&h).contains(&"inner".into()) && !short(&h).contains(&"kept.txt".into()) {
        click(&mut h, "inner");
    }
    let rows = short(&h);
    assert!(
        rows.windows(3)
            .any(|w| w == ["inner", "added.txt", "kept.txt"]),
        "[RK-9402] Dropping inner on sub should show added.txt next to kept.txt under inner, saw {rows:?}"
    );
    assert_eq!(fs::read_to_string(from.join("added.txt")).unwrap(), "added");
}
#[test]
#[ignore = "explicit difference suite"]
fn explorer_drag_to_folder_shows_child() {
    let f = repo(&[("a.txt", "hello"), ("sub/a.txt", "hello")]);
    let mut h = window(&f, Platform::MacOs);
    click(&mut h, "sub");
    assert_eq!(short(&h), ["sub", "a.txt", "a.txt"]);
    // Start from the state after the original copy branch: two identically
    // named files and an expanded target. Drag only the root row.
    let from = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| e.name() == Some("a.txt") && side(&h).contains(e.center().0, e.center().1))
        .map(|e| e.center())
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    let to = row(&h, "sub");
    h.press_at(from);
    h.move_to((from.0, from.1 - 10.));
    h.move_to(to);
    h.release_at(to);
    h.settle();
    refresh(&mut h);
    let rows = short(&h);
    if rows == ["sub"] {
        click(&mut h, "sub");
    }
    let nested = short(&h) == ["sub", "a.txt"] && row(&h, "a.txt").0 > from.0;
    assert!(
        nested,
        "[RK-9403] Dragging a.txt into sub should leave only the nested copy, saw {:?}",
        short(&h)
    );
    assert!(!f.0.join("repo/a.txt").exists());
}
#[test]
#[ignore = "explicit difference suite"]
fn explorer_rename_after_reactivation() {
    let f = repo(&[("a.txt", "hello")]);
    let mut h = window(&f, Platform::MacOs);
    select(&mut h, "a.txt");
    key(&mut h, Key::Enter);
    for active in [false, true] {
        h.ctx.set_window_focused(active);
        h.frame();
        h.settle();
    }
    shortcut(&mut h, "cmd-a");
    h.type_text("c.txt");
    key(&mut h, Key::Enter);
    refresh(&mut h);
    let rows = short(&h);
    assert!(
        rows == ["sub", "c.txt"],
        "[RK-9404] After Enter, window reactivation and editing the filename the Explorer should show c.txt, got {rows:?}"
    );
    assert_ne!(background(&h, "sub"), background(&h, "c.txt"));
}

fn search() -> (Fixture, Desktop) {
    let f = repo(&[
        ("a.txt", "alpha beta\nAlpha\n"),
        ("sub/b.txt", "alphabet alpha\n"),
    ]);
    let mut h = window(&f, Platform::MacOs);
    shortcut(&mut h, "cmd-shift-f");
    h.type_text("alpha");
    h.settle();
    wait_for(&mut h, |a| {
        !a.search_view.is_searching() && a.search_view.results.total_matches() == 4
    });
    leave(&mut h);
    (f, h)
}
#[test]
fn search_summary_link_position() {
    let (_f, h) = search();
    let left = label(&h, side(&h), "4 results in 2 files - ");
    let link = label(&h, side(&h), "Open in editor");
    let delta = link.x - left.x;
    let font = rscode_workbench::vsc_ui::active_system_font();
    let mut fonts = cpui_test::fonts();
    WorkbenchApp::configure_fonts(&mut fonts);
    // The upstream 179.5px is tied to its 2x mock font. Measure the same
    // trailing space and separator with the headless workbench font.
    let expected = cpui::FontSystem::new(&fonts)
        .unwrap()
        .measure(font, "4 results in 2 files - ");
    assert!(
        (delta - expected).abs() <= 0.5,
        "[RK-9405] Search result link should follow the measured count span, got {delta}px"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn search_shift_click_selects_multiple_rows() {
    let (_f, mut h) = search();
    let top = row(&h, "a.txt").1;
    assert_eq!(row(&h, "b.txt").1 - top, 66.);
    let scan =
        |h: &Desktop| [0, 1, 2, 3, 4, 5].map(|i| pixel(h, side(h).x + 15., top + 22. * i as f32));
    let base = scan(&h);
    h.secondary_click_at(row(&h, "a.txt"));
    h.settle();
    key(&mut h, Key::Escape);
    leave(&mut h);
    let first = scan(&h);
    h.hold_shift(true);
    h.click_at((side(&h).x + 75., top + 4. * 22.));
    h.hold_shift(false);
    leave(&mut h);
    let after = scan(&h);
    assert!(first[0] != base[0] && first[1..] == base[1..]);
    assert!(
        (0..5).all(|i| after[i] != base[i]) && after[5] == base[5],
        "[RK-9406] Shift-click on the fifth Search row did not highlight the first five rows together"
    );
}
fn git(path: &Path, args: &[&str], data: &str) {
    use std::{io::Write, process::Stdio};
    let mut command = Command::new("git");
    command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", path.join("no-config"))
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_WORK_TREE")
        .current_dir(path)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(data.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}
fn history(count: usize) -> (Fixture, Desktop) {
    use std::fmt::Write;
    let f = repo(&[]);
    let root = f.0.join("repo");
    git(&root, &["init", "--template=", "-b", "main"], "");
    // Build isolated local history through Git plumbing, without remotes.
    let mut data = String::new();
    for i in 1..=count {
        let subject = format!("Revision {i}");
        writeln!(data,"commit refs/heads/main\nmark :{i}\ncommitter Ana <a@example.invalid> {} +0000\ndata {}\n{subject}",1700000000+i,subject.len()).unwrap();
        if i > 1 {
            writeln!(data, "from :{}", i - 1).unwrap();
        }
        if i == count {
            for path in [
                "Hausgeist.UnitTests/Tests.cs",
                "Hausgeist/Program.cs",
                "Zeta.md",
                "alpha.md",
                "docs/readme.md",
            ] {
                writeln!(data, "M 100644 inline {path}\ndata 1\nx").unwrap();
            }
        }
        data.push('\n');
    }
    for name in ["heads/a", "heads/b", "tags/v1"] {
        writeln!(data, "reset refs/{name}\nfrom :{count}\n").unwrap();
    }
    git(&root, &["fast-import", "--quiet"], &data);
    git(&root, &["reset", "--hard", "HEAD"], "");
    let mut h = window(&f, Platform::MacOs);
    h.resize(1320, 1010);
    h.settle();
    shortcut(&mut h, "ctrl-shift-g");
    wait_for(&mut h, |a| {
        a.scm_view()
            .history()
            .is_some_and(|s| !s.commits.is_empty())
    });
    assert!(names(&h).contains(&format!("Revision {count}")));
    (f, h)
}
fn capture(h: &mut Desktop) -> ScmGraphGeom {
    begin_scm_graph_geom_capture();
    h.frame();
    take_scm_graph_geom_capture()
}
#[test]
#[ignore = "explicit difference suite"]
fn graph_change_rows_have_path_order() {
    let (_f, mut h) = history(3);
    let g = capture(&mut h);
    h.click_at(center(g.commit_rows[0]));
    h.settle();
    wait_for(&mut h, |a| a.scm_view().selected_commit_details().is_some());
    let rows = names(&h);
    assert_eq!(capture(&mut h).detail_rows.len(), 5);
    let expected = ["alpha.md", "Zeta.md", "readme.md", "Program.cs", "Tests.cs"];
    let actual = rows
        .iter()
        .filter(|s| expected.contains(&s.as_str()))
        .map(String::as_str)
        .collect::<Vec<_>>();
    assert!(
        actual == expected,
        "[RK-9407] Commit change rows should put root files before subfolders in case-insensitive path order, got {actual:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn graph_auto_ref_picker_categories() {
    let (_f, mut h) = history(3);
    let g = capture(&mut h);
    assert!(
        ["a", "b", "v1"]
            .iter()
            .all(|n| names(&h).iter().any(|s| s == n))
    );
    let at = center(g.auto_rect.unwrap());
    h.move_to(at);
    h.click_at(at);
    h.settle();
    let labels = h
        .app
        .quick_input_rect()
        .map(|q| labels(&h, q))
        .unwrap_or_default();
    assert!(
        ["All", "Auto", "branches", "a", "b", "tags", "v1"]
            .iter()
            .all(|s| labels.iter().any(|l| l == s)),
        "[RK-9408] Clicking Auto on the graph with branches a and b and tag v1 did not show the grouped reference picker"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn graph_filter_uses_translated_auto() {
    let (_f, mut h) = history(3);
    let module = "vs/workbench/contrib/scm/browser/scmHistoryViewPane";
    let pack = rscode_workspace::nls::NlsCatalog::from_contents(
        "pl",
        [(module, [("all", "Wszystkie"), ("auto", "Automatycznie")])],
    );
    h.app.set_nls_catalog(std::sync::Arc::new(pack));
    assert!(h.app.nls().contains(module, "auto"));
    h.settle();
    let header = capture(&mut h).auto_rect.unwrap();
    let filter = labels(&h, header);
    assert!(
        filter.iter().any(|s| s == "Automatycznie"),
        "[RK-9409] The graph reference filter did not display Automatycznie from the Polish history view language pack"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn graph_manual_paging_row() {
    // Feed a real 60-commit page while the repository still has five older commits.
    let (f, mut h) = history(65);
    h.app
        .apply_settings_jsonc(Some(r#"{"scm.graph.pageOnScroll":false}"#), None)
        .unwrap();
    assert_eq!(
        h.app
            .resolved_settings()
            .effective_value("scm.graph.pageOnScroll", None)
            .and_then(|v| v.as_bool()),
        Some(false)
    );
    let page = rscode_workspace::read_git_history(&f.0.join("repo"), 60).unwrap();
    assert_eq!(page.commits.len(), 60);
    h.app.scm_view_mut().set_history(page);
    h.settle();
    let g = capture(&mut h);
    h.move_to(center(g.commit_rows[1]));
    h.scroll_at(center(g.commit_rows[1]), 0., 2000.);
    h.settle();
    let shown = names(&h);
    assert!(shown.iter().any(|s| s == "Revision 6"));
    assert!(
        shown.iter().any(|s| s.starts_with("Load More")),
        "[RK-9410] The bottom of the 60-commit page lacked the manual Load More row with pageOnScroll disabled"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn graph_merge_and_join_ink() {
    use rscode_workspace::{GitHistorySnapshot, assign_swimlanes, parse_git_log_output};
    let (_f, mut h) = history(4);
    let mut commits=parse_git_log_output(b"aaaaaaa\x1fbbbbbbb ccccccc\x1fAna\x1f4\x1f\x1fM\x1ebbbbbbb\x1fddddddd\x1fAna\x1f3\x1f\x1fA\x1eccccccc\x1fddddddd\x1fAna\x1f2\x1f\x1fB\x1eddddddd\x1f\x1fAna\x1f1\x1f\x1fC",None);
    assert_eq!(commits.len(), 4);
    let max_lanes = assign_swimlanes(&mut commits);
    h.app.scm_view_mut().set_history(GitHistorySnapshot {
        commits,
        head_hash: None,
        max_lanes,
    });
    h.settle();
    let g = capture(&mut h);
    assert_eq!(g.commit_rows.len(), 4);
    assert!(
        ["M", "A", "B", "C"]
            .iter()
            .all(|name| names(&h).iter().any(|v| v == name))
    );
    let merge = g.commit_rows[0];
    let join = g.commit_rows[3];
    let sample = |r: Rect, x: f32, y: f32| pixel(&h, r.x + x, r.y + y);
    let colors = [
        sample(merge, 11., 11.),
        sample(merge, 11., 21.),
        sample(merge, 21., 21.),
        sample(join, 11., 0.),
        sample(join, 21., 0.),
        sample(join, 11., 11.),
    ];
    // At the merge bottom and join top the 11px and 22px lanes carry
    // the two branch strokes. Their antialiased colors must agree across rows.
    let [
        merge_core,
        bottom_main,
        bottom_branch,
        top_main,
        top_branch,
        join_core,
    ] = colors;
    let bg = h.app.colors.side_bar_bg.to_rgb_u32();
    assert_ne!(join_core, bg);
    assert!(
        bottom_main != bg
            && bottom_branch != bg
            && bottom_main != bottom_branch
            && bottom_main == top_main
            && bottom_branch == top_branch
            && merge_core == join_core,
        "[RK-9416] The M-A/B-C graph should carry both branches between merge and join and paint the primary color at both disc centers"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn scm_tree_shows_folder_before_nested_file() {
    let f = repo(&[("lib/sub/a.ts", ""), ("b.ts", "")]);
    let mut h = window(&f, Platform::MacOs);
    h.app.scm_view_mut().set_snapshot(GitScmSnapshot {
        branch: Some("main".into()),
        working_tree: ["lib/sub/a.ts", "b.ts"]
            .into_iter()
            .map(|name| ScmFileEntry {
                rel_path: name.into(),
                old_path: None,
                status: GitFileStatus::Modified,
                staged: false,
            })
            .collect(),
        ..Default::default()
    });
    shortcut(&mut h, "ctrl-shift-g");
    open_changes_menu(&mut h);
    let rect = rscode_workbench::vsc_ui::floating_menu::active_menu_rect().unwrap();
    let first = label(&h, rect, "View as Tree");
    h.click_at(center(first));
    h.settle();
    leave(&mut h);
    assert!(h.app.scm_view().view_as_tree);
    let file = label(&h, side(&h), "b.ts");
    let badge = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("M") && (e.center().1 - center(file).1).abs() < 3.)
        .unwrap()
        .rect();
    assert!(badge.x > file.right());
    let nested = label(&h, side(&h), "a.ts");
    assert!(nested.x > file.x);
    let folder = h.all(Role::Label).into_iter().any(|e| {
        let (x, y) = e.center();
        side(&h).contains(x, y)
            && y < nested.y
            && matches!(e.name(), Some("lib/sub" | "lib\\sub" | "lib"))
    });
    assert!(
        folder,
        "[RK-9417] SCM tree has no visible compressed lib/sub folder row above a.ts"
    );
}
fn open_changes_menu(h: &mut Desktop) {
    let (x, y) = row(h, &icon("refresh"));
    h.click_at((x + 24., y));
    h.settle();
}
#[test]
#[ignore = "explicit difference suite"]
fn scm_sort_menu_uses_view_translation() {
    use rscode_workbench::vsc_ui::floating_menu::{active_menu_rect, active_submenu_rect};
    let (_f, mut h) = history(2);
    let pack = rscode_workspace::nls::NlsCatalog::from_contents(
        "pl",
        [
            (
                "vs/workbench/contrib/scm/browser/scmViewPane",
                [("setTreeViewMode", "Drzewo zmian")],
            ),
            (
                "vs/workbench/contrib/scm/browser/scmHistoryViewPane",
                [("setTreeViewMode", "Drzewo historii")],
            ),
        ],
    );
    h.app.set_nls_catalog(std::sync::Arc::new(pack));
    h.settle();
    open_changes_menu(&mut h);
    let menu = active_menu_rect().unwrap();
    h.move_to(center(label(&h, menu, "View & Sort")));
    h.frame();
    delay(&mut h, 1700);
    let submenu = active_submenu_rect().unwrap();
    let shown = labels(&h, submenu);

    assert!(
        shown.iter().any(|n| n == "Drzewo zmian") && !shown.iter().any(|n| n == "Drzewo historii"),
        "[RK-9412] View & Sort should use Drzewo zmian from scmViewPane for View as Tree"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn graph_ref_change_while_scrolled() {
    let (f, mut h) = history(30);
    let g = capture(&mut h);
    let at = center(g.commit_rows[1]);
    h.move_to(at);
    h.scroll_at(at, 0., 80.);
    leave(&mut h);
    let revisions = |h: &Desktop| {
        names(h)
            .into_iter()
            .filter(|n| n.starts_with("Revision "))
            .collect::<Vec<_>>()
    };
    let first = revisions(&h);
    assert!(!first.contains(&"Revision 30".into()));
    git(
        &f.0.join("repo"),
        &[
            "-c",
            "user.name=Ana",
            "-c",
            "user.email=a@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-m",
            "Revision 31",
        ],
        "",
    );
    wait_for(&mut h, |a| {
        a.scm_view()
            .history()
            .is_some_and(|s| s.commits[0].subject == "Revision 31")
    });
    let background = revisions(&h);
    let outdated = names(&h).iter().any(|n| n.contains("Outdated"));
    let g = capture(&mut h);
    let refresh = g
        .toolbar_buttons
        .iter()
        .find(|(id, _)| id == "refresh")
        .unwrap()
        .1;
    h.click_at(center(refresh));
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(10));
        h.frame();
        if revisions(&h).first().is_some_and(|s| s == "Revision 31") {
            break;
        }
    }
    let refreshed = revisions(&h);
    assert!(
        first == background && outdated && refreshed.first().is_some_and(|s| s == "Revision 31"),
        "[RK-9413] A background ref update should leave the scrolled list marked Outdated until Refresh reveals the new tip"
    );
}
fn install(tmp: &Fixture, name: &str, contributes: serde_json::Value) {
    let dir = tmp
        .0
        .join("extensions")
        .join(format!("test.{name}"))
        .join("extension");
    fs::create_dir_all(&dir).unwrap();
    let manifest = serde_json::json!({"name":name,"publisher":"test","version":"1.0.0","engines":{"vscode":"*"},"contributes":contributes});
    fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
}
#[test]
#[ignore = "explicit difference suite"]
fn explorer_tree_visibility_conditions() {
    let f = repo(&[]);
    install(
        &f,
        "when",
        serde_json::json!({"views":{"explorer":[
        {"id":"test.state","name":"test.state","when":"workbenchState == empty"},
        {"id":"test.trusted","name":"test.trusted","when":"isWorkspaceTrusted"},
        {"id":"test.never","name":"test.never","when":"workbenchState == folder"}
        ]}}),
    );
    let mut h = desktop(app(&f, false, Platform::MacOs));
    h.app.refresh_installed_extensions();
    wait_for(&mut h, |a| a.extensions.installed.len() == 1);
    shortcut(&mut h, "cmd-shift-f");
    shortcut(&mut h, "cmd-shift-e");
    assert!(h.app.multi_root().roots().is_empty() && h.app.workspace_index.is_none());
    assert_eq!(
        h.app.extensions.installed[0].pkg.contributes.views["explorer"].len(),
        3
    );
    assert!(!h.app.extensions.installed[0].disabled);
    let shown = names(&h);
    let visible = shown
        .iter()
        .filter(|s| s.starts_with("test."))
        .collect::<Vec<_>>();
    assert!(
        visible == ["test.state", "test.trusted"],
        "[RK-9414] Expected state and trusted tree headers in the empty Explorer, got {visible:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_fallback_for_unknown_tree_container() {
    let f = repo(&[("a.txt", "")]);
    install(
        &f,
        "view-messages",
        serde_json::json!({
        "viewsContainers":{"activitybar":[{"id":"good","title":"Good","icon":"$(beaker)"}]},
        "views":{
        "good":[{"id":"test.one","name":"One"},{"id":"test.one","name":"Again"},{"id":"test.odd","name":"Odd","type":"grid"}],
        "missing":[{"id":"test.moved","name":"Moved"}],
        "explorer":[{"id":"outline","name":"Outline"}]
        }}),
    );
    install(
        &f,
        "view-messages-2",
        serde_json::json!({
        "views":{"explorer":[{"id":"test.one","name":"Elsewhere"},{"id":"test.seven","name":"Seven"}]}
        }),
    );
    let mut h = window(&f, Platform::MacOs);
    h.app.refresh_installed_extensions();
    wait_for(&mut h, |a| a.extensions.installed.len() == 2);
    assert!(h.app.extensions.installed.iter().all(|e| !e.disabled));
    shortcut(&mut h, "cmd-shift-f");
    shortcut(&mut h, "cmd-shift-e");
    let visible = names(&h)
        .into_iter()
        .filter(|n| matches!(n.as_str(), "Moved" | "Seven" | "Elsewhere" | "Again"))
        .collect::<Vec<_>>();
    assert!(
        visible == ["Moved", "Seven"],
        "[RK-9415] The fallback and surviving Explorer tree headers should be Moved and Seven, got {visible:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn search_preview_preserves_space_and_period() {
    let query = "find-this-repeated-token";
    let text = format!(
        "{query} pixel check.XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX\n{query} pixel check.…\n{query} pixel …\n"
    );
    let f = repo(&[("a.txt", &text)]);
    let mut h = window(&f, Platform::MacOs);
    h.app.side_bar_width = 520.;
    shortcut(&mut h, "cmd-shift-f");
    h.type_text(query);
    h.settle();
    wait_for(&mut h, |a| {
        !a.search_view.is_searching() && a.search_view.results.total_matches() == 3
    });
    leave(&mut h);
    let mut fonts = cpui_test::fonts();
    WorkbenchApp::configure_fonts(&mut fonts);
    let system = cpui::FontSystem::new(&fonts).unwrap();
    let font = rscode_workbench::vsc_ui::active_system_font();
    for s in [" pixel check.…", " pixel …"] {
        // Compare the narrowed long row to a literal, untruncated line in
        // the same Search result. Only the width of the pane changes.
        let reference = label(&h, side(&h), s);
        let reference_width = system.measure(font, s);
        let expected = reference_width.ceil() as usize;
        let crop = |h: &Desktop, r: Rect| {
            let mut v = Vec::new();
            for y in 0..r.h as usize {
                for x in 0..expected {
                    v.push(pixel(h, r.x + x as f32, r.y + y as f32));
                }
            }
            v
        };
        let sample = crop(&h, reference);
        h.app.side_bar_width -= (reference.w - reference_width.ceil()) - 1.;
        h.settle();
        let after = label(
            &h,
            side(&h),
            " pixel check.XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX",
        );
        assert!(after.w >= expected as f32 && after.w < expected as f32 + 2.);
        let got = crop(&h, after);
        assert!(sample.iter().any(|v| *v != sample[0]));
        assert!(
            got == sample,
            "[RK-9418] The truncated Search preview failed to preserve the last character before the ellipsis for {s:?}"
        );
        h.app.side_bar_width = 520.;
        h.settle();
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_menu_rename_keeps_selection() {
    let f = repo(&[("a.txt", "hello")]);
    let mut h = window(&f, Platform::MacOs);
    h.secondary_click_at(row(&h, "a.txt"));
    h.settle();
    let rect = rscode_workbench::vsc_ui::floating_menu::active_menu_rect().unwrap();
    let act = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            rect.contains(e.center().0, e.center().1)
                && e.name().is_some_and(|n| n.starts_with("Rename"))
        })
        .unwrap()
        .center();
    h.click_at(act);
    h.settle();
    assert_eq!(h.focused().unwrap().node.value(), Some("a.txt"));
    for active in [false, true] {
        h.ctx.set_window_focused(active);
        h.frame();
        h.settle();
    }
    shortcut(&mut h, "cmd-a");
    h.type_text("c.txt");
    key(&mut h, Key::Enter);
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(10));
        h.frame();
        if short(&h).contains(&"c.txt".into()) {
            break;
        }
    }
    h.settle();
    leave(&mut h);
    let rows = short(&h);
    assert_eq!(rows, ["sub", "c.txt"]);
    assert!(
        background(&h, "c.txt") != background(&h, "sub"),
        "[RK-9419] The renamed c.txt row lost its selection highlight after window reactivation and Enter"
    );
}
