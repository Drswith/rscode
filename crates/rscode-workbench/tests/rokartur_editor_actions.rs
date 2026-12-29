//! Workbench row and interaction probes from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_lsp::{LanguageServerSpec, LspSupervisor};
use rscode_syntax::LanguageId;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use serde_json::{Value, json};
use std::{fs, path::Path, time::Duration};
use support::{
    Desktop, Fixture, caret, center, desktop, fixture, icon, selection, shortcut, wait_for,
};

// Echo the position the client asks about into a rendered hover, rather
// than inferring the on-screen result from request counts.
const PEER: &str = r#"
import sys,json
src=sys.stdin.buffer
while True:
    size=0
    while True:
        line=src.readline()
        if not line: sys.exit()
        if not line.strip(): break
        k,v=line.split(b':',1)
        if k.lower()==b'content-length': size=int(v)
    msg=json.loads(src.read(size))
    if 'id' not in msg: continue
    result=None
    if msg['method']=='initialize': result={'capabilities':{'textDocumentSync':1,'hoverProvider':True}}
    if msg['method']=='textDocument/hover':
        p=msg['params']['position']
        result={'contents':{'kind':'plaintext','value':'anchor %d %d'%(p['line'],p['character'])}}
    packet=json.dumps(dict(jsonrpc='2.0',id=msg['id'],result=result)).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(packet)+packet)
    sys.stdout.buffer.flush()
"#;
fn workspace(file: &str, body: &str, settings: Value, hover: bool) -> (Fixture, Desktop) {
    let ws = fixture();
    let f = &ws.0;
    let config = f.join("settings.json");
    fs::create_dir_all(f.join("folder")).unwrap();
    fs::write(f.join("folder/readme.md"), "read me").unwrap();
    fs::write(f.join(file), body).unwrap();
    fs::write(&config, settings.to_string()).unwrap();
    let mut a = WorkbenchApp::with_options(
        vec![f.clone()],
        Platform::MacOs,
        Some(config),
        Some(f.join("session.jsonc")),
        false,
    );
    a.apply_settings_jsonc(Some(&settings.to_string()), None)
        .unwrap();
    a.timeline_state
        .local_history_mut()
        .set_history_root(f.join("History"));
    a.set_extensions_dir(f.join("extensions"));
    a.set_editor_cursor_blinking(false);
    let language = LanguageId::from_path(Path::new(file));
    if hover {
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
        a.attach_lsp_supervisor(LspSupervisor::with_specs(
            f.clone(),
            vec![spec],
            Box::new(|| {}),
        ));
    }
    assert!(a.open_file(Path::new(file), false));
    let mut h = desktop(a);
    if hover {
        wait_for(&mut h, |a| {
            a.lsp_supervisor().unwrap().is_server_ready(language)
        });
    }
    (ws, h)
}
fn text(h: &Desktop) -> String {
    h.app.active_buffer_entry().unwrap().buffer.text()
}
fn step(h: &mut Desktop, ms: u64) {
    h.advance(Duration::from_millis(ms));
    h.frame();
    h.settle();
}
fn dwell(h: &mut Desktop, point: (f32, f32)) -> Option<String> {
    h.move_to(point);
    std::thread::sleep(Duration::from_millis(355));
    h.move_to(point);
    wait_for(h, |a| a.hover_card().pending_req_id.is_none());
    h.all(Role::Label).into_iter().find_map(|e| {
        e.name()
            .filter(|s| s.starts_with("anchor "))
            .map(str::to_owned)
    })
}
#[test]
#[ignore = "explicit difference suite"]
fn replaced_row_ignores_the_next_press() {
    let (_ws, mut h) = workspace(
        "a.txt",
        "one\ntwo\nthree\nfour\nfive\nsix\n",
        json!({}),
        false,
    );
    let a = caret(&h);
    let row = (
        a.x + 1.,
        a.y + 5.5 * h.app.active_editor_settings().render.line_height,
    );
    h.click_at(row);
    h.settle();
    assert_eq!(selection(&h), (24, 24));
    h.move_to((a.x - 10., a.y));
    shortcut(&mut h, "cmd-a");
    // Replace through the editor before the next paint, so the press at
    // the same point is delivered to the previous frame's line-five row.
    assert!(
        h.app
            .apply_edit_for_test(rscode_core::EditCommand::InsertText("x".into()))
    );
    assert_eq!(text(&h), "x");
    assert_eq!(selection(&h), (1, 1));
    h.press_at(row);
    let after = selection(&h);
    h.release_at(row);
    assert!(
        after == (1, 1),
        "[RK-10401] pressing the old sixth row before repaint moved the caret from after x to before it after Select All and replace"
    );
}
fn overflow() -> (Fixture, Desktop) {
    let body = format!("ก\tก\tที่นี่มีน้ำใสๆ\n{}\nที่นี่มีน้ำ\n", "a".repeat(20000));
    workspace(
        "overflow.txt",
        &body,
        json!({"editor.stopRenderingLineAfter":10}),
        true,
    )
}
#[test]
fn thai_tab_occupies_four_cells() {
    let (_ws, mut h) = overflow();
    let start = caret(&h);
    h.key(Key::Right);
    h.settle();
    let cell = caret(&h).x - start.x;
    h.key(Key::Right);
    h.settle();
    let tab = caret(&h).x - start.x;
    assert_eq!(selection(&h), (2, 2));
    assert!(cell > 3. && tab >= 4. * cell - 0.01);
}
#[test]
#[ignore = "explicit difference suite"]
fn long_ascii_hover_uses_the_pointed_cell() {
    let (_ws, mut h) = overflow();
    h.key(Key::Down);
    h.key(Key::End);
    for _ in 0..5 {
        h.key(Key::Left);
    }
    h.settle();
    let c = caret(&h);
    let line = text(&h).find('\n').unwrap();
    assert_eq!(
        selection(&h).1,
        text(&h)[..line].chars().count() + 1 + 19995
    );
    assert!(
        h.app
            .active_tab_view()
            .unwrap()
            .last_rect
            .contains(c.x, c.y + 1.)
    );
    let hover = dwell(&mut h, (c.x + 2., c.y + c.h / 2.));
    assert!(hover.is_some(), "expected a rendered positional hover");
    assert!(
        hover.as_deref() == Some("anchor 1 19995"),
        "[RK-10400] hovering column 19995 of the 20000-character overflow line did not use that cell as its anchor"
    );
}
#[test]
fn thai_overflow_hover_uses_the_second_cluster() {
    let (_ws, mut h) = overflow();
    h.key(Key::Down);
    h.key(Key::Down);
    h.settle();
    let c = caret(&h);
    let first = dwell(&mut h, (c.x + 0.4, c.y + c.h / 2.));

    h.key(Key::Escape);
    h.move_to((c.x - 10., c.y));
    h.key(Key::Right);
    h.settle();
    let mut pos = selection(&h).1;
    let start = text(&h).chars().count() - "ที่นี่มีน้ำ\n".chars().count();
    while pos < start + 3 {
        h.key(Key::Right);
        h.settle();
        assert!(selection(&h).1 > pos);
        pos = selection(&h).1;
    }
    assert_eq!(pos, start + 3);
    let next = caret(&h);
    assert!(next.x > c.x);
    let second = dwell(&mut h, (next.x + 0.4, next.y + next.h / 2.));

    assert_eq!(first.as_deref(), Some("anchor 2 0"));
    assert_eq!(second.as_deref(), Some("anchor 2 3"));
}
const FOLDS: &str = "import a\nimport b\nimport c\nx\n  y\n  z";
fn fold_marks(h: &mut Desktop, a: Rect) -> Vec<u32> {
    let line = h.app.active_editor_settings().render.line_height;
    // In the 16px fold lane, immediately before the 8px gutter padding.
    let x = a.x - 19.;
    (1..=7)
        .filter(|row| {
            h.move_to((x, a.y + (*row as f32 - 0.5) * line));
            h.frame().cursor == cpui::CursorIcon::Pointer
        })
        .collect()
}
// Confirm the gutter measurement against an editor with a known fold.
fn control_fold_marks() {
    let (_ws, mut h) = workspace(
        "a.rs",
        "fn foo() {\n let y=1;\n let x=0;\n}\n",
        json!({}),
        false,
    );
    wait_for(&mut h, |a| {
        !a.active_buffer_entry().unwrap().syntax.folds.is_empty()
    });
    let a = caret(&h);
    assert_eq!(fold_marks(&mut h, a), [1]);
}
#[test]
#[ignore = "explicit difference suite"]
fn indentation_fold_controls_across_edits() {
    control_fold_marks();
    let (_ws, mut h) = workspace("a.txt", FOLDS, json!({}), false);
    let a = caret(&h);
    step(&mut h, 300);
    let marks = fold_marks(&mut h, a);

    h.key(Key::Down);
    h.type_text("  ");
    h.settle();
    assert_eq!(text(&h), "import a\n  import b\nimport c\nx\n  y\n  z");
    step(&mut h, 299);
    let pending = fold_marks(&mut h, a);
    step(&mut h, 1);
    let first = fold_marks(&mut h, a);
    h.key(Key::Down);
    h.key(Key::Down);
    h.key(Key::Home);
    h.settle();
    h.type_text("  ");
    h.settle();
    assert_eq!(text(&h), "import a\n  import b\nimport c\n  x\n  y\n  z");
    step(&mut h, 199);
    let pending_again = fold_marks(&mut h, a);
    step(&mut h, 1);
    let second = fold_marks(&mut h, a);

    let (_other, mut split) = workspace("a.txt", FOLDS, json!({}), false);
    let left = caret(&split);
    split.app.execute_command(CommandId::SPLIT_EDITOR);
    split.settle();
    assert!(caret(&split).x > left.x + 150.);
    let original = fold_marks(&mut split, left);
    split.key(Key::Down);
    split.type_text("  ");
    shortcut(&mut split, "cmd-home");
    split.key(Key::Enter);
    split.settle();
    assert_eq!(
        text(&split),
        "\nimport a\n  import b\nimport c\nx\n  y\n  z"
    );
    let moved = fold_marks(&mut split, left);
    step(&mut split, 299);
    let waiting = fold_marks(&mut split, left);
    step(&mut split, 1);
    let refreshed = fold_marks(&mut split, left);

    assert!(
        marks == [4]
            && pending == [4]
            && first == [1, 4]
            && pending_again == [1, 4]
            && second == [1, 3]
            && original == [4]
            && moved == [5]
            && waiting == [5]
            && refreshed == [2, 5],
        "[RK-10402] plaintext indentation controls did not appear on line four and follow the delayed edits in the single and split editors"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn contributed_editor_title_run_dropdown() {
    let (ws, mut h) = workspace("a.txt", "one\n", json!({}), false);
    let dir = ws.0.join("extensions/port.editor/extension");
    fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "publisher":"port","name":"editor","version":"1.0.0","engines":{"vscode":"*"},
        "contributes":{
            "commands":[
            {"command":"port.run","title":"Port Run","icon":"$(play)"},
            {"command":"port.debug","title":"Port Debug","icon":"$(play)"},
            {"command":"port.preview","title":"Preview","icon":"$(open-preview)"}],
            "menus":{
                "editor/title/run":[{"command":"port.run","group":"navigation@1"},{"command":"port.debug","group":"navigation@2"}],
                "editor/title":[{"command":"port.preview","group":"navigation@0"}]
            }
        }
    });
    fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
    h.app.refresh_installed_extensions();
    wait_for(&mut h, |a| {
        a.extensions.installed.len() == 1 || a.extensions.error_message.is_some()
    });
    assert_eq!(h.app.extensions.installed.len(), 1);
    h.frame();
    h.settle();
    let editor = h.app.last_layout.editor_rect;
    let title = Rect::new(editor.x, editor.y, editor.w, 34.);
    let action = |name: &str| {
        let glyph = icon(name);
        h.all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some(&glyph) && title.contains(e.center().0, e.center().1))
            .map(|e| e.rect())
    };
    let primary = action("play");
    let drop = action("chevron-down");
    let preview = action("open-preview");
    let mut labels = Vec::new();
    if let Some(button) = drop {
        h.click_at(center(button));
        h.settle();
        for e in h.all(Role::Label) {
            if let Some(name @ ("Port Run" | "Port Debug")) = e.name() {
                labels.push(name.to_owned());
            }
        }
        h.key(Key::Down);
        h.key(Key::Down);
        h.key(Key::Enter);
        h.settle();
    }
    assert!(
        matches!((primary,drop,preview),(Some(p),Some(d),Some(n)) if p.right()<=d.x && d.right()<=n.x)
            && labels == ["Port Run", "Port Debug"],
        "[RK-10403] an installed editor/title/run contribution did not show the split Run action with Port Run and Port Debug before Preview"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn word_highlights_follow_editor_refocus() {
    use rscode_workspace::WhenContext;
    let (_ws, mut h) = workspace(
        "a.txt",
        "foo\n\nfoo\n",
        json!({"editor.occurrencesHighlight":"singleFile","workbench.colorCustomizations":{"editor.wordHighlightBackground":"#e702b4","editor.wordHighlightTextBackground":"#e702b4"}}),
        false,
    );
    let a = caret(&h);
    let line = h.app.active_editor_settings().render.line_height;
    let marked = |h: &mut Desktop| {
        let s = h.snapshot();
        [0, 2].map(|row| {
            let y = (a.y + row as f32 * line).round() as usize;
            (y + 1..y + line as usize - 1).any(|iy| {
                let i = iy * s.width as usize + a.x.round() as usize;
                s.pixels[i + 3..i + 20]
                    .iter()
                    .any(|p| p & 0xffffff == 0xe702b4)
            })
        })
    };
    h.key(Key::Down);
    step(&mut h, 500);
    assert_eq!(selection(&h), (4, 4));
    assert_eq!(marked(&mut h), [false, false]);
    let side = h.app.last_layout.side_bar_rect.unwrap();
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|index| index.file_count() >= 2)
    });
    let folder = support::label(&h, side, "folder");
    h.click_at(center(folder));
    h.settle();
    assert!(h.app.when_context().contains(WhenContext::EXPLORER_FOCUS));
    // Move the editor caret through public navigation while the Explorer retains keyboard focus.
    h.app.goto_line_in_active_tab(3, Some(1));
    step(&mut h, 500);
    assert_eq!(selection(&h), (5, 5));
    assert!(h.app.when_context().contains(WhenContext::EXPLORER_FOCUS));
    let unfocused = marked(&mut h);
    h.click_at((a.x + 1., a.y + 2.5 * line));
    step(&mut h, 500);
    assert!(h.app.when_context().contains(WhenContext::EDITOR_FOCUS));
    assert_eq!(selection(&h), (5, 5));
    let focused = marked(&mut h);
    assert!(
        unfocused == [false, false] && focused == [true, true],
        "[RK-10404] moving the caret from the empty row to foo with Explorer focused and then refocusing the editor did not restore both foo highlights"
    );
}

fn drop_paths(mixed: bool) -> (String, String) {
    let ws = fixture();
    let root = ws.0.join("w");
    let inner = root.join("inner");
    let outside = ws.0.join("elsewhere");
    fs::create_dir_all(&inner).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let local = inner.join("a.md");
    let other = outside.join("b.md");
    let a = root.join("a.md");
    for p in [&local, &other, &a] {
        fs::write(p, "# File").unwrap();
    }
    let file = root.join("target.txt");
    fs::write(&file, "ab").unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![root.clone()],
        Platform::MacOs,
        Some(ws.0.join("settings.json")),
        Some(ws.0.join("session.jsonc")),
        false,
    );
    app.set_extensions_dir(ws.0.join("extensions"));
    app.timeline_state
        .local_history_mut()
        .set_history_root(ws.0.join("History"));
    app.add_root_folder(inner, None);
    assert_eq!(app.multi_root().roots().len(), 2);
    assert!(app.open_file(Path::new("target.txt"), false));
    let mut h = desktop(app);
    assert_eq!(text(&h), "ab");
    h.key(Key::Right);
    h.settle();
    let c = caret(&h);
    assert_eq!(selection(&h), (1, 1));
    let (paths, expected) = if mixed {
        (
            vec![a.clone(), other.clone()],
            format!("a{} {}b", a.display(), other.display()),
        )
    } else {
        (vec![local], String::from("aa.mdb"))
    };
    h.hold_shift(true);
    h.ctx.input.file_hover = true;
    h.move_to((c.x + 1., c.y + c.h * 0.5));
    h.ctx.input.file_hover = false;
    h.ctx.input.dropped = paths;
    h.frame();
    h.hold_shift(false);
    step(&mut h, 500);
    (text(&h), expected)
}
#[test]
#[ignore = "explicit difference suite"]
fn shift_drop_picks_nearest_root_or_all_absolute() {
    let (relative, local) = drop_paths(false);
    let (mixed, absolute) = drop_paths(true);

    assert!(
        relative == local && mixed == absolute,
        "[RK-10405] Shift-drop did not insert a.md for the nested root and absolute paths for the mixed workspace and external selection"
    );
}
