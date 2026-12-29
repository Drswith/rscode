//! Extra completion, code action and token tests from rokartur/rscode edb1012d.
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
use support::{Desktop, Fixture, caret, center, desktop, fixture, selection, wait_for};

// One isolated stdio peer per test. Record notifications too so that an
// ordering check sees both sides of didOpen. A hover reply acts as a fence
// for preceding requests, never as evidence for the action under test.
const PEER: &str = r#"
import json,sys,pathlib,time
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
    if method.startswith(('textDocument/','completionItem/')):
        with open('calls','a',encoding='utf-8') as log: log.write(json.dumps(request)+'\n')
    if 'id' not in request: continue
    if method=='initialize':
        caps=dict(textDocumentSync=1,hoverProvider=True,codeActionProvider=True,
                  completionProvider=dict(triggerCharacters=['@','.'],resolveProvider=True))
        if 'textDocument/inlineCompletion' in answers: caps['inlineCompletionProvider']=True
        if 'textDocument/linkedEditingRange' in answers: caps['linkedEditingRangeProvider']=True
        result={'capabilities':caps}
    elif method=='textDocument/hover': result={'contents':'fence'}
    elif method=='textDocument/completion' and pathlib.Path('hold').exists():
        deadline=time.monotonic()+10
        while pathlib.Path('hold').exists() and time.monotonic()<deadline: time.sleep(.005)
        result=[]
    else: result=answers.get(method)
    data=json.dumps(dict(jsonrpc='2.0',id=request['id'],result=result)).encode()
    out.write(b'Content-Length: %d\r\n\r\n'%len(data)+data)
    out.flush()
"#;
fn provider(source: &str, settings: Value, answers: Value) -> (Fixture, Desktop) {
    let ws = fixture();
    let root = &ws.0;
    let file = if answers.get("textDocument/codeAction").is_some() {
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
    let mut a =
        WorkbenchApp::with_platform_and_settings(vec![root.clone()], Platform::MacOs, Some(config));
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
fn fence(ws: &Fixture, h: &mut Desktop) -> Vec<Value> {
    h.app.trigger_hover();
    assert!(h.app.hover_card().pending_req_id.is_some());
    wait_for(h, |a| {
        a.hover_card().open && a.hover_card().pending_req_id.is_none()
    });
    fs::read_to_string(ws.0.join("calls"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}
fn params<'a>(calls: &'a [Value], method: &str) -> Vec<&'a Value> {
    calls
        .iter()
        .filter(|r| r["method"] == method)
        .map(|r| &r["params"])
        .collect()
}
fn shown(h: &Desktop) -> Vec<&str> {
    let popup = h.app.completion_popup();
    if !popup.open {
        return vec![];
    }
    popup
        .filtered_indices
        .iter()
        .map(|&idx| popup.items[idx].item.label.as_str())
        .collect()
}
fn trigger(h: &mut Desktop) {
    run(h, CommandId::TRIGGER_SUGGEST);
    wait_for(h, |a| a.completion_popup().pending_req_id.is_none());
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
        json!({"textDocument/codeAction":[{"title":"Fix","kind":"quickfix"}]}),
    )
}
#[test]
#[ignore = "explicit difference suite"]
fn suggest_extra_lazy_word_fallback() {
    let (ws, mut h) = provider(
        "one\n",
        json!({}),
        json!({"textDocument/completion":[{"label":"own"}]}),
    );
    fs::write(ws.0.join("b.txt"), "two\n").unwrap();
    assert!(h.app.open_file(Path::new("b.txt"), false));
    h.settle();
    support::shortcut(&mut h, "cmd-end");
    assert_eq!(selection(&h), (4, 4));
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
    support::shortcut(&mut h, "cmd-end");
    assert_eq!(text(&h), "one\n");
    fs::write(ws.0.join("hold"), "").unwrap();
    run(&mut h, CommandId::TRIGGER_SUGGEST);
    wait_for(&mut h, |_| {
        fs::read_to_string(ws.0.join("calls")).is_ok_and(|s| s.contains("textDocument/completion"))
    });
    assert!(h.app.completion_popup().pending_req_id.is_some());
    // As upstream, edit the other live model without dispatching a focus event.
    let group = h.app.editor_groups.active_group_mut().unwrap();
    let original = group.active_tab;
    group.active_tab = group
        .tabs
        .iter()
        .position(|t| t.rel_path == Path::new("b.txt"))
        .unwrap();
    h.app
        .active_buffer_entry_mut()
        .unwrap()
        .buffer
        .apply_edit(rscode_core::EditCommand::InsertText("three".into()));
    assert_eq!(text(&h), "two\nthree");
    h.app.editor_groups.active_group_mut().unwrap().active_tab = original;
    fs::remove_file(ws.0.join("hold")).unwrap();
    wait_for(&mut h, |a| a.completion_popup().pending_req_id.is_none());
    let fallback = shown(&h).join(",");
    h.key(Key::Escape);
    h.settle();
    trigger(&mut h);
    assert_eq!(shown(&h), ["own"]);
    assert!(
        fallback == "one,three,two",
        "[RK-7508] expected current document words one,three,two after an empty provider reply, got {fallback:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn suggest_extra_gutter_replacement() {
    use rscode_workbench::editor_canvas::EditorLayout;
    let mut h = support::editor("foo fob bar\nbaz\nqux\n");
    let origin = caret(&h);
    h.key(Key::Right);
    h.settle();
    let width = caret(&h).x - origin.x;
    let render = &h.app.active_editor_settings().render;
    let layout =
        EditorLayout::compute_with_metrics(4, width, render.line_height, render.line_numbers);
    let x = origin.x - layout.code_origin_x + layout.line_num_right_x - width / 2.;
    h.click_at((x, origin.y + 1.5 * layout.line_h));
    h.settle();
    let range = selection(&h);
    h.type_text("f");
    tick(&mut h, 100);
    let result = text(&h);
    assert!(
        range == (12, 16) && result == "foo fob bar\nfqux\n" && shown(&h) == ["fob", "foo"],
        "[RK-7509] second-line gutter click selected {range:?}, typing f yielded {result:?} and {:?}",
        shown(&h)
    );
}

fn rows(h: &Desktop, prefix: &str) -> Vec<Rect> {
    let mut rects: Vec<_> = h
        .all(Role::Label)
        .iter()
        .filter(|e| e.name().is_some_and(|n| n.starts_with(prefix)))
        .map(|e| e.rect())
        .collect();
    rects.sort_by(|a, b| a.y.total_cmp(&b.y));
    rects
}

#[test]
#[ignore = "explicit difference suite"]
fn suggest_extra_list_scroll() {
    let words: Vec<_> = (0..40).map(|n| format!("word{n:02}")).collect();
    let mut items: Vec<_> = words.iter().map(|w| json!({"label":w})).collect();
    items[0]["detail"] = "detail".into();
    items[0]["documentation"] = (0..60)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n\n")
        .into();
    let (_ws, mut h) = provider(
        &format!("{}\n", words.join(" ")),
        json!({}),
        json!({"textDocument/completion":items}),
    );
    support::shortcut(&mut h, "cmd-end");
    trigger(&mut h);
    assert_eq!(shown(&h).len(), 40);
    let list = rows(&h, "word");
    let at = center(list[list.len() / 2]);
    h.key(Key::Escape);
    h.settle();
    h.move_to(at);
    trigger(&mut h);
    h.move_to((at.0 + 1., at.1));
    h.settle();
    let row_h = list[1].y - list[0].y;
    assert!(row_h > 0.);
    h.scroll_at(at, 0., 50.);
    h.settle();
    let start = h.app.completion_popup().scroll_offset;
    assert!(
        start == (50. / row_h).round() as usize,
        "[RK-7510] scrolling the 40-item completion popup by 50 px left first visible index {start}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn suggest_extra_list_south_drag() {
    let words: Vec<_> = ('a'..='t').map(|c| format!("f{c}")).collect();
    let items: Vec<_> = words.iter().map(|w| json!({"label":w})).collect();
    let (_ws, mut h) = provider(
        &format!("{}\n", words.join(" ")),
        json!({}),
        json!({"textDocument/completion":items}),
    );
    support::shortcut(&mut h, "cmd-end");
    h.type_text("f");
    h.settle();
    trigger(&mut h);
    assert_eq!(shown(&h).len(), 20);
    let visible = |h: &Desktop| {
        h.all(Role::Label)
            .iter()
            .filter(|e| e.name().is_some_and(|n| words.iter().any(|w| w == n)))
            .map(|e| e.rect())
            .collect::<Vec<_>>()
    };
    let before = visible(&h);
    let dy = before[1].y - before[0].y;
    let last = center(*before.last().unwrap());
    let sash = (last.0, last.1 + dy / 2. + 1.);
    h.drag_at(sash, (sash.0, sash.1 - 3. * dy));
    h.settle();
    let after = visible(&h).len();
    h.key(Key::Escape);
    h.settle();
    h.type_text(" f");
    h.settle();
    trigger(&mut h);
    let reopened = visible(&h).len();
    assert!(
        (before.len(), after, reopened) == (12, 9, 9),
        "[RK-7511] visible suggestion rows before south drag, after and on reopen expected 12,9,9, got {},{after},{reopened}",
        before.len()
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn suggest_extra_details_panel() {
    let (_ws, mut h) = provider(
        "foo fob\n",
        json!({}),
        json!({"textDocument/completion":[{"label":"fob","detail":"a detail"},{"label":"foo"}]}),
    );
    h.resize(1600, 700);
    support::shortcut(&mut h, "cmd-end");
    h.type_text("f");
    h.settle();
    trigger(&mut h);
    assert_eq!(shown(&h), ["fob", "foo"]);
    let initial = rows(&h, "a detail");
    assert_eq!(initial.len(), 1);
    run(&mut h, CommandId("toggleSuggestionDetails"));
    let list = rows(&h, "fob");
    let detail = rows(&h, "a detail");
    assert!(!list.is_empty());
    assert!(
        detail.iter().any(|d| d.x >= initial[0].right()),
        "[RK-7512] toggling completion details did not place a separate east panel next to the list"
    );
}

#[test]
fn suggest_extra_unresolved_initial_edit() {
    let (ws, mut h) = provider(
        "",
        json!({}),
        json!({"textDocument/completion":[{"label":"let","textEdit":{"range":range(0,0),"newText":"hello"},"data":[1,0]}],"completionItem/resolve":{"label":"let","additionalTextEdits":[{"range":range(5,5),"newText":"I came late"}]}}),
    );
    trigger(&mut h);
    assert_eq!(shown(&h), ["let"]);
    h.key(Key::Enter);
    h.settle();
    assert_eq!(text(&h), "hello");
    let calls = fence(&ws, &mut h);
    assert_eq!(params(&calls, "textDocument/completion").len(), 1);
    assert_eq!(text(&h), "hello");
}
fn range(start: usize, end: usize) -> Value {
    json!({"start":{"line":0,"character":start},"end":{"line":0,"character":end}})
}

#[test]
#[ignore = "explicit difference suite"]
fn suggest_extra_linked_mirror() {
    let (ws, mut h) = provider(
        "<div></div>\n",
        json!({"editor.linkedEditing":true}),
        json!({"textDocument/linkedEditingRange":{"ranges":[range(7,10),range(1,4)]}}),
    );
    h.key(Key::Right);
    h.key(Key::Right);
    tick(&mut h, 200);
    assert_eq!(selection(&h), (2, 2));
    let calls = fence(&ws, &mut h);
    let count = params(&calls, "textDocument/linkedEditingRange").len();
    h.type_text("x");
    tick(&mut h, 200);
    let first = text(&h);
    h.type_text("y");
    tick(&mut h, 200);
    let second = text(&h);
    run(&mut h, CommandId::UNDO);
    assert!(
        count == 1
            && first == "<dxiv></dxiv>\n"
            && second == "<dxyiv></dxyiv>\n"
            && text(&h) == "<div></div>\n",
        "[RK-7513] linkedEditingRange calls={count}, first and second mirror edits produced {first:?} and {second:?}"
    );
}

// Compare ink in the text row only. The suggestion popup and its shadow
// live below this band. Keep clear of the blinking insertion caret.
fn suffix_pixels(h: &mut Desktop, rect: Rect) -> Vec<u32> {
    let snap = h.snapshot();
    let mut pixels = Vec::new();
    for y in (rect.y + rect.h * 0.25) as usize..(rect.y + rect.h * 0.70) as usize {
        let start = y * snap.width as usize + rect.x.round() as usize + 3;
        pixels.extend_from_slice(&snap.pixels[start..start + 36]);
    }
    assert!(!pixels.is_empty());
    pixels
}
#[test]
#[ignore = "explicit difference suite"]
fn suggest_extra_preview_ghost() {
    let (_ws, mut h) = provider(
        "",
        json!({"editor.suggest.preview":true,"editor.quickSuggestions":{"other":"on","comments":"off","strings":"off"}}),
        json!({"textDocument/completion":[{"label":"hello"}],"textDocument/inlineCompletion":{"items":[]}}),
    );
    h.type_text("h");
    h.settle();
    let c = caret(&h);
    let without = suffix_pixels(&mut h, c);
    trigger(&mut h);
    assert_eq!(shown(&h), ["hello"]);
    assert_eq!(text(&h), "h");
    let preview = suffix_pixels(&mut h, c);
    h.key(Key::Tab);
    h.settle();
    assert_eq!(text(&h), "hello");
    assert_ne!(
        suffix_pixels(&mut h, c),
        without,
        "control: accepted suffix must be in the sampled row"
    );
    assert!(
        preview != without,
        "[RK-7515] focusing hello with suggest.preview enabled drew no ghost suffix after h"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn suggest_extra_shift_insert_replace() {
    let (_ws, mut h) = provider(
        "",
        json!({"editor.suggest.preview":true,"editor.quickSuggestions":false}),
        json!({"textDocument/completion":[{"label":"hello","textEdit":{"insert":range(0,1),"replace":range(0,3),"newText":"hello"}}],"textDocument/inlineCompletion":{"items":[]}}),
    );
    h.type_text("hlo");
    h.key(Key::Left);
    h.key(Key::Left);
    h.settle();
    assert_eq!(selection(&h), (1, 1));
    trigger(&mut h);
    assert_eq!(shown(&h), ["hello"]);
    assert!(matches!(
        h.app.completion_popup().items[0].item.text_edit,
        Some(lsp_types::CompletionTextEdit::InsertAndReplace(_))
    ));
    let c = caret(&h);
    let insert = suffix_pixels(&mut h, c);
    h.ctx.input.shift = true;
    h.frame();
    let replace = suffix_pixels(&mut h, c);
    assert_eq!(shown(&h), ["hello"]);
    h.ctx.input.shift = false;
    assert_eq!(text(&h), "hlo");
    assert!(
        insert != replace,
        "[RK-7516] Shift left the text row unchanged instead of switching from h[ello]lo to h[el]lo"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn suggest_extra_inspector_toggle() {
    let ws = fixture();
    fs::write(ws.0.join("a.txt"), "a b\n").unwrap();
    fs::write(ws.0.join("b.txt"), "c\n").unwrap();
    let mut h = desktop(WorkbenchApp::with_platform_and_settings(
        vec![ws.0.clone()],
        Platform::MacOs,
        Some(ws.0.join("settings.json")),
    ));
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
    let toggle = |h: &mut Desktop| run(h, CommandId("editor.action.inspectTMScopes"));
    let visible = |h: &Desktop| {
        h.all(Role::Label)
            .iter()
            .any(|e| e.name() == Some("standard token type"))
    };
    assert!(!visible(&h));
    toggle(&mut h);
    assert!(
        visible(&h),
        "[RK-7518] Inspect Editor Tokens and Scopes did not display the standard token type row for a.txt"
    );
    toggle(&mut h);
    assert!(!visible(&h));
    toggle(&mut h);
    assert!(visible(&h));
    h.key(Key::Escape);
    h.settle();
    assert!(!visible(&h));
    toggle(&mut h);
    assert!(visible(&h));
    assert!(h.app.open_file(Path::new("b.txt"), false));
    h.settle();
    assert!(!visible(&h));
}

#[test]
#[ignore = "explicit difference suite"]
fn suggest_extra_glyph_occupies_margin() {
    let (ws, mut h) = fixes("let x\nlet y");
    h.app
        .apply_settings_jsonc(
            Some(r##"{"workbench.colorCustomizations":{"editorLightBulb.foreground":"#ff00ff"}}"##),
            None,
        )
        .unwrap();
    assert_eq!(
        h.app.active_theme().colors.light_bulb_fg,
        rscode_theme::Rgba8::rgb(0xff00ff)
    );
    // Locally, a diagnostic on the caret line is the prerequisite for painting the bulb.
    mark(&ws, &mut h, "a.ts", &[(0, 3, "bad")]);
    let caret = caret(&h);
    let gutter = h.app.active_tab_view().unwrap().last_rect.x;
    let bulb = |h: &Desktop, from: f32, to: f32| {
        let s = h.snapshot();
        (caret.y as usize..caret.bottom() as usize).any(|y| {
            (from as usize..to as usize).any(|x| {
                let p = s.pixels[y * s.width as usize + x];
                ((p >> 16) & 255) > 180 && ((p >> 8) & 255) < 95 && (p & 255) > 180
            })
        })
    };
    assert!(
        bulb(&h, gutter, caret.x),
        "control: first-line diagnostic should draw a margin bulb"
    );
    h.app.toggle_breakpoint_at(Path::new("a.ts"), 1);
    h.frame();
    h.settle();
    assert!(
        h.app
            .debug
            .breakpoints_for_path(Path::new("a.ts"))
            .unwrap()
            .contains(&1)
    );
    let margin = bulb(&h, gutter, caret.x);
    let inline = bulb(&h, caret.x, caret.x + 20.);
    assert!(
        !margin && inline,
        "[RK-7521] adding a first-line breakpoint should move the bulb to column zero, margin={margin} inline={inline}"
    );
}
