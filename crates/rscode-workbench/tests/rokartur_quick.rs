//! Pinned quick-access, picker and definition navigation scenarios.
//! The language server runs in isolation and only returns fixture locations.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/quick_tasks.rs"]
mod tasks;
use cpui::Key;
use cpui_test::Role;
use rscode_lsp::{LanguageServerSpec, LspSupervisor};
use rscode_syntax::LanguageId;
use rscode_workbench::{QuickInputMode, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::{fs, path::Path, time::Duration};
use support::{Desktop, Fixture, center, desktop, fixture, icon, selection, shortcut, wait_for};

fn project(files: &[(&str, &str)]) -> Fixture {
    let tmp = fixture();
    let folder = tmp.0.join("folder");
    fs::create_dir(&folder).unwrap();
    for (name, contents) in files {
        let file = folder.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }
    tmp
}
fn app(tmp: &Fixture) -> WorkbenchApp {
    let mut app = WorkbenchApp::with_options(
        vec![tmp.0.join("folder")],
        Platform::MacOs,
        Some(tmp.0.join("User/settings.json")),
        Some(tmp.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    app
}
fn open(tmp: &Fixture, file: &str) -> Desktop {
    let mut a = app(tmp);
    assert!(a.open_file(Path::new(file), false));
    desktop(a)
}
fn run(h: &mut Desktop, id: &'static str) {
    h.app.execute_command(CommandId(id));
    h.settle();
}
fn key(h: &mut Desktop, k: Key) {
    h.key(k);
    h.settle();
}
fn input(h: &mut Desktop, value: &str) {
    h.type_text(value);
    h.settle();
}
fn position(h: &Desktop) -> (usize, usize) {
    let buf = &h.app.active_buffer_entry().unwrap().buffer;
    let offset = buf.selections().primary().head;
    let line = buf.rope().char_to_line(offset);
    (line + 1, offset - buf.rope().line_to_char(line) + 1)
}
fn path(h: &Desktop) -> &Path {
    &h.app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
        .rel_path
}
fn labels(h: &Desktop) -> Vec<String> {
    h.app
        .quick_input_items()
        .into_iter()
        .map(|i| i.label)
        .collect()
}

// JSON-RPC frames use Content-Length in bytes. Each definition request takes
// the next test response, expressed as (file, zero-based line, character).
const SERVER: &str = r#"
import json, sys, pathlib
definitions = 0
src = sys.stdin.buffer
responses = iter(json.loads(sys.argv[1]))
while True:
    header = src.readline()
    if not header: break
    size = 0
    while header.strip():
        key, value = header.split(b':',1)
        if key.lower() == b'content-length': size = int(value)
        header = src.readline()
    msg = json.loads(src.read(size))
    method = msg.get('method')
    if method == 'exit': break
    if 'id' not in msg: continue
    result = None
    if method == 'initialize':
        result = {'capabilities': {'definitionProvider': True, 'textDocumentSync': 1}}
    if method == 'workspace/symbol':
        pt = {'line':0,'character':0}
        result = [{'name':str(definitions),'kind':12,'location':{
            'uri':pathlib.Path(sys.argv[2]).as_uri(), 'range':{'start':pt,'end':pt}}}]
    if method == 'textDocument/definition':
        definitions += 1
        base = msg['params']['textDocument']['uri'].rsplit('/',1)[0]
        result = [{'uri': base+'/'+name, 'range': {
            'start': {'line': line,'character': pos},
            'end': {'line': line,'character': pos+(length[0] if length else 3)}
        }} for name,line,pos,*length in next(responses,[])]
    body = json.dumps({'jsonrpc':'2.0','id':msg['id'],'result':result}).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(body)+body)
    sys.stdout.buffer.flush()
"#;
fn server(tmp: &Fixture, replies: &str) -> Desktop {
    let spec = LanguageServerSpec::new(
        LanguageId::PlainText,
        if cfg!(windows) { "python" } else { "python3" },
        vec![
            "-I".into(),
            "-S".into(),
            "-u".into(),
            "-c".into(),
            SERVER.into(),
            replies.into(),
            tmp.0.join("folder/a.txt").to_string_lossy().into_owned(),
        ],
    );
    let mut a = app(tmp);
    a.attach_lsp_supervisor(LspSupervisor::with_specs(
        tmp.0.join("folder"),
        vec![spec],
        Box::new(|| {}),
    ));
    assert!(a.open_file(Path::new("a.txt"), false));
    let mut h = desktop(a);
    wait_for(&mut h, |a| {
        a.lsp_supervisor()
            .unwrap()
            .is_server_ready(LanguageId::PlainText)
    });
    h
}
fn reveal(h: &mut Desktop, line: usize, col: usize) {
    run(h, "editor.action.revealDefinition");
    wait_for(h, |a| {
        let b = &a.active_buffer_entry().unwrap().buffer;
        let off = b.selections().primary().head;
        b.rope().char_to_line(off) == line && off - b.rope().line_to_char(line) == col
    });
}
fn jump_line(h: &mut Desktop, n: usize) {
    h.app
        .goto_line_in_active_tab(n.try_into().unwrap(), Some(1));
    h.settle();
    assert_eq!(position(h), (n, 1));
}

#[test]
fn quick_single_definition_moves_to_first_line() {
    let tmp = project(&[("a.txt", "foo\nbar foo\n")]);
    let mut h = server(&tmp, r#"[[["a.txt",0,0]]]"#);
    key(&mut h, Key::Down);
    assert_eq!(position(&h), (2, 1));
    reveal(&mut h, 0, 0);
    assert_eq!(selection(&h), (0, 0));
}

#[test]
fn quick_same_file_back_and_forward_after_definition() {
    let tmp = project(&[("a.txt", &"foo\n".repeat(200))]);
    let mut h = server(&tmp, r#"[[["a.txt",149,0]],[["a.txt",104,0]]]"#);
    for n in [150, 105] {
        jump_line(&mut h, 100);
        reveal(&mut h, n - 1, 0);
        assert_eq!(path(&h), Path::new("a.txt"));
        run(&mut h, "workbench.action.navigateBack");
        assert_eq!(position(&h), (100, 1));
        run(&mut h, "workbench.action.navigateForward");
        assert_eq!(position(&h), (n, 1));
    }
}

fn cross_file(tmp: &Fixture, preopened: bool) -> Desktop {
    let mut h = server(tmp, r#"[[["b.txt",49,0]]]"#);
    if preopened {
        assert!(h.app.open_file(Path::new("b.txt"), true));
        jump_line(&mut h, 50);
        assert!(h.app.open_file(Path::new("a.txt"), true));
    }
    jump_line(&mut h, 100);
    reveal(&mut h, 49, 0);
    assert_eq!(path(&h), Path::new("b.txt"));
    h
}

#[test]
fn quick_cross_file_definition_pushes_history() {
    let body = "foo\n".repeat(200);
    let tmp = project(&[("a.txt", &body), ("b.txt", &body)]);
    let mut h = cross_file(&tmp, false);
    run(&mut h, "workbench.action.navigateBack");
    assert_eq!((path(&h), position(&h)), (Path::new("a.txt"), (100, 1)));
    run(&mut h, "workbench.action.navigateForward");
    assert_eq!((path(&h), position(&h)), (Path::new("b.txt"), (50, 1)));
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_cross_file_back_in_navigation_locations() {
    let body = "foo\n".repeat(200);
    let tmp = project(&[("a.txt", &body), ("b.txt", &body)]);
    let mut h = cross_file(&tmp, false);
    run(&mut h, "workbench.action.navigateBackInNavigationLocations");
    assert!(
        path(&h) == Path::new("a.txt") && position(&h) == (100, 1),
        "[RK-1400] Back in Navigation Locations did not restore a.txt line 100"
    );
    run(
        &mut h,
        "workbench.action.navigateForwardInNavigationLocations",
    );
    assert_eq!((path(&h), position(&h)), (Path::new("b.txt"), (50, 1)));
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_definition_at_existing_cursor_preserves_origin() {
    let body = "foo\n".repeat(200);
    let tmp = project(&[("a.txt", &body), ("b.txt", &body)]);
    let mut h = cross_file(&tmp, true);
    run(&mut h, "workbench.action.navigateBackInNavigationLocations");
    assert!(
        path(&h) == Path::new("a.txt") && position(&h) == (100, 1),
        "[RK-1401] jumping to the existing b.txt cursor did not return to a.txt line 100"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_multiple_definitions_open_peek() {
    let tmp = project(&[("a.txt", "foo\nbar foo\nfoo\n")]);
    let mut h = server(&tmp, r#"[[["a.txt",1,4],["a.txt",2,0]]]"#);
    run(&mut h, "editor.action.revealDefinition");
    wait_for(&mut h, |a| {
        a.references_popup().open
            || a.active_buffer_entry()
                .unwrap()
                .buffer
                .selections()
                .primary()
                .head
                == 8
    });
    assert!(
        h.app.references_popup().open,
        "[RK-1402] multiple definitions jumped to the first location instead of opening Peek"
    );
    run(&mut h, "goToNextReference");
    assert_eq!(position(&h), (3, 1));
    run(&mut h, "closeReferenceSearch");
    assert!(!h.app.references_popup().open);
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_goto_preference_advances_to_next_definition() {
    let tmp = project(&[("a.txt", "foo\nbar foo\nfoo\n")]);
    let mut h = server(&tmp, r#"[[["a.txt",1,4],["a.txt",2,0]]]"#);
    h.app
        .apply_settings_jsonc(
            Some(r#"{"editor.gotoLocation.multipleDefinitions":"goto"}"#),
            None,
        )
        .unwrap();
    reveal(&mut h, 1, 4);
    run(&mut h, "editor.gotoNextSymbolFromResult");
    let got = position(&h);
    assert!(
        got == (3, 1),
        "[RK-1403] gotoNextSymbolFromResult expected (3, 1), got {got:?}"
    );
}

#[test]
fn quick_command_click_word_moves_to_definition() {
    let tmp = project(&[("a.txt", "function foo() {\n  return 1;\n}\nfoo();\n")]);
    let mut h = server(&tmp, r#"[[["a.txt",0,0]]]"#);
    jump_line(&mut h, 4);
    key(&mut h, Key::Right);
    let caret = support::caret(&h);
    h.hold_command(true);
    h.move_to(center(caret));
    h.settle();
    h.click_at(center(caret));
    h.hold_command(false);
    wait_for(&mut h, |a| {
        a.active_buffer_entry()
            .unwrap()
            .buffer
            .selections()
            .primary()
            .head
            == 0
    });
    assert_eq!(position(&h), (1, 1));
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_reveal_definition_aside_activates_second_group() {
    let tmp = project(&[("a.txt", "foo\nbar foo\nfoo\n")]);
    let mut h = server(&tmp, r#"[[["a.txt",0,0]]]"#);
    key(&mut h, Key::Down);
    let first = h.app.editor_groups.active_group_id;
    run(&mut h, "editor.action.revealDefinitionAside");
    let requests = definition_count(&mut h);
    assert!(
        h.app.editor_groups.leaf_count() == 2 && h.app.editor_groups.active_group_id != first,
        "[RK-1404] Reveal Definition Aside did not activate a second group ({requests} definition requests)"
    );
    assert_eq!(position(&h), (1, 1));
}

const TS: &str = "function main() {\n  return 1;\n}\nconst other = 2;\n";

fn check_positions(contents: &str, cases: &[(&str, usize, usize)], id: &str) {
    let tmp = project(&[("a.txt", contents)]);
    let mut h = open(&tmp, "a.txt");
    h.app
        .apply_settings_jsonc(
            Some(r#"{"editor.tabSize":4,"editor.detectIndentation":false}"#),
            None,
        )
        .unwrap();
    h.settle();
    let mut errors = Vec::new();
    for &(value, line, col) in cases {
        jump_line(&mut h, if line == 1 { 2 } else { 1 });
        shortcut(&mut h, "ctrl-g");
        assert!(h.app.quick_input_open);
        input(&mut h, value);
        key(&mut h, Key::Enter);
        let got = position(&h);
        if got != (line, col) {
            errors.push((value, got));
        }
        if h.app.quick_input_open {
            key(&mut h, Key::Escape);
        }
    }
    assert!(
        errors.is_empty(),
        "[{id}] Go to Line mismatches (query, observed position): {errors:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_unicode_offsets_and_clamped_lines() {
    check_positions(
        "a\tb\nhello\n😀x",
        &[
            ("2", 2, 1),
            ("9:", 3, 1),
            ("-1", 3, 1),
            ("1,4", 1, 3),
            ("1#-1", 1, 3),
            (":5", 2, 1),
            (":-1", 3, 3),
        ],
        "RK-1407",
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_goto_shows_absolute_line_numbers_temporarily() {
    use rscode_workbench::LineNumbersMode;
    let tmp = project(&[("a.txt", "a\nb\nc\n")]);
    let mut h = open(&tmp, "a.txt");
    h.app
        .apply_settings_jsonc(Some(r#"{"editor.lineNumbers":"relative"}"#), None)
        .unwrap();
    h.settle();
    assert_eq!(
        h.app.active_editor_settings().render.line_numbers,
        LineNumbersMode::Relative
    );
    shortcut(&mut h, "ctrl-g");
    assert!(h.app.quick_input_open);
    assert!(
        h.app.active_editor_settings().render.line_numbers == LineNumbersMode::On,
        "[RK-1408] relative line numbers did not switch to absolute during Go to Line"
    );
    key(&mut h, Key::Escape);
    assert_eq!(
        h.app.active_editor_settings().render.line_numbers,
        LineNumbersMode::Relative
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_drag_header_repositions_picker() {
    let tmp = project(&[]);
    let mut h = desktop(app(&tmp));
    shortcut(&mut h, "cmd-shift-p");
    let start = h.app.quick_input_rect().unwrap();
    let at = (center(start).0, start.y + 6.5);
    h.press_at(at);
    h.release_at(at);
    h.settle();
    assert_eq!(h.app.quick_input_rect(), Some(start));
    let grip = (start.x + 3., start.y + 3.);
    h.drag_at(grip, (grip.0 - 100., grip.1 + 100.));
    h.settle();
    let moved = h
        .app
        .quick_input_rect()
        .expect("[RK-1410] dragging the palette header dismissed the picker");
    let delta = (moved.x - start.x, moved.y - start.y);
    assert!(
        delta == (-100., 100.),
        "[RK-1410] drag header expected (-100, 100), got {delta:?}"
    );
}

#[test]
fn quick_reopen_survives_previous_close_timer() {
    let tmp = project(&[]);
    let mut h = desktop(app(&tmp));
    shortcut(&mut h, "cmd-p");
    assert!(h.app.quick_input_open);
    key(&mut h, Key::Escape);
    assert!(!h.app.quick_input_open);
    h.advance(Duration::from_millis(150));
    assert!(!h.app.quick_input_open);
    shortcut(&mut h, "cmd-p");
    key(&mut h, Key::Escape);
    shortcut(&mut h, "cmd-p");
    assert!(h.app.quick_input_open);
    h.advance(Duration::from_millis(150));
    assert!(h.app.quick_input_open);
}

fn files() -> Fixture {
    project(&[
        ("docs/guide.md", "# Guide\n"),
        ("notes.txt", "notes\n"),
        ("src/util.ts", "export const util = 1;\n"),
        ("src/main.ts", TS),
        ("package.json", "{}"),
        ("README.md", "# README"),
    ])
}

fn previous(tmp: &Fixture) -> Desktop {
    let mut h = open(tmp, "docs/guide.md");
    assert!(h.app.open_file(Path::new("src/main.ts"), true));
    h.settle();
    run(&mut h, "workbench.action.quickOpenPreviousEditor");
    h
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_previous_editor_focuses_second_pick() {
    let tmp = files();
    let mut h = previous(&tmp);
    assert!(
        h.app.quick_input_open,
        "[RK-1411] Quick Open Previous Editor did not open a picker"
    );
    assert_eq!(h.app.quick_input_query, "");
    assert_eq!(labels(&h), ["main.ts", "guide.md"]);
    assert_eq!(h.app.quick_input_selected, 1);
    key(&mut h, Key::Enter);
    assert_eq!(path(&h), Path::new("docs/guide.md"));
    assert!(!h.app.quick_input_open);
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_previous_editor_typing_selects_first_filtered_pick() {
    let tmp = files();
    let mut h = previous(&tmp);
    assert!(
        h.app.quick_input_open,
        "[RK-1412] missing Quick Open Previous Editor picker before typing ts"
    );
    input(&mut h, "ts");
    assert_eq!(labels(&h), ["main.ts", "util.ts", "notes.txt"]);
    assert_eq!(h.app.quick_input_selected, 0);
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_open_view_initially_selects_explorer() {
    let tmp = files();
    let mut h = desktop(app(&tmp));
    run(&mut h, "workbench.action.quickOpenView");
    assert!(
        h.app.quick_input_open
            && h.app
                .quick_input_items()
                .get(h.app.quick_input_selected)
                .is_some_and(|r| r.label == "Explorer"),
        "[RK-1413] Quick Open View did not select Explorer"
    );
}

fn visible(h: &Desktop, label: &str) -> bool {
    let Some(rect) = h.app.quick_input_rect() else {
        return false;
    };
    h.all(Role::Label)
        .into_iter()
        .any(|e| e.name() == Some(label) && rect.contains(e.center().0, e.center().1))
}

#[test]
fn quick_file_name_path_and_fuzzy_queries() {
    check_files(
        &[
            ("", &["guide.md"]),
            ("util", &["util.ts"]),
            ("ts", &["main.ts", "util.ts", "notes.txt"]),
            ("main", &["main.ts"]),
            ("src/", &["main.ts", "util.ts"]),
            ("s/m", &["main.ts", "guide.md"]),
            ("src/util", &["util.ts"]),
            ("main.ts:2:3", &["main.ts"]),
            ("guide", &["guide.md"]),
            ("READ", &["README.md"]),
            ("pkg", &["package.json"]),
            ("json", &["package.json"]),
            ("src\\main", &["main.ts"]),
            ("mn", &["main.ts"]),
        ],
        "quick files",
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn quick_file_reference_filters() {
    check_files(
        &[
            ("md", &["guide.md", "README.md"]),
            ("zzz", &["No matching results"]),
            ("notes txt", &["notes.txt"]),
            ("\"main\"", &["main.ts"]),
            ("docs guide", &["guide.md"]),
            ("ut ts", &["util.ts"]),
            ("./src/main.ts", &["No matching results"]),
        ],
        "RK-1414",
    );
}
fn check_files(cases: &[(&str, &[&str])], id: &str) {
    let tmp = files();
    let mut h = open(&tmp, "docs/guide.md");
    wait_for(&mut h, |app| {
        app.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 6)
    });
    let mut mismatches = Vec::new();
    for &(query, expected) in cases {
        shortcut(&mut h, "cmd-p");
        if !query.is_empty() {
            input(&mut h, query);
        }
        let mut rows = labels(&h);
        if rows.is_empty() && visible(&h, "No matching results") {
            rows.push("No matching results".into());
        }
        if rows != expected {
            mismatches.push((query, rows));
        }
        key(&mut h, Key::Escape);
    }
    assert!(
        mismatches.is_empty(),
        "[{id}] Quick Open row mismatches (query, actual labels): {mismatches:?}"
    );
}

use rscode_workbench::{
    OutlineSymbol, WorkspaceFileEntry, WorkspaceSymbolEntry as Symbol,
    WorkspaceSymbolIndex as Index,
};

#[test]
fn quick_workspace_symbol_accept_moves_to_range_start() {
    let tmp = project(&[("a.txt", "let a = 1;\nfunction main() {}\n")]);
    let mut h = open(&tmp, "a.txt");
    h.app
        .set_workspace_symbols(Index::from_entries(vec![Symbol::new(
            "main".into(),
            String::new(),
            "a.txt".into(),
            "a.txt".into(),
            1,
            9,
        )]));
    run(&mut h, "workbench.action.showAllSymbols");
    assert!(labels(&h) == ["main"], "Show All Symbols did not list main");
    key(&mut h, Key::Enter);
    let pos = position(&h);
    assert!(
        pos == (2, 10),
        "workspace symbol expected (2, 10), got {pos:?}"
    );
}

fn outline(tmp: &Fixture, items: &[(&str, &'static str, u32)]) -> Desktop {
    let mut app = app(tmp);
    assert!(app.open_file(Path::new("a.txt"), false));
    app.workspace_files = vec![WorkspaceFileEntry {
        rel_path: "a.txt".into(),
        name: "a.txt".into(),
        language: LanguageId::PlainText,
        line_ending: rscode_core::LineEnding::Lf,
        depth: 0,
        lines: vec![],
        breadcrumbs: vec![],
        symbols: items
            .iter()
            .map(|&(name, kind_codicon, line)| OutlineSymbol {
                name: name.into(),
                kind_codicon,
                line,
            })
            .collect(),
    }];
    let mut h = desktop(app);
    shortcut(&mut h, "cmd-p");
    input(&mut h, "@");
    assert!(h.app.quick_input_open);
    h
}

#[test]
fn quick_document_symbol_name_filters() {
    let tmp = project(&[("a.txt", "main\n\n\nhelper\n\n\nother\n")]);
    let mut h = outline(
        &tmp,
        &[
            ("main", "symbol-function", 1),
            ("helper", "symbol-method", 4),
            ("other", "symbol-variable", 7),
        ],
    );
    assert_eq!(labels(&h), ["main", "helper", "other"]);
    input(&mut h, "hel");
    assert_eq!(labels(&h), ["helper"]);
    assert_eq!(h.app.quick_input_items()[0].icon, Some("symbol-method"));
    key(&mut h, Key::Escape);
    shortcut(&mut h, "cmd-p");
    input(&mut h, "@");
    input(&mut h, "zzz");
    assert!(labels(&h).is_empty());
}

#[test]
fn quick_document_symbol_kind_grouping() {
    let tmp = project(&[("a.txt", "a\nb\nc\n")]);
    let mut h = outline(
        &tmp,
        &[
            ("a", "symbol-function", 1),
            ("b", "symbol-variable", 2),
            ("c", "symbol-function", 3),
        ],
    );
    input(&mut h, ":");
    let items = h.app.quick_input_items();
    let rows: Vec<_> = items.iter().map(|i| (i.label.as_str(), i.group)).collect();
    assert!(
        rows == [
            ("a", Some("Functions")),
            ("c", Some("Functions")),
            ("b", Some("Variables"))
        ],
        "@: expected functions a,c then variable b, got {rows:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_document_symbol_accept_moves_to_name() {
    let tmp = project(&[("a.txt", TS)]);
    let mut h = outline(
        &tmp,
        &[
            ("main", "symbol-function", 1),
            ("other", "symbol-constant", 4),
        ],
    );
    let rows = labels(&h);
    assert!(
        rows == ["main", "other"],
        "[RK-1419] symbol picker expected main and other, got {rows:?}"
    );
    key(&mut h, Key::Down);
    key(&mut h, Key::Enter);
    let pos = position(&h);
    assert!(
        pos == (4, 7),
        "[RK-1419] symbol other expected (4, 7), got {pos:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_goto_symbol_command_opens_picker() {
    let tmp = project(&[("a.txt", TS)]);
    let mut h = open(&tmp, "a.txt");
    run(&mut h, "workbench.action.gotoSymbol");
    assert!(
        h.app.quick_input_open,
        "[RK-1424] Go to Symbol in Editor command did not open a picker"
    );
    assert_eq!(
        labels(&h),
        ["The active text editor does not provide symbol information."]
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_cross_file_definition_ends_mru_walk() {
    let tmp = project(&[
        ("a.txt", "foo\n"),
        ("b.txt", "foo\nfoo\n"),
        ("c.txt", "foo\nfoo\n"),
    ]);
    let mut h = server(&tmp, r#"[[["c.txt",1,0]]]"#);
    for name in ["b.txt", "c.txt"] {
        assert!(h.app.open_file(Path::new(name), true));
        h.settle();
    }
    run(&mut h, "workbench.action.openPreviousRecentlyUsedEditor");
    assert!(
        path(&h) == Path::new("b.txt"),
        "[RK-1425] previous recently used editor from c.txt did not activate b.txt"
    );
    reveal(&mut h, 1, 0);
    assert_eq!(path(&h), Path::new("c.txt"));
    run(&mut h, "workbench.action.openPreviousRecentlyUsedEditor");
    assert!(
        path(&h) == Path::new("b.txt"),
        "[RK-1425] MRU did not return to b.txt after the definition jump to c.txt"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_gallery_commands_in_palette() {
    let tmp = project(&[]);
    let mut h = desktop(app(&tmp));
    let mut missing = vec![];
    for (query, label) in [
        (
            "check for extension updates",
            "Extensions: Check for Extension Updates",
        ),
        (
            "show featured extensions",
            "Extensions: Show Featured Extensions",
        ),
    ] {
        shortcut(&mut h, "cmd-shift-p");
        input(&mut h, query);
        if labels(&h) != [label] {
            missing.push(label);
        }
        key(&mut h, Key::Escape);
    }
    assert!(
        missing.is_empty(),
        "[RK-1426] missing exact palette results for {missing:?}"
    );
}

// The single-threaded server replies to this marker after preceding definition
// responses. Observe that reply through the workbench before reading the hover.
fn definition_count(h: &mut Desktop) -> usize {
    assert!(h.app.workspace_symbols().is_empty());
    h.app.request_workspace_symbols_live("marker");
    wait_for(h, |app| !app.workspace_symbols().is_empty());
    h.app.workspace_symbols().search("", 1)[0]
        .name
        .parse()
        .unwrap()
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_definition_preview_at_caret() {
    let tmp = project(&[("a.txt", "const foo = 1;\nfoo;\n")]);
    let mut h = server(&tmp, r#"[[["a.txt",0,6]]]"#);
    key(&mut h, Key::Down);
    run(&mut h, "editor.action.showDefinitionPreviewHover");
    let requests = definition_count(&mut h);
    assert!(
        h.app.hover_card().open,
        "[RK-1427] no preview at foo on line 2 ({requests} definition requests)"
    );
    assert!(
        matches!(&h.app.hover_card().blocks[0],rscode_lsp::PureCpuHoverBlock::CodeFence{lines,..} if lines==&["foo"])
    );
    key(&mut h, Key::Right);
    assert!(!h.app.hover_card().open);
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_preview_reads_dirty_target_in_other_group() {
    let tmp = project(&[("a.txt", "const foo = 1;\n"), ("b.txt", "foo")]);
    let mut h = server(&tmp, r#"[[["a.txt",0,0,4]]]"#);
    input(&mut h, "x");
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .to_string(),
        "xconst foo = 1;\n"
    );
    let first = h.app.editor_groups.active_group_id;
    assert!(h.app.open_file(Path::new("b.txt"), true));
    h.settle();
    assert_eq!(h.app.editor_groups.active_group().unwrap().tabs.len(), 2);
    assert!(h.app.open_file(Path::new("a.txt"), true));
    assert!(
        h.app
            .editor_groups
            .move_active_tab_to_adjacent_group(1, true)
    );
    assert_eq!(path(&h), Path::new("a.txt"));
    assert!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .to_string()
            .starts_with("xcon")
    );
    assert!(h.app.editor_groups.focus_group(first));
    assert_eq!(path(&h), Path::new("b.txt"));
    h.settle();
    key(&mut h, Key::Home);
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .to_string(),
        "foo"
    );
    assert_eq!(
        fs::read_to_string(tmp.0.join("folder/a.txt")).unwrap(),
        "const foo = 1;\n"
    );
    run(&mut h, "editor.action.showDefinitionPreviewHover");
    let requests = definition_count(&mut h);
    assert!(
        h.app.hover_card().open,
        "[RK-1428] no preview for dirty a.txt in another group ({requests} definition requests)"
    );
    assert!(
        matches!(&h.app.hover_card().blocks[0],rscode_lsp::PureCpuHoverBlock::CodeFence{lines,..} if lines==&["xcon"])
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_command_hover_multiple_definitions() {
    let tmp = project(&[("a.txt", "foo\nbar foo\n")]);
    let mut h = server(&tmp, r#"[[["a.txt",0,0],["a.txt",1,4]]]"#);
    h.app.goto_line_in_active_tab(2, Some(6));
    h.settle();
    assert_eq!(position(&h), (2, 6));
    let at = center(support::caret(&h));
    h.move_to(at);
    h.settle();
    h.hold_command(true);
    h.move_to((at.0 + 1., at.1));
    h.advance(Duration::from_millis(1800));
    let requests = definition_count(&mut h);
    assert!(
        h.app.hover_card().open,
        "[RK-1429] Cmd hover did not show the two-definition hint ({requests} definition requests)"
    );
    assert!(
        matches!(&h.app.hover_card().blocks[0],rscode_lsp::PureCpuHoverBlock::Paragraph(runs) if runs.iter().any(|r|r.text=="Click to show 2 definitions."))
    );
}
