//! Editor interaction probes from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::{Key, Rect};
use cpui_test::Role;
use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
use rscode_lsp::{LanguageServerSpec, LspSupervisor};
use rscode_syntax::LanguageId;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use serde_json::{Value, json};
use std::{fs, path::Path, time::Duration};
use support::{
    Desktop, Fixture, caret, center, desktop, fixture, icon, label, selection, shortcut, wait_for,
};

// One isolated stdio peer per test. Only advertise the prepared providers.
const PEER: &str = r#"
import json,sys,pathlib
read=sys.stdin.buffer
out=sys.stdout.buffer
answers=json.loads(pathlib.Path('answers').read_text(encoding='utf-8'))
while True:
    n=0
    while True:
        line=read.readline()
        if not line: sys.exit()
        if not line.strip(): break
        key,value=line.split(b':',1)
        if key.lower()==b'content-length': n=int(value)
    request=json.loads(read.read(n))
    method=request.get('method','')
    if method=='exit': break
    if 'id' not in request: continue
    if method=='initialize':
        caps=dict(textDocumentSync=1)
        for method, name, config in [
            ('codeAction','codeActionProvider',True),
            ('hover','hoverProvider',True),
            ('completion','completionProvider',dict(triggerCharacters=['@','.'])),
            ('inlineCompletion','inlineCompletionProvider',True),
            ('codeLens','codeLensProvider',dict(resolveProvider=True)),
            ('documentHighlight','documentHighlightProvider',True),
            ('documentColor','colorProvider',True),
            ('rangeFormatting','documentRangeFormattingProvider',True),
            ('signatureHelp','signatureHelpProvider',dict(triggerCharacters=['('],retriggerCharacters=[','])),
            ('semanticTokens/full','semanticTokensProvider',
             dict(legend=dict(tokenTypes=['variable','function'],tokenModifiers=['readonly']),full=True))
        ]:
            if 'textDocument/'+method in answers: caps[name]=config
        result={'capabilities':caps}
    elif method=='textDocument/codeAction' and pathlib.Path('no-actions').exists(): result=[]
    elif method=='textDocument/codeAction':
        uri=request['params']['textDocument']['uri']
        result=[dict(title='Fix',kind='quickfix',edit=dict(changes={uri:[dict(range=request['params']['range'],newText='f')]}))]
    elif method=='textDocument/documentHighlight' and pathlib.Path('refresh').exists():
        result=answers[method][1:]
    elif method=='codeLens/resolve':
        result=request['params']
        result['command']=dict(title='$(gear) resolved',command='')
    elif method=='textDocument/signatureHelp':
        result={'signatures':[]} if pathlib.Path('dismiss').exists() else answers[method]
        if request['params'].get('context',{}).get('triggerCharacter')==',': result['activeSignature']=1
    elif method=='textDocument/rangeFormatting' and request['params']['range']['start']['line']==0: result=[]
    else: result=answers.get(method)
    data=json.dumps(dict(jsonrpc='2.0',id=request['id'],result=result)).encode()
    out.write(b'Content-Length: %d\r\n\r\n'%len(data)+data)
    out.flush()
"#;
fn provider(source: &str, settings: Value, answers: Value) -> (Fixture, Desktop) {
    let ws = fixture();
    let root = &ws.0;
    let file = if answers.get("textDocument/codeAction").is_some()
        || answers.get("textDocument/codeLens").is_some()
    {
        "a.ts"
    } else {
        "a.txt"
    };
    let language = LanguageId::from_path(Path::new(file));
    fs::write(root.join(file), source).unwrap();
    if file == "a.ts" {
        fs::write(root.join("b.ts"), "let y\n").unwrap();
    }
    fs::write(root.join("answers"), answers.to_string()).unwrap();
    let config = root.join("settings.json");
    fs::write(&config, settings.to_string()).unwrap();
    let spec = LanguageServerSpec::new(
        language,
        if cfg!(windows) { "python" } else { "python3" },
        vec![
            "-I".into(),
            "-S".into(),
            "-u".into(),
            "-c".into(),
            PEER.into(),
        ],
    );
    let mut a = WorkbenchApp::with_options(
        vec![root.clone()],
        Platform::MacOs,
        Some(config),
        Some(root.join("session.jsonc")),
        false,
    );
    a.timeline_state
        .local_history_mut()
        .set_history_root(root.join("History"));
    a.set_extensions_dir(root.join("extensions"));
    a.set_editor_cursor_blinking(false);
    a.attach_lsp_supervisor(LspSupervisor::with_specs(
        root.clone(),
        vec![spec],
        Box::new(|| {}),
    ));
    assert!(a.open_file(Path::new(file), false));
    let mut h = desktop(a);
    wait_for(&mut h, |a| {
        a.lsp_supervisor().unwrap().is_server_ready(language)
    });
    (ws, h)
}
fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.settle();
}
fn tick(h: &mut Desktop, ms: u64) {
    h.advance(Duration::from_millis(ms));
    h.frame();
    h.settle();
}
fn text(h: &Desktop) -> String {
    h.app.active_buffer_entry().unwrap().buffer.text()
}
fn drain(h: &mut Desktop) {
    tick(h, 1000);
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(5));
        h.frame();
    }
    h.settle();
}
fn span(line: u32, start: u32, end: u32) -> Value {
    serde_json::to_value(Range::new(
        Position::new(line, start),
        Position::new(line, end),
    ))
    .unwrap()
}
fn visible(h: &Desktop, name: &str) -> Option<Rect> {
    h.all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(name))
        .map(|e| e.rect())
}
fn mark(ws: &Fixture, h: &mut Desktop, file: &str, spans: &[(u32, u32, &str)]) {
    let markers = spans
        .iter()
        .map(|&(start, end, msg)| Diagnostic {
            range: Range::new(Position::new(0, start), Position::new(0, end)),
            severity: Some(DiagnosticSeverity::ERROR),
            message: msg.into(),
            ..Default::default()
        })
        .collect();
    h.app
        .diagnostics_mut_for_test()
        .set_diagnostics(ws.0.join(file), Some(&ws.0), markers);
    h.settle();
}
fn fixes(source: &str) -> (Fixture, Desktop) {
    provider(
        source,
        json!({}),
        json!({"textDocument/codeAction":true,"textDocument/hover":{"contents":"declaration"}}),
    )
}

fn problem(h: &mut Desktop, name: &str) -> Rect {
    let panel = h.app.last_layout.panel_rect.unwrap();
    let row = label(h, panel, name);
    h.move_to(center(row));
    std::thread::sleep(Duration::from_millis(300));
    h.move_to(center(row));
    tick(h, 300);
    drain(h);
    row
}
fn bulb(h: &Desktop, row: Rect) -> bool {
    let glyph = icon("lightbulb");
    h.all(Role::Label).into_iter().any(|e| {
        e.name() == Some(&glyph)
            && h.app
                .last_layout
                .panel_rect
                .unwrap()
                .contains(e.center().0, e.center().1)
            && (e.center().1 - center(row).1).abs() < 9.
    })
}
fn verify_fixes(h: &mut Desktop) {
    h.app.trigger_code_actions();
    wait_for(h, |a| a.code_action_menu().open);
    assert!(visible(h, "Fix").is_some());
}
#[test]
#[ignore = "explicit difference suite"]
fn problems_bulb_after_opening_file() {
    let (ws, mut h) = fixes("let x\n");
    mark(&ws, &mut h, "b.ts", &[(0, 3, "bad")]);
    run(&mut h, CommandId::VIEW_PROBLEMS);
    let row = problem(&mut h, "bad");
    assert!(!bulb(&h, row));
    assert!(h.app.open_file(Path::new("b.ts"), false));
    drain(&mut h);
    assert_eq!(text(&h), "let y\n");
    let row = label(&h, h.app.last_layout.panel_rect.unwrap(), "bad");
    let shown = bulb(&h, row);
    verify_fixes(&mut h);
    assert!(
        shown,
        "[RK-10100] opening b.ts after hovering its closed-file diagnostic left the Problems row without a quick-fix lightbulb"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn problems_bulb_in_other_group() {
    let (ws, mut h) = fixes("let x = y\n");
    assert!(h.app.open_file(Path::new("b.ts"), false));
    h.settle();
    let tab = label(&h, h.app.last_layout.editor_rect, "a.ts");
    h.click_at(center(tab));
    h.settle();
    run(&mut h, CommandId::MOVE_EDITOR_RIGHT_GROUP);
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    let left = label(&h, h.app.last_layout.editor_rect, "b.ts");
    h.click_at(center(left));
    h.settle();
    assert_eq!(text(&h), "let y\n");
    mark(&ws, &mut h, "a.ts", &[(4, 5, "bad x")]);
    run(&mut h, CommandId::VIEW_PROBLEMS);
    let row = problem(&mut h, "bad x");
    let shown = bulb(&h, row);
    let right = label(&h, h.app.last_layout.editor_rect, "a.ts");
    assert!(right.x > left.x + 150.);
    h.click_at(center(right));
    h.settle();
    assert_eq!(text(&h), "let x = y\n");
    verify_fixes(&mut h);
    assert!(
        shown,
        "[RK-10101] hovering bad x with a.ts open in the other editor group showed no quick-fix lightbulb"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn problems_bulbs_survive_second_hover() {
    let (ws, mut h) = fixes("let x = y\n");
    mark(&ws, &mut h, "a.ts", &[(4, 5, "bad x"), (8, 9, "bad y")]);
    run(&mut h, CommandId::VIEW_PROBLEMS);
    let x = problem(&mut h, "bad x");
    let y = problem(&mut h, "bad y");
    assert!(y.y > x.y);
    let both = [bulb(&h, x), bulb(&h, y)] == [true, true];
    problem(&mut h, "bad x");
    mark(&ws, &mut h, "a.ts", &[(4, 5, "bad x")]);
    assert!(visible(&h, "bad y").is_none());
    let reset = !bulb(&h, x);
    verify_fixes(&mut h);
    assert!(
        both && reset,
        "[RK-10102] hovering bad x then bad y did not keep both Problems lightbulbs until the marker list changed"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn diagnostic_hover_opens_its_quick_fix() {
    let (ws, mut h) = fixes("let x\n");
    mark(&ws, &mut h, "a.ts", &[(0, 3, "bad")]);
    let c = caret(&h);
    let at = (c.x + 8., c.y + c.h / 2.);
    h.move_to(at);
    std::thread::sleep(Duration::from_millis(1000));
    h.move_to(at);
    drain(&mut h);
    wait_for(&mut h, |a| {
        a.hover_card().open && a.hover_card().pending_req_id.is_none()
    });
    assert!(h.app.hover_card().char_idx.is_some_and(|idx| idx < 3));
    assert!(visible(&h, "declaration").is_some());
    let action = visible(&h, "Quick Fix").or_else(|| visible(&h, "Quick Fix..."));
    if let Some(row) = action {
        h.move_to(center(row));
        tick(&mut h, 1000);
        h.click_at(center(row));
        drain(&mut h);
    } else {
        verify_fixes(&mut h);
    }
    assert!(
        action.is_some() && visible(&h, "Fix").is_some() && visible(&h, "Quick Fix").is_some(),
        "[RK-10103] hovering the marked let did not expose a Quick Fix link opening the Fix action"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn lenses_above_both_functions() {
    let (_ws, mut h) = provider(
        "function a() {}\n  function b() {}\nc\n",
        json!({"editor.codeLens":true}),
        json!({"textDocument/codeLens":[{"range":span(1,2,2)},{"range":span(0,0,0),"command":{"title":"1 reference","command":""}},{"range":span(0,9,9)}]}),
    );
    drain(&mut h);
    let c = caret(&h);
    h.key(Key::Down);
    h.settle();
    let second = caret(&h);
    let line = h.app.active_editor_settings().render.line_height;
    assert!(
        visible(&h, "1 reference").is_some_and(|r| center(r).1 < c.y) && second.y - c.y > line + 1.,
        "[RK-10104] the resolved reference count and extra vertical space above the second function were missing"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn selection_format_with_range_provider() {
    let (_ws, mut h) = provider(
        "a=1\nb=2",
        json!({}),
        json!({"textDocument/rangeFormatting":[{"range":span(1,1,2),"newText":" = "}]}),
    );
    run(&mut h, CommandId::FORMAT_DOCUMENT);
    drain(&mut h);
    shortcut(&mut h, "cmd-end");
    assert_eq!(selection(&h), (7, 7));
    run(&mut h, CommandId("editor.action.formatSelection"));
    drain(&mut h);
    assert!(
        text(&h) == "a=1\nb = 2",
        "[RK-10105] Format Selection at the end of line two did not apply the range-only formatter edit to b=2"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn keyboard_parameter_hint_retrigger() {
    let (_ws, mut h) = provider(
        "foo",
        json!({"editor.parameterHints.enabled":true}),
        json!({"textDocument/signatureHelp":{"signatures":[{"label":"foo(a)","parameters":[{"label":"a"}]},{"label":"foo(a, b)","parameters":[{"label":"a"}]}],"activeParameter":0,"activeSignature":0}}),
    );
    shortcut(&mut h, "cmd-end");
    h.type_text("(");
    drain(&mut h);
    assert!(text(&h).starts_with("foo("));
    let first = visible(&h, "foo(a)").is_some();
    h.type_text(",");
    drain(&mut h);
    assert!(text(&h).starts_with("foo(,"));
    let second = visible(&h, "foo(a, b)").is_some();
    run(&mut h, CommandId("closeParameterHints"));
    assert!(
        first && second && visible(&h, "foo(a, b)").is_none(),
        "[RK-10106] typing ( after foo and then a comma did not display the first and second signatures in turn"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn standalone_color_picker_captures_input() {
    let (_ws, mut h) = provider("text", json!({}), json!({}));
    for _ in 0..2 {
        run(
            &mut h,
            CommandId("editor.action.showOrFocusStandaloneColorPicker"),
        );
    }
    h.type_text("x");
    h.settle();
    assert!(["xtext", "text"].contains(&text(&h).as_str()));
    let kept = text(&h) == "text";
    run(&mut h, CommandId("editor.action.hideColorPicker"));
    h.type_text("y");
    h.settle();
    assert!(
        kept && text(&h).contains('y'),
        "[RK-10107] showing the standalone color picker twice left typed x in the document instead of focusing the picker"
    );
}

// Use the first cell's measured origin and pitch for ink comparisons. None of
// the probes read a provider cache or infer a painted result from RPC counts.
fn pitch(h: &mut Desktop) -> (Rect, f32, f32) {
    let a = caret(h);
    h.key(Key::Right);
    h.settle();
    let w = caret(h).x - a.x;
    h.key(Key::Left);
    h.settle();
    assert!(w > 3.);
    (a, w, h.app.active_editor_settings().render.line_height)
}
fn pixels(h: &mut Desktop, x: f32, y: f32, w: f32, height: f32) -> Vec<u32> {
    let snap = h.snapshot();
    let mut out = Vec::new();
    for row in y.round() as usize..(y + height).round() as usize {
        let i = row * snap.width as usize + x.round() as usize;
        out.extend_from_slice(&snap.pixels[i..i + w.round() as usize]);
    }
    assert!(!out.is_empty());
    out
}
#[test]
#[ignore = "explicit difference suite"]
fn document_highlight_read_write_colors() {
    let (_ws, mut h) = provider(
        "foo\nbar foo\nfoo\n",
        json!({"editor.occurrencesHighlight":"singleFile"}),
        json!({"textDocument/documentHighlight":[{"range":span(0,0,3),"kind":3},{"range":span(2,0,3),"kind":2}]}),
    );
    let (a, w, l) = pitch(&mut h);
    h.key(Key::Down);
    drain(&mut h);
    assert_eq!(selection(&h), (4, 4));
    let mut background =
        |row: f32, col: f32| pixels(&mut h, a.x + col * w + 2., a.y + row * l + 1., 1., 1.)[0];
    let first = background(0., 1.);
    let last = background(2., 1.);
    assert!(
        first != last && first != background(0., 6.) && last != background(2., 6.),
        "[RK-10108] moving to bar did not paint distinct write and read highlights on the first and third foo"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn semantic_readonly_variable_and_function_colors() {
    let (_ws, mut h) = provider(
        "let x = 1;\nfoo();\n",
        json!({"editor.semanticHighlighting.enabled":true}),
        json!({"textDocument/semanticTokens/full":{"resultId":"1","data":[0,4,1,0,1,1,0,3,1,0]}}),
    );
    let (a, w, l) = pitch(&mut h);
    shortcut(&mut h, "cmd-end");
    drain(&mut h);
    // Compare hue, ignoring the varying antialiasing coverage of x and foo.
    let chroma = |p: u32| {
        [
            (p >> 16 & 255) as i32 - (p >> 8 & 255) as i32,
            (p & 255) as i32 - (p >> 8 & 255) as i32,
        ]
    };
    let mut foreground = |row: f32, col: f32, n: f32| {
        let band = pixels(&mut h, a.x + col * w, a.y + row * l, w * n, l);
        assert!(band.iter().any(|p| *p != band[0]));
        chroma(
            *band
                .iter()
                .max_by_key(|p| (*p & 255) + (*p >> 8 & 255) + (*p >> 16 & 255))
                .unwrap(),
        )
    };
    let [r, b] = foreground(0., 4., 1.);
    let [s, c] = foreground(1., 0., 3.);
    assert!(
        (r - s).abs() + (b - c).abs() > 2,
        "[RK-10109] full semantic tokens did not give readonly x and function foo distinct foreground colors"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn color_box_moves_after_typed_character() {
    let colors:Vec<_>=(0..3).map(|line|json!({"range":span(line,0,7),"color":{"red":1.,"green":0.,"blue":0.,"alpha":1.}})).collect();
    let (_ws, mut h) = provider(
        "#ff0000\n#00ff00\n#0000ff",
        json!({"editor.colorDecorators":true}),
        json!({"textDocument/documentColor":colors}),
    );
    drain(&mut h);
    let (a, w, l) = pitch(&mut h);
    h.type_text("x");
    h.settle();
    assert_eq!(text(&h), "x#ff0000\n#00ff00\n#0000ff");
    let red = |p: &&u32| (**p & 0xffffff) == 0xff0000;
    let left = pixels(&mut h, a.x, a.y, w, l);
    let next = pixels(&mut h, a.x + w, a.y, 2. * w, l);
    assert!(
        left.iter().filter(red).count() == 0 && next.iter().filter(red).count() > 8,
        "[RK-10110] typing x before #ff0000 did not leave a red color swatch immediately after x"
    );
}
fn compare_hints(limit: u32, labels: &[Value], control: &[Value]) -> bool {
    let (_ws, mut h) = provider(
        "v\nv\n",
        json!({"editor.inlayHints.enabled":"on","editor.inlayHints.maximumLength":limit}),
        json!({}),
    );
    let (a, w, line) = pitch(&mut h);
    shortcut(&mut h, "cmd-end");
    let bare = pixels(&mut h, a.x + w, a.y, 165., line);
    let id = h.app.active_buffer_id().unwrap();
    let mut hints = Vec::new();
    for (i, line_labels) in [labels, control].into_iter().enumerate() {
        for value in line_labels {
            hints.push(
                serde_json::from_value(json!({"position":{"line":i,"character":1},"label":value}))
                    .unwrap(),
            );
        }
    }
    h.app.inlay_hints_mut_for_test().set_hints(id, hints);
    h.settle();
    let first = pixels(&mut h, a.x + w, a.y, 165., line);
    let second = pixels(&mut h, a.x + w, a.y + line, 165., line);
    assert!(bare != first, "first hint absent");
    assert!(bare != second, "control hint absent");
    let comparison: Vec<_> = control
        .iter()
        .map(|value| {
            serde_json::from_value(json!({"position":{"line":0,"character":1},"label":value}))
                .unwrap()
        })
        .collect();
    h.app.inlay_hints_mut_for_test().set_hints(id, comparison);
    h.settle();
    let expected = pixels(&mut h, a.x + w, a.y, 165., line);
    assert!(expected == second, "control varied by row");
    first == expected
}
#[test]
#[ignore = "explicit difference suite"]
fn inlay_maximum_is_shared_between_labels() {
    assert!(
        compare_hints(
            8,
            &[json!("abcdef"), json!([{"value":"gh"},{"value":"ij"}])],
            &[json!("abcdef"), json!([{"value":"gh"},{"value":"…"}])]
        ),
        "[RK-10111] with maximumLength 8 the rendered second inlay after abcdef differed from gh followed by an ellipsis"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn inlay_space_and_tab_have_no_break_width() {
    assert!(
        compare_hints(0, &[json!("a b\tc")], &[json!("a\u{a0}b\u{a0}c")]),
        "[RK-10112] inlay text containing a space and a tab did not match the rendered nonbreaking-space control"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn crlf_selection_in_find_field() {
    let (_ws, mut h) = provider("ab\r\ncd\r\nab\r\ncd\r\n", json!({}), json!({}));
    h.key(Key::Down);
    h.key(Key::Down);
    h.hold_shift(true);
    h.key(Key::Down);
    h.key(Key::End);
    h.hold_shift(false);
    h.settle();
    let (start, end) = selection(&h);
    assert_eq!(&text(&h)[start..end], "ab\ncd");
    run(&mut h, CommandId("actions.findWithSelection"));
    // The standard Find shortcut also consumes the editor selection.
    if !h
        .focused()
        .is_some_and(|e| h.all(Role::TextInput).iter().any(|i| i.id == e.id))
    {
        shortcut(&mut h, "cmd-f");
    }
    assert!(
        h.focused()
            .is_some_and(|e| h.all(Role::TextInput).iter().any(|i| i.id == e.id))
    );
    shortcut(&mut h, "cmd-a");
    let copy = h
        .shortcut(cpui::Shortcut::parse("cmd-c").unwrap())
        .clipboard;
    h.type_text("seed");
    h.settle();
    shortcut(&mut h, "cmd-a");
    let control = h
        .shortcut(cpui::Shortcut::parse("cmd-c").unwrap())
        .clipboard;
    assert_eq!(control.as_deref(), Some("seed"));
    assert!(
        copy.as_deref() == Some("ab\ncd"),
        "[RK-10113] Find opened on the multiline CRLF selection without the LF-normalized text in its input"
    );
}

fn preview(h: &mut Desktop, label: &str) {
    run(h, CommandId::TRIGGER_SUGGEST);
    wait_for(h, |a| a.completion_popup().pending_req_id.is_none());
    drain(h);
    assert!(
        visible(h, label).is_some(),
        "{label} missing from the suggest popup"
    );
}
fn with_continuation(items: Value) -> (Fixture, Desktop) {
    provider(
        "",
        json!({"editor.inlineSuggest.enabled":true,"editor.quickSuggestions":false}),
        json!({"textDocument/completion":items,"textDocument/inlineCompletion":{"items":[{"insertText":"hello world","range":span(0,0,1)}]}}),
    )
}
#[test]
#[ignore = "explicit difference suite"]
fn suggest_completion_with_inline_continuation() {
    let (_ws, mut h) = with_continuation(json!([{"label":"hello","kind":1}]));
    h.type_text("h");
    h.settle();
    let a = caret(&h);
    let ghost_band = |h: &mut Desktop| pixels(h, a.x + 3., a.y + a.h * 0.25, 76., a.h * 0.44);
    let before = ghost_band(&mut h);
    preview(&mut h, "hello");
    let after = ghost_band(&mut h);
    assert_eq!(text(&h), "h");
    h.key(Key::Tab);
    h.settle();
    assert_eq!(text(&h), "hello");
    h.type_text(" world");
    h.settle();
    let control = ghost_band(&mut h);
    let changed = |v: &[u32], left: usize, right: usize| {
        v.iter()
            .zip(&before)
            .enumerate()
            .filter(|(i, (a, b))| (left..right).contains(&(i % 76)) && a != b)
            .count()
    };
    assert!(changed(&control, 0, 28) > 5 && changed(&control, 38, 76) > 5);
    assert!(
        changed(&after, 0, 28) > 5 && changed(&after, 38, 76) > 5,
        "[RK-10114] a visible hello suggestion for h did not paint both the ello suffix and the separate world continuation"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn suggest_prefers_continued_item() {
    let (_ws, mut h) =
        with_continuation(json!([{"label":"hallo","kind":1},{"label":"hello","kind":1}]));
    h.type_text("h");
    drain(&mut h);
    preview(&mut h, "hallo");
    assert!(visible(&h, "hello").is_some());
    let c = caret(&h);
    let has_tail = pixels(&mut h, c.x + 40., c.y + c.h * 0.27, 31., c.h * 0.4)
        .windows(2)
        .any(|p| p[0] != p[1]);
    h.key(Key::Tab);
    h.settle();
    assert!(["hallo", "hello"].contains(&text(&h).as_str()));
    assert!(
        text(&h) == "hello" && has_tail,
        "[RK-10115] the widget did not focus hello and draw its inline world continuation when hallo also matched"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn inline_suffix_shortens_while_typing() {
    let (_ws, mut h) = provider(
        "",
        json!({"editor.inlineSuggest.enabled":true,"editor.quickSuggestions":false}),
        json!({"textDocument/inlineCompletion":{"items":[{"insertText":"foobar","range":span(0,0,3)}]}}),
    );
    h.type_text("foo");
    h.settle();
    let a = caret(&h);
    let strip = |h: &mut Desktop, x: f32| pixels(h, x + 3., a.y + a.h * 0.25, 13., a.h * 0.44);
    let empty = strip(&mut h, a.x + 75.);
    run(&mut h, CommandId("editor.action.inlineSuggest.trigger"));
    drain(&mut h);
    let bar = strip(&mut h, a.x);
    h.type_text("b");
    h.settle();
    let b = caret(&h);
    let ar = strip(&mut h, b.x);
    h.type_text("i");
    h.settle();
    let i = caret(&h);
    assert_eq!(text(&h), "foobi");
    assert_ne!(strip(&mut h, a.x), empty, "control: typed bi left no ink");
    assert!(
        bar != empty && ar != empty && strip(&mut h, i.x) == empty,
        "[RK-10116] the inline suffix after foo did not appear, shorten after b and disappear on incompatible i"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn plaintext_snippet_suggestions_after_file_edit() {
    let (ws, mut h) = provider(
        "",
        json!({"editor.quickSuggestions":{"other":"on"}}),
        json!({}),
    );
    let folder = ws.0.join("snippets");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("plaintext.json");
    let mut snippets = json!({"Greet":{"prefix":"hello","body":"hello"}});
    fs::write(&path, snippets.to_string()).unwrap();
    h.type_text("he");
    drain(&mut h);
    let first = visible(&h, "hello").is_some();
    h.key(Key::Escape);
    h.key(Key::Left);
    h.key(Key::Right);
    run(&mut h, CommandId::TRIGGER_SUGGEST);
    drain(&mut h);
    h.type_text("l");
    h.key(Key::Escape);
    h.settle();
    assert_eq!(text(&h), "hel");
    snippets["Help"] = json!({"prefix":"help","body":"help"});
    fs::write(&path, snippets.to_string()).unwrap();
    std::thread::sleep(Duration::from_millis(350));
    run(&mut h, CommandId::TRIGGER_SUGGEST);
    drain(&mut h);
    assert!(
        first && visible(&h, "hello").is_some() && visible(&h, "help").is_some(),
        "[RK-10117] editing snippets/plaintext.json did not expand the suggested hello prefix into hello and help"
    );
}

fn highlighted(h: &mut Desktop, a: Rect, w: f32, line: f32, row: u32, col: u32) -> bool {
    let y = a.y + row as f32 * line + 2.;
    let x = a.x + col as f32 * w;
    // Compare three interior cell backgrounds against empty space on the
    // same row. This excludes both the caret and the current-line fill.
    let blank = pixels(h, a.x + 11. * w, y, 1., 1.)[0];
    (0..3).all(|i| pixels(h, x + (i as f32 + 0.5) * w, y, 1., 1.)[0] != blank)
}
#[test]
#[ignore = "explicit difference suite"]
fn declined_highlights_keep_textual_match() {
    let (_ws, mut h) = provider(
        "foo\nbar foo\nfoo\n",
        json!({"editor.occurrencesHighlight":"singleFile"}),
        json!({"textDocument/documentHighlight":null}),
    );
    let (a, w, l) = pitch(&mut h);
    h.key(Key::Down);
    drain(&mut h);
    assert_eq!(selection(&h), (4, 4));
    assert!(
        highlighted(&mut h, a, w, l, 1, 0)
            && !highlighted(&mut h, a, w, l, 0, 0)
            && !highlighted(&mut h, a, w, l, 1, 4)
            && !highlighted(&mut h, a, w, l, 2, 0),
        "[RK-10118] moving to bar with a provider declining highlights did not paint the single textual bar match"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn manual_word_highlight_replaces_ranges() {
    let (ws, mut h) = provider(
        "foo\nbar foo\n",
        json!({"editor.occurrencesHighlight":"singleFile"}),
        json!({"textDocument/documentHighlight":[{"range":span(0,0,3),"kind":3},{"range":span(1,4,7),"kind":2}]}),
    );
    let (a, w, l) = pitch(&mut h);
    let trigger = CommandId("editor.action.wordHighlight.trigger");
    run(&mut h, trigger);
    drain(&mut h);
    let before = highlighted(&mut h, a, w, l, 0, 0) && highlighted(&mut h, a, w, l, 1, 4);
    fs::write(ws.0.join("refresh"), "").unwrap();
    run(&mut h, trigger);
    drain(&mut h);
    let after = !highlighted(&mut h, a, w, l, 0, 0) && highlighted(&mut h, a, w, l, 1, 4);
    assert!(
        before && after,
        "[RK-10119] two word-highlight triggers at the same caret did not change the two highlighted foo occurrences to only the second"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn explicit_parameter_hint_cycle() {
    let (ws, mut h) = provider(
        "foo",
        json!({"editor.parameterHints.cycle":true}),
        json!({"textDocument/signatureHelp":{"signatures":[{"label":"foo(a)","parameters":[{"label":"a"}]},{"label":"foo(a, b)","parameters":[{"label":"a"}]}],"activeParameter":0,"activeSignature":1}}),
    );
    shortcut(&mut h, "cmd-end");
    run(&mut h, CommandId("editor.action.triggerParameterHints"));
    drain(&mut h);
    let invoked = visible(&h, "foo(a, b)").is_some();
    run(&mut h, CommandId("showNextParameterHint"));
    let next = visible(&h, "foo(a)").is_some();
    run(&mut h, CommandId("showPrevParameterHint"));
    let previous = visible(&h, "foo(a, b)").is_some();
    fs::write(ws.0.join("dismiss"), "").unwrap();
    h.type_text("x");
    drain(&mut h);
    assert_eq!(text(&h), "foox");
    assert!(
        invoked
            && next
            && previous
            && visible(&h, "foo(a, b)").is_none()
            && visible(&h, "foo(a)").is_none(),
        "[RK-10120] manually invoked signatures did not wrap from the second overload to the first and back before an empty answer"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn rangeless_completion_shifts_closing_paren() {
    let (_ws, mut h) = provider(
        "foo)",
        json!({"editor.inlineSuggest.enabled":true}),
        json!({"textDocument/inlineCompletion":{"items":[{"insertText":"foobar)"}]}}),
    );
    let (a, w, l) = pitch(&mut h);
    for _ in 0..3 {
        h.key(Key::Right);
    }
    h.settle();
    assert_eq!(selection(&h), (3, 3));
    let paren = |h: &mut Desktop, col: f32| pixels(h, a.x + col * w, a.y + 2., w, l - 4.);
    let left = paren(&mut h, 3.);
    let blank = paren(&mut h, 6.);
    assert_ne!(left, blank);
    run(&mut h, CommandId("editor.action.inlineSuggest.trigger"));
    drain(&mut h);
    assert_eq!(text(&h), "foo)");
    let shifted = paren(&mut h, 6.);
    let ghost = paren(&mut h, 4.);
    h.type_text("bar");
    h.settle();
    assert_eq!(text(&h), "foobar)");
    let control = paren(&mut h, 6.);
    assert_ne!(control, blank);
    assert!(
        shifted == control && ghost != blank,
        "[RK-10121] an inline foobar) item without a range did not preview bar before the existing closing parenthesis"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn inline_toolbar_above_second_line() {
    let (_ws, mut h) = provider(
        "x\nfoo",
        json!({"editor.inlineSuggest.enabled":true,"editor.inlineSuggest.showToolbar":"always"}),
        json!({"textDocument/inlineCompletion":{"items":[{"insertText":"foobar","range":span(1,0,4)}]}}),
    );
    shortcut(&mut h, "cmd-end");
    h.type_text("b");
    drain(&mut h);
    assert_eq!(text(&h), "x\nfoob");
    let top = caret(&h).y;
    let area = h.app.active_tab_view().unwrap().last_rect;
    let count = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some("1/1") && area.contains(e.center().0, e.center().1));
    // Upstream box height 35.5, bottom at line top + 2. Its centered
    // single-item counter therefore sits 15.75 px above the second row.
    assert!(
        count.is_some_and(|e| (e.center().1 - (top - 15.75)).abs() <= 1.),
        "[RK-10122] typing b after foo on line two with the inline toolbar always enabled did not show its 1/1 counter above that row"
    );
}

// The second branch of a_kind_command_applies_a_single_action_and_reports_none.
// Set up its post-edit document via keyboard input. The first branch needs
// an argument-bearing codeAction call unavailable in the test interface.
#[test]
#[ignore = "explicit difference suite"]
fn fix_all_reports_no_actions_in_editor() {
    let (ws, mut h) = fixes("let x\n");
    h.type_text("o");
    h.settle();
    assert_eq!(text(&h), "olet x\n");
    verify_fixes(&mut h);
    h.key(Key::Escape);
    h.settle();
    assert!(visible(&h, "Fix").is_none());
    fs::write(ws.0.join("no-actions"), "").unwrap();
    run(&mut h, CommandId("editor.action.fixAll"));
    drain(&mut h);
    assert_eq!(text(&h), "olet x\n");
    assert!(
        visible(&h, "No fix all action available").is_some_and(|r| h
            .app
            .last_layout
            .editor_rect
            .contains(center(r).0, center(r).1)),
        "[RK-10123] invoking Fix All with an empty set of available actions did not show the editor message"
    );
}
