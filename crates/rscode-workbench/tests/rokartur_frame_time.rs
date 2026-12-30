//! Release-only port of workbench/scroll_frame_time.rs (rokartur/rscode edb1012d).
//! cpui-test draws CPU frames. Timing is local to this renderer and machine.
#![cfg(not(debug_assertions))]
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui_test::Role;
use lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString, Position, Range};
use rscode_workbench::{PanelTab, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::{fmt::Write, fs, path::Path, time::Instant};
use support::{Desktop, Fixture, center, desktop, fixture, wait_for};

const FRAMES: usize = 600;

fn stats(times: &mut [f64; FRAMES]) -> [f64; 4] {
    times.sort_by(f64::total_cmp);
    [
        times[FRAMES / 2],
        times[FRAMES * 95 / 100],
        times[FRAMES * 99 / 100],
        times[FRAMES - 1],
    ]
}
fn passes([median, p95, p99, _]: [f64; 4]) -> bool {
    median < 8. && p95 < 8. && p99 < 8.
}

fn setup(folders: usize, per_folder: usize, thai: bool) -> (Fixture, Desktop) {
    let tmp = fixture();
    let ws = tmp.0.join("folder");
    fs::create_dir(&ws).unwrap();
    for i in 0..800 {
        fs::write(ws.join(format!("file{i:03}.ts")), "").unwrap();
    }
    let dirs: Vec<_> = (0..folders).map(|i| format!("dir{i:02}")).collect();
    for dir in &dirs {
        let path = ws.join(dir);
        fs::create_dir(&path).unwrap();
        for j in 0..per_folder {
            fs::write(path.join(format!("file{j:02}.ts")), "").unwrap();
        }
    }
    let mut body = String::new();
    for i in 0..20000 {
        writeln!(
            body,
            "export function f{i}(value: number): string {{ return `\u{24}{{value + {i}}}`; }}"
        )
        .unwrap();
    }
    fs::write(ws.join("large.ts"), body).unwrap();
    if thai {
        let mut body = String::new();
        for i in 0..20000 {
            writeln!(
                body,
                "export function f{i}(): string {{ return \"ที่นี่มีน้ำใสๆ {i}\"; }}"
            )
            .unwrap();
        }
        fs::write(ws.join("large_thai.ts"), body).unwrap();
    }
    let mut app = WorkbenchApp::with_options(
        vec![ws],
        Platform::MacOs,
        Some(tmp.0.join("settings.json")),
        Some(tmp.0.join("session.jsonc")),
        false,
    );
    app.apply_settings_jsonc(
        Some(r#"{"workbench.colorTheme":"Dark Modern","terminal.integrated.scrollback":10000}"#),
        None,
    )
    .unwrap();
    let mut h = desktop(app);
    h.resize(1440., 900.);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() >= 801 + folders * per_folder + usize::from(thai))
    });
    if folders > 0 {
        let index = h.app.workspace_index.as_mut().unwrap();
        index.set_expanded_paths(dirs.into_iter().map(Into::into).collect());
        assert_eq!(index.expanded_paths().len(), folders);
    }
    h.settle();
    (tmp, h)
}

fn scroll(h: &mut Desktop, at: (f32, f32)) -> [f64; 4] {
    h.frame();
    let mut times = std::array::from_fn(|_| {
        let start = Instant::now();
        h.scroll_at(at, 0., 30.);
        start.elapsed().as_secs_f64() * 1000.
    });
    stats(&mut times)
}
fn verify(id: &str, stats: [f64; 4], moved: f32, min: f32) {
    println!(
        "frame-time frames={FRAMES} moved={moved:.1} min={min} median/p95/p99/max(ms)={stats:.3?}"
    );
    assert!(
        moved > min,
        "[{id}] scroll moved {moved}, expected more than {min}"
    );
    assert!(
        passes(stats),
        "[{id}] scroll frame time above original 8ms budget"
    );
}
fn explorer(folders: usize, per_folder: usize, min: f32) {
    let (_tmp, mut h) = setup(folders, per_folder, false);
    let rect = h.app.last_layout.side_bar_rect.unwrap();
    let before = h.app.explorer_panes.ux.scroll_y;
    let stats = scroll(&mut h, center(rect));
    verify(
        "Explorer",
        stats,
        h.app.explorer_panes.ux.scroll_y - before,
        min,
    );
}

#[test]
fn explorer_scroll_frame_time() {
    explorer(0, 0, 5000.);
}
#[test]
fn expanded_explorer_scroll_frame_time() {
    explorer(80, 150, 15000.);
}

fn editor(folders: usize, per_folder: usize, thai: bool) {
    let (_tmp, mut h) = setup(folders, per_folder, thai);
    let file = if thai { "large_thai.ts" } else { "large.ts" };
    assert!(h.app.open_file(Path::new(file), true));
    h.settle();
    assert!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .len_lines()
            >= 20000
    );
    if !thai {
        wait_for(&mut h, |a| {
            a.active_buffer_entry().is_some_and(|e| {
                e.syntax.language == rscode_syntax::LanguageId::TypeScript
                    && e.syntax
                        .line_highlights
                        .first()
                        .is_some_and(|v| !v.is_empty())
            })
        });
    }
    let before = h.app.active_tab_view().unwrap().scroll_y;
    let stats = scroll(&mut h, (900., 500.));
    verify(
        "Editor",
        stats,
        h.app.active_tab_view().unwrap().scroll_y - before,
        5000.,
    );
}
#[test]
fn editor_scroll_frame_time() {
    editor(0, 0, false);
}
#[test]
fn non_ascii_editor_scroll_frame_time() {
    editor(0, 0, true);
}
#[test]
fn editor_beside_expanded_explorer_scroll_frame_time() {
    editor(40, 40, false);
}

#[test]
#[ignore = "explicit difference suite"]
fn problems_scroll_frame_time() {
    let (tmp, mut h) = setup(0, 0, false);
    let ws = tmp.0.join("folder");
    assert!(h.app.open_file(Path::new("large.ts"), true));
    let diagnostics = (0..3000)
        .map(|i| Diagnostic {
            range: Range::new(Position::new(i, 0), Position::new(i, 6)),
            code: Some(NumberOrString::String("2304".into())),
            message: format!("Cannot find name 'f{}'.", i + 1),
            source: Some("ts".into()),
            severity: Some(DiagnosticSeverity::ERROR),
            ..Default::default()
        })
        .collect();
    h.app
        .diagnostics_mut_for_test()
        .set_diagnostics(ws.join("large.ts"), Some(&ws), diagnostics);
    h.app.execute_command(CommandId::VIEW_PROBLEMS);
    h.settle();
    assert_eq!(h.app.panel_tab, PanelTab::Problems);
    let rect = h.app.last_layout.panel_rect.unwrap();
    let first = |h: &Desktop| {
        h.all(Role::Label)
            .into_iter()
            .filter(|el| rect.contains(el.center().0, el.center().1))
            .filter_map(|el| {
                let n = el
                    .name()?
                    .strip_prefix("Cannot find name 'f")?
                    .split('\'')
                    .next()?
                    .parse::<u32>()
                    .ok()?;
                Some((n, el.rect().y))
            })
            .min_by_key(|(n, _)| *n)
            .unwrap()
    };
    let (n, y) = first(&h);
    let stats = scroll(&mut h, center(rect));
    let (last, end_y) = first(&h);
    verify(
        "RK-4702",
        stats,
        (last as f32 - n as f32) * rscode_workbench::vsc_ui::EXPLORER_TREE_ROW_HEIGHT + y - end_y,
        5000.,
    );
}

fn settings_scroll(query: &str) {
    let (_tmp, mut h) = setup(0, 0, false);
    h.app.execute_command(CommandId::OPEN_SETTINGS);
    h.settle();
    assert!(h.app.settings_editor.modal_open);
    if !query.is_empty() {
        h.type_text(query);
        h.advance(std::time::Duration::from_millis(500));
        h.frame();
        h.settle();
    }
    assert_eq!(h.app.settings_editor.query, query);
    let at = (900., 500.);
    // Accessibility labels can include rows clipped by the header or the table of contents.
    let list = rscode_workbench::vsc_ui::scroll_area::observe_scroll_viewport(at, || {
        h.frame();
    })
    .expect("scroll input must hit the settings list");
    let first = |h: &Desktop| {
        let rows = &h.app.settings_editor.rows;
        h.all(Role::Label)
            .into_iter()
            .filter(|el| list.contains(el.center().0, el.center().1))
            .filter_map(|el| {
                let name = el.name()?;
                let index = rows.iter().position(|row| row.title == name)?;
                (!rows[index + 1..].iter().any(|row| row.title == name)).then_some(index)
            })
            .min()
            .expect("visible setting with unambiguous title")
    };
    let before = first(&h);
    let stats = scroll(&mut h, at);
    let delta = first(&h) as f32 - before as f32;
    verify(
        if query.is_empty() {
            "RK-4703"
        } else {
            "RK-4704"
        },
        stats,
        delta,
        100.,
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn settings_scroll_frame_time() {
    settings_scroll("");
}
#[test]
#[ignore = "explicit difference suite"]
fn settings_search_scroll_frame_time() {
    settings_scroll("editor");
}

fn changes(h: &mut Desktop, total: usize, secondary: bool) -> cpui::Rect {
    use rscode_workbench::{ViewContainerId, ViewSlot};
    use rscode_workspace::{GitFileStatus, GitScmSnapshot, ScmFileEntry};
    let working_tree = (1..=total)
        .map(|i| ScmFileEntry {
            rel_path: format!("change{i:04}.ts").into(),
            old_path: None,
            status: GitFileStatus::Modified,
            staged: false,
        })
        .collect();
    h.app.scm_view_mut().set_snapshot(GitScmSnapshot {
        branch: Some("main".into()),
        working_tree,
        ..Default::default()
    });
    if secondary {
        h.app
            .move_view_to_slot(ViewContainerId::SourceControl, ViewSlot::SecondarySideBar);
        h.settle();
        h.app.last_layout.secondary_side_bar_rect.unwrap()
    } else {
        support::shortcut(h, "ctrl-shift-g");
        assert_eq!(
            h.app.activity_view,
            rscode_workbench::ActivityView::SourceControl
        );
        h.app.last_layout.side_bar_rect.unwrap()
    }
}
fn scroll_changes(id: &str, h: &mut Desktop, rect: cpui::Rect) {
    let first = |h: &Desktop| {
        h.all(Role::Label)
            .into_iter()
            .filter(|el| rect.contains(el.center().0, el.center().1))
            .filter_map(|el| {
                let n = el
                    .name()?
                    .strip_prefix("change")?
                    .strip_suffix(".ts")?
                    .parse::<u32>()
                    .ok()?;
                Some((n, el.center()))
            })
            .min_by_key(|(n, _)| *n)
            .unwrap()
    };
    let (n, at) = first(h);
    let stats = scroll(h, at);
    let (last, end) = first(h);
    verify(
        id,
        stats,
        (last as f32 - n as f32) * rscode_workbench::vsc_ui::EXPLORER_TREE_ROW_HEIGHT + at.1
            - end.1,
        5000.,
    );
}

#[test]
fn scm_scroll_frame_time() {
    let (_tmp, mut h) = setup(0, 0, false);
    let rect = changes(&mut h, 750, false);
    scroll_changes("SCM", &mut h, rect);
}

#[test]
fn explorer_beside_scm_scroll_frame_time() {
    let (_tmp, mut h) = setup(0, 0, false);
    let changes = changes(&mut h, 750, true);
    support::label(&h, changes, "change0001.ts");
    let rect = h.app.last_layout.side_bar_rect.unwrap();
    let before = h.app.explorer_panes.ux.scroll_y;
    let stats = scroll(&mut h, center(rect));
    verify(
        "Explorer with SCM",
        stats,
        h.app.explorer_panes.ux.scroll_y - before,
        5000.,
    );
}
fn wrapped() -> (Fixture, Desktop, cpui::Rect) {
    let (tmp, mut h) = setup(0, 0, false);
    let paragraph =
        "Zażółć gęślą jaźń, a potem sprawdź `cargo test` w katalogu projektu. ".repeat(6);
    fs::write(
        tmp.0.join("folder/notes.md"),
        format!("## Punkt wyjścia\n\n{paragraph}\n\n").repeat(1000),
    )
    .unwrap();
    h.app.apply_settings_jsonc(Some(r#"{"editor.wordWrap":"on","scm.repositories.explorer":true,"scm.defaultViewMode":"tree"}"#),None).unwrap();
    assert!(h.app.open_file(Path::new("notes.md"), true));
    let rect = changes(&mut h, 4500, true);
    support::label(&h, rect, "change0001.ts");
    (tmp, h, rect)
}
#[test]
#[ignore = "explicit difference suite"]
fn wrapped_editor_beside_changes_scroll_frame_time() {
    let (_tmp, mut h, _) = wrapped();
    let before = h.app.active_tab_view().unwrap().scroll_y;
    let stats = scroll(&mut h, (600., 500.));
    verify(
        "RK-4701",
        stats,
        h.app.active_tab_view().unwrap().scroll_y - before,
        5000.,
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn changes_beside_wrapped_editor_scroll_frame_time() {
    let (_tmp, mut h, rect) = wrapped();
    scroll_changes("RK-4700", &mut h, rect);
}
