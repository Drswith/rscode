//! Problems, panel and status interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::Rect;
use cpui_test::Role;
use lsp_types::{
    Diagnostic, DiagnosticRelatedInformation, DiagnosticSeverity as S, Location, Position, Range,
};
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::{ViewContainerId as View, ViewSlot, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::{fs, path::Path, sync::Arc};
use support::{Desktop, Fixture, center, desktop, fixture, icon, label, wait_for};

struct Offline;
impl HttpTransport for Offline {
    fn get_bytes(&self, _: &str) -> Result<Vec<u8>, VsixError> {
        Ok(br#"{"extensions":[],"totalSize":0}"#.to_vec())
    }
}

fn project() -> (Fixture, Desktop) {
    let root = fixture();
    let ws = root.0.join("ws");
    fs::create_dir(&ws).unwrap();
    for file in ["a.ts", "b.ts", "c.ts"] {
        fs::write(ws.join(file), ["let value = 1;"; 20].join("\n")).unwrap();
    }
    let mut app = WorkbenchApp::with_options(
        vec![ws],
        Platform::MacOs,
        Some(root.0.join("settings.json")),
        Some(root.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(root.0.join("History"));
    app.set_extensions_dir(root.0.join("extensions"));
    app.set_extensions_transport(Arc::new(Offline));
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 3)
    });
    h.resize(1320, 900);
    h.settle();
    (root, h)
}

fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.frame();
    h.settle();
}

fn marker(s: S, line: u32, msg: &str) -> Diagnostic {
    Diagnostic {
        range: Range::new(Position::new(line - 1, 0), Position::new(line - 1, 1)),
        message: msg.into(),
        severity: Some(s),
        ..Default::default()
    }
}

fn publish(root: &Fixture, h: &mut Desktop, file: &str, items: Vec<Diagnostic>) {
    let dir = root.0.join("ws");
    h.app
        .diagnostics_mut_for_test()
        .set_diagnostics(dir.join(file), Some(&dir), items);
    h.frame();
    h.settle();
}

fn panel(h: &Desktop) -> Rect {
    h.app.last_layout.panel_rect.unwrap()
}

fn labels(h: &Desktop, area: Rect) -> Vec<(String, Rect)> {
    let mut fields: Vec<_> = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| Some((e.name()?.to_owned(), e.rect())))
        .collect();
    fields.sort_by(|(_, a), (_, b)| {
        center(*a)
            .1
            .total_cmp(&center(*b).1)
            .then(a.x.total_cmp(&b.x))
    });
    fields
}

fn filter(h: &Desktop) -> cpui_test::Element {
    let area = panel(h);
    h.all(Role::TextInput)
        .into_iter()
        .find(|e| area.contains(e.center().0, e.center().1) && e.center().1 < area.y + 34.)
        .unwrap()
}

fn type_filter(h: &mut Desktop, query: &str) {
    h.click_at(filter(h).center());
    h.settle();
    h.type_text(query);
    h.settle();
    assert_eq!(filter(h).node.value(), Some(query));
}

fn table() -> (Fixture, Desktop) {
    let (root, mut h) = project();
    let problem = |sev, line, msg| Diagnostic {
        source: Some("ts".into()),
        ..marker(sev, line, msg)
    };
    publish(
        &root,
        &mut h,
        "b.ts",
        vec![
            problem(S::WARNING, 1, "unused"),
            problem(S::ERROR, 4, "missing"),
        ],
    );
    publish(
        &root,
        &mut h,
        "a.ts",
        vec![
            problem(S::ERROR, 9, "missing"),
            problem(S::ERROR, 2, "missing"),
        ],
    );
    run(&mut h, CommandId::VIEW_PROBLEMS);
    h.click_at(center(label(&h, panel(&h), &icon("list-flat"))));
    h.settle();
    label(&h, panel(&h), &icon("list-tree"));
    (root, h)
}

// Read rendered positions in vertical order. The table puts its filename on
// the same baseline, the tree keeps a separate heading above each group.
fn positions(h: &Desktop) -> Vec<String> {
    let fields = labels(h, panel(h));
    let mut file = "";
    let mut positions = vec![];
    for (text, r) in &fields {
        if text.ends_with(".ts") {
            file = text;
        }
        if text.starts_with('[') && text.ends_with(", 1]") {
            let name = fields
                .iter()
                .find(|(s, a)| s.ends_with(".ts") && (center(*a).1 - center(*r).1).abs() < 1.)
                .map_or(file, |(s, _)| s.as_str());
            positions.push(format!("{name}{text}"));
        }
    }
    positions
}

#[test]
fn problems_table_orders_visible_rows_and_matches_text_or_file() {
    let (_root, mut h) = table();
    assert_eq!(
        positions(&h),
        ["a.ts[2, 1]", "a.ts[9, 1]", "b.ts[4, 1]", "b.ts[1, 1]"]
    );
    type_filter(&mut h, "unused");
    assert_eq!(positions(&h), ["b.ts[1, 1]"]);
    support::shortcut(&mut h, "cmd-a");
    h.type_text("a.ts");
    h.settle();
    assert_eq!(filter(&h).node.value(), Some("a.ts"));
    assert_eq!(positions(&h), ["a.ts[2, 1]", "a.ts[9, 1]"]);
}

#[test]
#[ignore = "explicit difference suite"]
fn problems_table_excludes_matching_messages() {
    let (_root, mut h) = table();
    assert_eq!(positions(&h).len(), 4);
    type_filter(&mut h, "!missing");
    assert!(
        positions(&h) == ["b.ts[1, 1]"],
        "[RK-9300] Typing !missing in the Problems table should leave only the unused warning at b.ts line 1"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn problems_tree_sorts_files_by_their_worst_marker() {
    let (root, mut h) = project();
    publish(&root, &mut h, "b.ts", vec![marker(S::WARNING, 3, "m")]);
    publish(
        &root,
        &mut h,
        "a.ts",
        vec![
            marker(S::WARNING, 9, "m"),
            marker(S::ERROR, 7, "m"),
            marker(S::WARNING, 2, "m"),
        ],
    );
    publish(&root, &mut h, "c.ts", vec![marker(S::ERROR, 5, "m")]);
    run(&mut h, CommandId::VIEW_PROBLEMS);
    let rows = positions(&h);
    let fields = labels(&h, panel(&h));
    for (line, severity) in [
        (7, "error"),
        (2, "warning"),
        (9, "warning"),
        (5, "error"),
        (3, "warning"),
    ] {
        let r = label(&h, panel(&h), &format!("[{line}, 1]"));
        let badge = icon(severity);
        assert!(
            fields
                .iter()
                .any(|(name, a)| name == &badge && (center(*a).1 - center(r).1).abs() < 1.)
        );
    }
    assert_eq!(rows.len(), 5);
    assert!(
        rows == [
            "a.ts[7, 1]",
            "a.ts[2, 1]",
            "a.ts[9, 1]",
            "c.ts[5, 1]",
            "b.ts[3, 1]"
        ],
        "[RK-9301] The Problems tree should place both files with errors before the warning-only b.ts and order children by severity then line"
    );
}

fn related() -> (Fixture, Desktop) {
    let (root, mut h) = project();
    let info = DiagnosticRelatedInformation {
        location: Location::new(
            "file:///w/other.ts".parse().unwrap(),
            Range::new(Position::new(3, 1), Position::new(3, 4)),
        ),
        message: "declared here".into(),
    };
    let mut m = marker(S::ERROR, 1, "m");
    m.related_information = Some(vec![info]);
    publish(&root, &mut h, "a.ts", vec![m]);
    publish(&root, &mut h, "b.ts", vec![marker(S::WARNING, 3, "m")]);
    run(&mut h, CommandId::VIEW_PROBLEMS);
    assert_eq!(positions(&h), ["a.ts[1, 1]", "b.ts[3, 1]"]);
    (root, h)
}

#[test]
fn problems_tree_filter_matches_the_resource_filename() {
    let (_root, mut h) = related();
    type_filter(&mut h, "b.ts");
    assert_eq!(positions(&h), ["b.ts[3, 1]"]);
    label(&h, panel(&h), "m");
}

#[test]
#[ignore = "explicit difference suite"]
fn problems_tree_preserves_the_parent_of_a_matching_location() {
    let (_root, mut h) = related();
    type_filter(&mut h, "declared");
    assert!(
        positions(&h) == ["a.ts[1, 1]"]
            && labels(&h, panel(&h))
                .iter()
                .any(|(s, _)| s == "declared here"),
        "[RK-9302] Filtering for declared should retain the a.ts problem with its matching declared here location"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn problems_tree_negated_glob_excludes_one_file() {
    let (_root, mut h) = related();
    type_filter(&mut h, "!**/a.ts");
    assert!(
        positions(&h) == ["b.ts[3, 1]"],
        "[RK-9303] The negated Problems glob !**/a.ts should keep the warning from b.ts and hide a.ts"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn problems_focused_filter_uses_the_free_title_space() {
    let mut h = support::sample();
    run(&mut h, CommandId::VIEW_PROBLEMS);
    let diff = 710. - panel(&h).w;
    h.app.side_bar_width -= diff;
    h.frame();
    h.settle();
    assert_eq!(panel(&h).w, 710.);
    let before = h.snapshot().pixels.to_vec();
    type_filter(&mut h, "x");
    h.key(cpui::Key::Backspace);
    h.settle();
    let after = h.snapshot();
    let r = filter(&h).rect();
    let w = after.width as usize;
    // Compare the middle scan line before and after focusing the empty
    // control. AccessKit reports only the editable area inside the border.
    let y = center(r).1 as usize;
    let xs = ((r.x as usize - 12)..(r.right() as usize + 12))
        .filter(|&x| before[y * w + x] != after.pixels[y * w + x])
        .collect::<Vec<_>>();
    let left = *xs.first().unwrap();
    let right = *xs.last().unwrap() + 1;
    assert!(left <= r.x as usize && right >= r.right() as usize);
    assert!(
        right - left == 255,
        "[RK-9304] The focused Problems filter should grow to 255 pixels in the 710 pixel title"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn panel_moved_extensions_tab_keeps_its_install_count() {
    let (root, mut h) = project();
    let dir = root.0.join("extensions/pub.a/extension");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("package.json"),
        r#"{"publisher":"pub","name":"a","displayName":"A local extension","version":"1.0.0"}"#,
    )
    .unwrap();
    h.app.refresh_installed_extensions();
    wait_for(&mut h, |a| a.extensions.installed.len() == 1);
    h.app.move_view_to_slot(View::Extensions, ViewSlot::Panel);
    h.settle();
    let area = panel(&h);
    let fields = labels(&h, area);
    label(&h, area, "A local extension");
    label(&h, area, "Installed");
    assert!(
        fields
            .iter()
            .any(|(name, r)| name == "1" && r.y > area.y + 32.)
    );
    let in_title = |s: &str| {
        fields
            .iter()
            .any(|(name, r)| name == s && r.y < area.y + 32.)
    };
    let separate = fields.iter().any(|(name, r)| {
        name == "Extensions"
            && r.y < area.y + 32.
            && fields.iter().any(|(num, p)| {
                num == "1"
                    && (center(*r).1 - center(*p).1).abs() < 1.
                    && p.x >= r.right()
                    && p.x < r.right() + 24.
            })
    });
    assert!(
        in_title("Extensions (1)") || separate,
        "[RK-9305] Moving the Extensions view to the panel should preserve a one-extension badge on its tab"
    );
}

fn active(h: &Desktop) -> &rscode_workbench::EditorTab {
    h.app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
}

fn open(h: &mut Desktop, file: &str) {
    assert!(h.app.open_file(Path::new(file), false));
    h.settle();
    assert_eq!(active(h).title, file);
}

fn range(line: u32, start: u32, end: u32) -> Range {
    Range::new(
        Position::new(line - 1, start - 1),
        Position::new(line - 1, end - 1),
    )
}

// Establish the rendered diagnostics first, then return input to the editor.
// The four chords follow edb1012d keybindings/default-macos.json:162-165.
fn focus_markers(h: &mut Desktop, msg: &str, n: usize, column: u32) {
    run(h, CommandId::VIEW_PROBLEMS);
    assert_eq!(
        labels(h, panel(h)).iter().filter(|(s, _)| s == msg).count(),
        n
    );
    run(h, CommandId::TOGGLE_PANEL);
    assert!(h.app.last_layout.panel_rect.is_none());
    h.click_at(center(h.app.last_layout.editor_content_rect));
    h.settle();
    assert!(
        h.app
            .when_context()
            .contains(rscode_workspace::WhenContext::EDITOR_FOCUS)
    );
    h.app.goto_line_in_active_tab(1, Some(column));
    h.settle();
}

#[test]
#[ignore = "explicit difference suite"]
fn marker_back_at_the_end_of_a_word_selects_its_empty_marker() {
    let (root, mut h) = project();
    open(&mut h, "a.ts");
    publish(
        &root,
        &mut h,
        "a.ts",
        vec![Diagnostic {
            range: range(1, 6, 6),
            ..marker(S::ERROR, 1, "empty marker")
        }],
    );
    focus_markers(&mut h, "empty marker", 1, 10);
    h.settle();
    assert_eq!(active(&h).cursor_col, 10);
    support::shortcut(&mut h, "shift-alt-f8");
    let sel = h
        .app
        .active_buffer_entry()
        .unwrap()
        .buffer
        .selections()
        .primary();
    assert!(
        sel.head == 5 && sel.anchor == 5 && active(&h).cursor_col == 6,
        "[RK-9306] Previous Problem from the end of value should select the empty diagnostic at column 6"
    );
}

fn three_files(by_position: bool) -> (Fixture, Desktop) {
    let (root, mut h) = project();
    if by_position {
        h.app
            .apply_settings_jsonc(Some(r#"{"problems.sortOrder":"position"}"#), None)
            .unwrap();
    }
    open(&mut h, if by_position { "b.ts" } else { "a.ts" });
    publish(
        &root,
        &mut h,
        "a.ts",
        vec![
            Diagnostic {
                range: range(1, 1, 4),
                ..marker(S::INFORMATION, 1, "information")
            },
            Diagnostic {
                range: range(5, 1, 4),
                ..marker(S::ERROR, 5, "error")
            },
        ],
    );
    publish(
        &root,
        &mut h,
        "c.ts",
        vec![marker(S::ERROR, 1, "next error")],
    );
    (root, h)
}

#[test]
#[ignore = "explicit difference suite"]
fn marker_next_in_files_groups_by_resource_then_severity() {
    let (_root, mut h) = three_files(false);
    focus_markers(&mut h, "information", 1, 1);
    assert_eq!(active(&h).title, "a.ts");
    let sequence = [(); 3].map(|_| {
        support::shortcut(&mut h, "f8");
        let tab = active(&h);
        (tab.title.clone(), tab.cursor_line)
    });
    assert!(
        sequence == [("a.ts".into(), 5), ("a.ts".into(), 1), ("c.ts".into(), 1)],
        "[RK-9314] With default severity order F8 should visit the error and information in a.ts before the error in c.ts"
    );
}

fn other_file(forward: bool) -> (Fixture, Desktop) {
    let (root, mut h) = three_files(true);
    assert_eq!(active(&h).title, "b.ts");
    focus_markers(&mut h, if forward { "next error" } else { "error" }, 1, 1);
    support::shortcut(&mut h, if forward { "f8" } else { "shift-f8" });
    (root, h)
}

#[test]
#[ignore = "explicit difference suite"]
fn marker_next_in_files_visits_the_next_resource() {
    let (_root, h) = other_file(true);
    let tab = active(&h);
    assert!(
        tab.title == "c.ts" && tab.cursor_line == 1,
        "[RK-9307] Next Problem in Files from b.ts should open the error in c.ts at line 1"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn marker_previous_in_files_uses_the_last_position_in_the_previous_resource() {
    let (_root, h) = other_file(false);
    let tab = active(&h);
    assert!(
        tab.title == "a.ts" && tab.cursor_line == 5,
        "[RK-9308] Previous Problem in Files with position ordering should open the error on line 5 of a.ts from b.ts"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn marker_polish_counts_keep_the_original_message() {
    let module = "vs/editor/contrib/gotoError/browser/gotoErrorWidget";
    let mut observed = vec![];
    for n in [1, 3] {
        let (root, mut h) = project();
        let catalog = rscode_workspace::nls::NlsCatalog::from_contents(
            "pl",
            [(
                module,
                [
                    ("change", "{0} z {1} problemu"),
                    ("problems", "Z {1} problemów wybrano {0}"),
                    ("Error", "Błąd"),
                    ("marker aria", "{2} {0}: {1}"),
                ],
            )],
        );
        h.app.set_nls_catalog(catalog.into());
        open(&mut h, "a.ts");
        let diagnostics = (1..=n)
            .map(|line| Diagnostic {
                range: range(line, 2, 3),
                ..marker(S::ERROR, line, "Error")
            })
            .collect();
        publish(&root, &mut h, "a.ts", diagnostics);
        focus_markers(&mut h, "Error", n as usize, 1);
        support::shortcut(&mut h, "alt-f8");
        let fields = labels(&h, h.app.last_layout.editor_rect);
        let contains = |value: &str| fields.iter().any(|(s, _)| s.contains(value));
        observed.push(
            contains("Error")
                && contains(if n == 1 {
                    "1 z 1 problemu"
                } else {
                    "Z 3 problemów wybrano 1"
                }),
        );
    }
    assert!(
        observed == [true, true],
        "[RK-9309] The marker widget should localize both Polish problem counts while preserving the diagnostic message Error"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn output_runtime_arguments_open_the_configured_file_pinned() {
    let (root, mut h) = project();
    let home = root.0.join("home");
    fs::create_dir(&home).unwrap();
    let path = home.join("argv.json");
    h.app.set_argv_path(Some(path.clone()));
    assert_eq!(h.app.argv_path(), Some(path.as_path()));
    open(&mut h, "a.ts");
    run(&mut h, CommandId::SHOW_COMMANDS);
    h.type_text("Configure Runtime Arguments");
    h.settle();
    assert!(h.all(Role::TextInput).into_iter().any(|e| {
        e.node
            .value()
            .is_some_and(|s| s.contains("Configure Runtime Arguments"))
    }));
    assert!(h.find(Role::Label, "Configure Runtime Arguments").is_some());
    h.key(cpui::Key::Enter);
    h.settle();
    assert!(!h.app.quick_input_open);
    let pinned = active(&h).title == "argv.json" && !active(&h).is_preview;
    let matches = h.app.active_buffer_entry().and_then(|e| e.buffer.path()) == Some(path.as_path());
    assert!(
        pinned && matches && h.find(Role::Label, "argv.json").is_some(),
        "[RK-9310] Running Configure Runtime Arguments in the command palette should open the configured argv.json in a pinned tab"
    );
}

#[test]
fn output_more_actions_offer_log_export_and_import() {
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    let (_root, mut h) = project();
    run(&mut h, CommandId("workbench.action.output.toggleOutput"));
    let area = panel(&h);
    label(&h, area, "Output");
    let clear = label(&h, area, &icon("clear-all"));
    // The upstream Output menu is unconditional (output_actions.rs:230).
    // This case only covers the visible menu, independently of logger RPC.
    let buttons = labels(&h, area);
    let more = icon("ellipsis");
    let pos = buttons
        .into_iter()
        .find(|(name, r)| name == &more && r.x > clear.x && r.y < area.y + 32.)
        .map(|(_, r)| r);
    if let Some(r) = pos {
        h.click_at(center(r));
        h.settle();
    }
    let titles: Vec<_> = active_menu_entries()
        .into_iter()
        .map(|e| match e {
            VscMenuEntry::Item { label, .. } => label,
            _ => "---".to_owned(),
        })
        .collect();
    assert!(
        pos.is_some()
            && titles
                == [
                    "Open Output in Editor",
                    "Open Output in New Window",
                    "---",
                    "Save Output As...",
                    "Export Logs...",
                    "---",
                    "Add Compound Log...",
                    "Import Log..."
                ],
        "[RK-9311] The Output title should offer More Actions with Save Output As, Export Logs, Add Compound Log and Import Log"
    );
}

fn status(h: &Desktop, name: &str) -> Option<Rect> {
    let glyph = icon(name);
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    labels(h, bar)
        .into_iter()
        .find(|(s, _)| s == &glyph)
        .map(|(_, r)| r)
}

#[test]
#[ignore = "explicit difference suite"]
fn language_status_diff_tracks_the_modified_documents_limit() {
    let (root, mut h) = project();
    let path = root.0.join("ws/b.ts");
    open(&mut h, "b.ts");
    h.app
        .open_local_history_diff_tab(&path, "original", "Before", b"before\n", None, None)
        .unwrap();
    h.settle();
    assert!(h.app.active_diff_tab().is_some());
    let area = h.app.last_layout.editor_rect;
    label(&h, area, "b.ts (History)");
    label(&h, area, "Before (original) ↔ Working Tree");
    let warn = |h: &Desktop| status(h, "bracket-dot").is_some();
    let mut shown = vec![warn(&h)];
    for n in [5001, 5000] {
        let diagnostics = (1..=n)
            .map(|line| marker(S::ERROR, line, &format!("problem {line}")))
            .collect();
        publish(&root, &mut h, "b.ts", diagnostics);
        assert_eq!(
            h.app
                .diagnostics()
                .diagnostics_for_path(&path, Some(&root.0.join("ws")))
                .len(),
            n as usize
        );
        assert!(h.app.active_diff_tab().is_some());
        shown.push(warn(&h));
    }
    assert!(
        shown == [false, true, false],
        "[RK-9312] With the diff open the modified side should show a language warning at 5001 diagnostics and clear it at 5000"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn language_status_folding_limit_shows_configure_in_the_hover() {
    let (_root, mut h) = project();
    let text = (0..12)
        .map(|n| format!("fn example_{n}() {{\n  let value = 1;\n}}\n"))
        .collect::<String>();
    h.app.open_memory_buffer("fold.rs".into(), &text, false);
    h.settle();
    assert_eq!(h.app.active_buffer_entry().unwrap().syntax.folds.len(), 12);
    h.app
        .apply_settings_jsonc(Some(r#"{"editor.foldingMaximumRegions":10}"#), None)
        .unwrap();
    h.frame();
    h.settle();
    let target = status(&h, "bracket-dot")
        .or_else(|| status(&h, "bracket"))
        .unwrap();
    h.move_to(center(target));
    h.settle();
    h.advance(std::time::Duration::from_millis(1500));
    h.settle();
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    let texts = labels(&h, Rect::new(bar.x, bar.y - 200., bar.w, 200.));
    let shows = |name: &str| texts.iter().any(|(s, _)| s.contains(name));
    assert!(shows("Rust") || shows("only 10 shown for performance reasons"));
    assert!(
        shows("only 10 shown for performance reasons") && shows("Configure"),
        "[RK-9313] The language hover should explain the ten-region folding limit and offer Configure"
    );
}
