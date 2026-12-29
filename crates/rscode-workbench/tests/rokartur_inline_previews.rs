//! Editor interaction checks adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::Platform;
use serde_json::json;
use std::{fs, path::Path};
use support::{Desktop, Fixture, caret, desktop, fixture, selection, shortcut, wait_for};

// Keep white match text on black as in High Contrast. A darker plain foreground
// distinguishes an applied decoration from simply inheriting white editor text.
fn open_large_find() -> (Fixture, Desktop, Rect) {
    let ws = fixture();
    let root = &ws.0;
    let ext = root.join("extensions/local.hc/extension");
    fs::create_dir_all(&ext).unwrap();
    let work = root.join("workspace");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("a.txt"), "match ".repeat(1001)).unwrap();
    fs::write(ext.join("package.json"),json!({
   "publisher":"local","name":"hc","version":"1.0.0","engines":{"vscode":"*"},
   "contributes":{"themes":[{"id":"Test HC","label":"Test HC","uiTheme":"hc-black","path":"./theme.json"}]}
 }).to_string()).unwrap();
    fs::write(
        ext.join("theme.json"),
        json!({
         "name":"Test HC","type":"hc","colors":{
          "editor.background":"#000000","editor.foreground":"#999999",
          "editor.findMatchHighlightForeground":"#ffffff","editor.findMatchForeground":"#ffffff",
          "editor.findMatchHighlightBackground":"#002244","editor.selectionBackground":"#003344"
         },"tokenColors":[]
        })
        .to_string(),
    )
    .unwrap();
    let settings = root.join("settings.json");
    fs::write(&settings, "{}").unwrap();
    let mut a = WorkbenchApp::with_options(
        vec![work.clone()],
        Platform::MacOs,
        Some(settings.clone()),
        Some(root.join("session.jsonc")),
        false,
    );
    a.timeline_state
        .local_history_mut()
        .set_history_root(root.join("History"));
    a.set_extensions_dir(root.join("extensions"));
    let mut h = desktop(a);
    h.resize(1420, 780);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == 1)
    });
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.app.refresh_installed_extensions();
    wait_for(&mut h, |a| !a.extensions.installed.is_empty());
    fs::write(&settings, r#"{"workbench.colorTheme":"Test HC"}"#).unwrap();
    let rev = h.app.settings_revision();
    h.app.attach_settings_watcher(Some(settings), Some(work));
    wait_for(&mut h, |a| a.settings_revision() != rev);
    assert_eq!(h.app.active_theme().label, "Test HC");
    let start = caret(&h);
    h.key(Key::Right);
    h.settle();
    assert_eq!(selection(&h), (1, 1));
    let w = caret(&h).x - start.x;
    assert!(w > 0.);
    // Only sample the second match. It cannot be obscured by the active caret.
    let word = Rect::new(
        start.x + 6. * w,
        start.y,
        5. * w,
        h.app.active_editor_settings().render.line_height,
    );
    let (background, plain) = ink(&mut h, word);
    assert_eq!(background, 0);
    assert!(
        (120..=153).contains(&plain),
        "expected gray control text, got peak {plain}"
    );
    shortcut(&mut h, "cmd-f");
    assert!(h.app.find_widget.open);
    assert_eq!(h.app.find_widget.query, "match");
    assert_eq!(h.app.find_widget.matches().len(), 1001);
    (ws, h, word)
}

fn ink(h: &mut Desktop, word: Rect) -> (usize, u32) {
    let shot = h.snapshot();
    let (mut highlighted, mut peak) = (0, 0);
    for y in word.y as usize..word.bottom() as usize {
        for x in word.x as usize..word.right() as usize {
            let pixel = shot.pixels[y * shot.width as usize + x] & 0xffffff;
            highlighted += usize::from(pixel == 0x002244);
            peak = peak.max((pixel & 255).min(pixel >> 8 & 255).min(pixel >> 16));
        }
    }
    (highlighted, peak)
}

#[test]
fn find_displays_the_full_thousand_and_one_match_count() {
    let (_ws, h, _) = open_large_find();
    assert!(
        h.all(Role::Label)
            .into_iter()
            .any(|e| e.name() == Some("1 of 1001"))
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn find_preserves_white_match_text_past_a_thousand_hits() {
    let (_ws, mut h, word) = open_large_find();
    let (highlighted, peak) = ink(&mut h, word);
    assert!(highlighted > 0);
    assert!(
        peak >= 220,
        "[RK-10600] Expected white foreground in a highlighted non-active match among 1001 hits."
    );
}

use rscode_lsp::{LanguageServerSpec, LspSupervisor};
use rscode_syntax::LanguageId;
use serde_json::Value;
use std::time::Duration;

// A real stdio provider, with document-relative UTF-16 ranges for the ASCII
// fixtures. A null hover provides a round trip without adding anything onscreen.
const INLINE_PEER: &str = r#"
import json,sys
opts=json.loads(sys.argv[1])
stream=sys.stdin.buffer
while True:
    n=0
    while True:
        line=stream.readline()
        if not line: sys.exit()
        if not line.strip(): break
        key,value=line.split(b':',1)
        if key.lower()==b'content-length': n=int(value)
    req=json.loads(stream.read(n))
    method=req.get('method')
    if method=='exit': break
    if 'id' not in req: continue
    result=None
    if method=='initialize':
        caps=dict(textDocumentSync=1,hoverProvider=True,inlineCompletionProvider=True)
        if opts['suggest']: caps['completionProvider']=dict(triggerCharacters=['.'])
        result=dict(capabilities=caps)
    if method=='textDocument/inlineCompletion':
        pos=req['params']['position']
        item=dict(insertText=opts['word'])
        if opts['range']:
            item['range']=dict(start=dict(line=pos['line'],character=0),end=pos)
        result=dict(items=[item])
    if method=='textDocument/completion':
        result=[dict(label=opts['word'].split(' ')[0],kind=1)]
    data=json.dumps(dict(jsonrpc='2.0',id=req['id'],result=result)).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(data)+data)
    sys.stdout.buffer.flush()
"#;

fn inline_peer(
    source: &str,
    word: &str,
    range: bool,
    suggest: bool,
    quick: Value,
) -> (Fixture, Desktop) {
    let ws = fixture();
    let root = &ws.0;
    let settings = root.join("settings.json");
    fs::write(
        &settings,
        json!({"editor.inlineSuggest.enabled":true,"editor.quickSuggestions":quick}).to_string(),
    )
    .unwrap();
    fs::write(root.join("a.txt"), source).unwrap();
    let opts = json!({"word":word,"range":range,"suggest":suggest});
    let lang = LanguageId::from_path(Path::new("a.txt"));
    let server = LanguageServerSpec::new(
        lang,
        if cfg!(windows) { "python" } else { "python3" },
        vec![
            "-I".into(),
            "-S".into(),
            "-u".into(),
            "-c".into(),
            INLINE_PEER.into(),
            opts.to_string(),
        ],
    );
    let mut a = WorkbenchApp::with_options(
        vec![root.clone()],
        Platform::MacOs,
        Some(settings),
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
        vec![server],
        Box::new(|| {}),
    ));
    assert!(a.open_file(Path::new("a.txt"), false));
    let mut h = desktop(a);
    wait_for(&mut h, |a| {
        a.lsp_supervisor().unwrap().is_server_ready(lang)
    });
    if !source.is_empty() {
        shortcut(&mut h, "cmd-end");
    }
    (ws, h)
}
fn text(h: &Desktop) -> String {
    h.app.active_buffer_entry().unwrap().buffer.text()
}
fn flush(h: &mut Desktop) {
    h.settle();
    h.advance(Duration::from_millis(200));
    h.frame();
    h.app.trigger_hover();
    assert!(h.app.hover_card().pending_req_id.is_some());
    wait_for(h, |a| a.hover_card().pending_req_id.is_none());
    assert!(!h.app.hover_card().open);
}
// Compare the pixels to the right of the caret with the same row after
// physically typing the exact proposed suffix. Leave both caret columns out.
fn bands(h: &mut Desktop, at: Rect) -> Vec<bool> {
    let shot = h.snapshot();
    let mut mask = vec![];
    for y in (at.y + 3.) as usize..(at.bottom() - 3.) as usize {
        let start = y * shot.width as usize + at.x as usize;
        for x in 3..100 {
            mask.push(shot.pixels[start + x] != shot.pixels[start + 140]);
        }
    }
    mask
}
fn painted(h: &mut Desktop, at: Rect, preview: &[bool], suffix: &str) -> bool {
    let control = bands(h, at);
    let width = (caret(h).x - at.x).floor() as usize;
    assert!((5..100).contains(&width));
    let mut counts = vec![(0_usize, 0_usize); suffix.len()];
    for (i, bit) in control.iter().enumerate() {
        let x = i % 97 + 3;
        if *bit && x < width - 1 {
            let (count, overlap) = &mut counts[x * suffix.len() / width];
            *count += 1;
            *overlap += usize::from(preview[i]);
        }
    }
    for (glyph, (count, _)) in suffix.chars().zip(&counts) {
        assert!(
            glyph == ' ' || *count > 0,
            "missing typed control glyph {glyph} at {at:?}"
        );
    }
    counts
        .into_iter()
        .all(|(count, overlap)| overlap * 2 >= count)
}

#[test]
#[ignore = "explicit difference suite"]
fn typed_prefix_keeps_the_rangeless_inline_suffix_through_two_matching_keys() {
    let (_ws, mut h) = inline_peer("", "foobar", false, false, json!(false));
    let mut strips = vec![];
    for (input, document) in [("foo", "foo"), ("b", "foob"), ("a", "fooba")] {
        h.type_text(input);
        flush(&mut h);
        assert_eq!(text(&h), document);
        let at = caret(&h);
        strips.push((at, bands(&mut h, at)));
    }
    h.type_text("r");
    h.settle();
    assert_eq!(text(&h), "foobar");
    let seen: Vec<_> = strips
        .iter()
        .zip(["bar", "ar", "r"])
        .map(|((at, p), suffix)| painted(&mut h, *at, p, suffix))
        .collect();

    assert!(
        seen == [true, true, true],
        "[RK-10601] Typing foo, b and a should preview bar, ar and r from a rangeless inline item."
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn deleting_a_typed_character_previews_world_on_the_original_line() {
    let (_ws, mut h) = inline_peer("", "helloworld", true, false, json!(false));
    h.type_text("hello\n");
    h.key(Key::Left);
    h.type_text("x");
    h.key(Key::Backspace);
    flush(&mut h);
    assert_eq!(text(&h), "hello\n");
    assert_eq!(selection(&h), (5, 5));
    let at = caret(&h);
    let ghost = bands(&mut h, at);
    h.type_text("world");
    h.settle();
    assert_eq!(text(&h), "helloworld\n");
    assert!(
        painted(&mut h, at, &ghost, "world"),
        "[RK-10602] Deleting x after hello on line one should preview world before moving to line two."
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn inline_preview_precedes_the_explicit_hello_suggestion() {
    let (_ws, mut h) = inline_peer("", "hello world", true, true, json!(false));
    h.type_text("h");
    flush(&mut h);
    assert_eq!(text(&h), "h");
    let at = caret(&h);
    let ghost = bands(&mut h, at);
    h.app
        .execute_command(rscode_workspace::CommandId::TRIGGER_SUGGEST);
    wait_for(&mut h, |a| a.completion_popup().pending_req_id.is_none());
    assert!(h.all(Role::Label).iter().any(|e| e.name() == Some("hello")));
    h.key(Key::Escape);
    h.type_text("ello world");
    h.settle();
    assert_eq!(text(&h), "hello world");
    assert!(
        painted(&mut h, at, &ghost, "ello world"),
        "[RK-10603] Typing h should preview ello world before the explicit hello suggestion opens."
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn quick_suggest_waits_for_the_suffix_after_abcd() {
    let (_ws, mut h) = inline_peer(
        "abc",
        "abcdSuffix",
        true,
        true,
        json!({"other":"offWhenInlineCompletions","comments":"off","strings":"off"}),
    );
    h.type_text("d");
    flush(&mut h);
    assert_eq!(text(&h), "abcd");
    let at = caret(&h);
    let ghost = bands(&mut h, at);
    let popup = h
        .all(Role::Label)
        .iter()
        .any(|e| e.name() == Some("abcdSuffix"));
    h.type_text("Suffix");
    h.settle();
    assert_eq!(text(&h), "abcdSuffix");
    assert!(
        painted(&mut h, at, &ghost, "Suffix") && !popup,
        "[RK-10604] Typing d after abc with offWhenInlineCompletions should preview Suffix without a quick suggestion popup."
    );
}
