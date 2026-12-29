//! User-visible hover assertions from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Key, Rect, Shortcut};
use cpui_test::Role;
use rscode_dap::{DapLaunchConfig, DapRequestKind, DapSupervisor};
use rscode_lsp::{LanguageServerSpec, LspSupervisor};
use rscode_syntax::LanguageId;
use rscode_workbench::{DebugSessionStatus, WorkbenchApp};
use rscode_workspace::{CommandId, Platform, WhenContext, nls::NlsCatalog};
use serde_json::json;
use std::{fs, path::Path, sync::Arc, time::Duration};
use support::{Desktop, Fixture, center, desktop, fixture, icon, wait_for};

// Only stdio. The debugger reports Object exclusively for the requested
// expression in the stopped frame; nothing in scopes or the source says Object.
const PEER: &str = r#"
import json,sys
from pathlib import Path
def send(o):
 data=json.dumps(o).encode()
 sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(data)+data)
 sys.stdout.buffer.flush()
seq=0
hover_count=0
def event(name,**body):
 global seq
 seq+=1
 send(dict(seq=seq,type='event',event=name,body=body))
while True:
 n=0
 while True:
  line=sys.stdin.buffer.readline()
  if not line:sys.exit()
  if not line.strip():break
  if line.lower().startswith(b'content-length:'):n=int(line.split(b':')[1])
 m=json.loads(sys.stdin.buffer.read(n))
 if 'method' in m:
  if 'id' not in m: continue
  result=None
  if m['method']=='initialize':result=dict(capabilities=dict(textDocumentSync=1,hoverProvider=True))
  if m['method']=='textDocument/hover':
   hover_count+=1
   body=sys.argv[1] if sys.argv[1]!='@focus' else 'some docs '+str(hover_count)
   result=dict(contents=dict(kind='markdown',value=body))
  send(dict(jsonrpc='2.0',id=m['id'],result=result))
  continue
 cmd=m['command']
 args=m.get('arguments',{})
 body={}
 if cmd=='initialize':body=dict(supportsConfigurationDoneRequest=True,supportsEvaluateForHovers=True)
 if cmd=='stackTrace':
  body=dict(stackFrames=[dict(id=9,name='f',line=2,column=3,source=dict(name='a.js',path=str(Path.cwd()/'a.js')))])
 if cmd=='scopes':body=dict(scopes=[])
 if cmd=='evaluate':
  hit=args.get('expression')=='obj.b' and args.get('context')=='hover' and args.get('frameId')==9
  body=dict(result='Object' if hit else 'ack',variablesReference=7 if hit else 0)
 if cmd=='variables':
  body=dict(variables=[dict(name='c',value='3',variablesReference=0)] if args.get('variablesReference')==7 else [])
 seq+=1
 send(dict(type='response',seq=seq,request_seq=m['seq'],command=cmd,success=True,body=body))
 if cmd=='initialize':event('initialized')
 if cmd=='configurationDone':event('stopped',reason='step',threadId=1)
 if cmd=='disconnect':break
"#;
fn python() -> &'static str {
    if cfg!(windows) { "python" } else { "python3" }
}
fn app(root: &Path) -> WorkbenchApp {
    let mut app = WorkbenchApp::with_options(
        vec![root.to_owned()],
        Platform::MacOs,
        Some(root.join("User/settings.json")),
        Some(root.join("session.jsonc")),
        false,
    );
    app.set_extensions_dir(root.join("extensions"));
    app.set_local_history_root_for_test(root.join("History"));
    app.set_editor_cursor_blinking(false);
    app
}
fn lsp(ws: &Fixture, body: &str) -> Desktop {
    let root = &ws.0;
    fs::write(root.join("a.rs"), "text\nsecond").unwrap();
    let mut a = app(root);
    let spec = LanguageServerSpec::new(
        LanguageId::Rust,
        python(),
        vec![
            "-I".into(),
            "-S".into(),
            "-u".into(),
            "-c".into(),
            PEER.into(),
            body.into(),
        ],
    );
    a.attach_lsp_supervisor(LspSupervisor::with_specs(
        root.clone(),
        vec![spec],
        Box::new(|| {}),
    ));
    assert!(a.open_file(Path::new("a.rs"), false));
    let mut h = desktop(a);
    wait_for(&mut h, |a| {
        a.lsp_supervisor()
            .unwrap()
            .is_server_ready(LanguageId::Rust)
    });
    h
}
fn visible(h: &Desktop, name: &str) -> Option<Rect> {
    let area = h.app.last_layout.editor_rect;
    h.all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(name) && area.contains(e.center().0, e.center().1))
        .map(|e| e.rect())
}
fn show(h: &mut Desktop, name: &str, binding: bool) -> Rect {
    if binding {
        h.shortcut(Shortcut::parse("cmd-shift-h").unwrap());
    } else {
        h.app.execute_command(CommandId::SHOW_HOVER);
    }
    assert_eq!(h.app.last_command, Some(CommandId::SHOW_HOVER));
    wait_for(h, |a| {
        a.hover_card().open && a.hover_card().pending_req_id.is_none()
    });
    h.frame();
    h.settle();
    visible(h, name).unwrap_or_else(|| panic!("missing hover text {name}"))
}
fn editor_focus_arg(option: &str, times: usize) -> bool {
    let ws = fixture();
    let mut h = lsp(&ws, "@focus");
    let keys =
        json!([{"key":"cmd+shift+h","command":"editor.action.showHover","args":{"focus":option}}]);
    h.app.apply_user_keybindings_jsonc(Some(keys.to_string()));
    assert!(h.app.when_context().contains(WhenContext::EDITOR_FOCUS));
    for i in 1..=times {
        show(&mut h, &format!("some docs {i}"), true);
    }
    let focus = h.app.when_context().contains(WhenContext::EDITOR_FOCUS);
    let before = support::selection(&h);
    h.key(Key::Right);
    h.settle();
    let moved = support::selection(&h).1 == before.1 + 1;
    assert_eq!(focus, moved);
    focus
}
#[test]
#[ignore = "explicit difference suite"]
fn hover_actions_auto_focus_immediately() {
    assert!(
        !editor_focus_arg("autoFocusImmediately", 1),
        "[RK-9000] Right still moved the editor caret after Show Hover with autoFocusImmediately"
    );
}
#[test]
fn hover_actions_no_auto_focus() {
    assert!(editor_focus_arg("noAutoFocus", 2));
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_actions_alt_middle_click_image() {
    let ws = fixture();
    let image = ws.0.join("image.png");
    // A valid, local 1x1 RGBA image.
    fs::write(
        &image,
        [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 208, 140,
            155, 255, 31, 0, 4, 0, 2, 38, 160, 150, 128, 84, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66,
            96, 130,
        ],
    )
    .unwrap();
    let body = format!(
        "[Open the image preview]({})",
        rscode_lsp::path_to_uri(&image).unwrap().as_str()
    );
    let mut h = lsp(&ws, &body);
    h.app
        .apply_settings_jsonc(
            Some(r#"{"workbench.editor.openLinksInModalOnMiddleClick":true}"#),
            None,
        )
        .unwrap();
    let link = show(&mut h, "Open the image preview", false);
    let title = |h: &Desktop| {
        h.all(Role::Label).into_iter().any(|e| {
            e.name() == Some("image.png")
                && h.app
                    .last_layout
                    .editor_rect
                    .contains(e.center().0, e.center().1)
        })
    };
    assert!(!title(&h));
    let at = center(link);
    for down in [true, false] {
        let input = &mut h.ctx.input;
        input.pointer = Some(at);
        input.shortcuts.push(Shortcut::new(' ').alt());
        input.middle_down = down;
        input.middle_pressed = down;
        input.middle_released = !down;
        h.frame();
    }
    h.settle();
    assert!(
        title(&h) && h.app.editor_groups.leaf_count() == 1,
        "[RK-9001] Alt-middle-clicking the local image link did not display image.png over a single editor group"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_actions_debug_value_at_cursor() {
    let ws = fixture();
    let source = "function f(obj) {\n  return obj.b.c;\n}\n";
    fs::write(ws.0.join("a.js"), source).unwrap();
    let mut a = app(&ws.0);
    assert!(a.open_file(Path::new("a.js"), false));
    a.debug_state_mut().launch_configs = vec![DapLaunchConfig {
        name: "s".into(),
        adapter_program: python().into(),
        adapter_args: vec![
            "-I".into(),
            "-S".into(),
            "-u".into(),
            "-c".into(),
            PEER.into(),
        ],
        request: DapRequestKind::Launch,
        launch_arguments: json!({"name":"s","type":"node","request":"launch"}),
    }];
    a.attach_dap_supervisor(DapSupervisor::new(ws.0.clone(), Box::new(|| {})));
    let mut h = desktop(a);
    h.app.execute_command(CommandId::DEBUG_START_CONTINUE);
    wait_for(&mut h, |a| {
        a.debug_state().status == DebugSessionStatus::Stopped
            && a.debug_state().active_frame_id() == Some(9)
    });
    h.app.goto_line_in_active_tab(2, Some(15));
    h.frame();
    h.settle();
    assert_eq!(
        support::selection(&h).1,
        source.find("obj.b.c").unwrap() + 5
    );
    assert!(visible(&h, "Object").is_none());
    h.app
        .execute_command(CommandId("editor.debug.action.showDebugHover"));
    h.frame();
    // FIFO barrier on the same DAP adapter, after the hover interaction.
    h.app.debug_add_watch("barrier".into());
    wait_for(&mut h, |a| {
        a.debug_state().watches[0].value.as_deref() == Some("ack")
    });
    h.frame();
    h.settle();
    assert!(
        visible(&h, "Object").is_some(),
        "[RK-9002] Show Debug Hover at obj.b did not display its Object value in the stopped editor"
    );
    h.key(Key::Escape);
    h.settle();
    assert!(visible(&h, "Object").is_none());
}

fn hover(h: &mut Desktop, rect: Rect) {
    h.move_to(center(rect));
    h.frame();
    h.advance(Duration::from_secs(2));
    h.frame();
    assert!(rscode_workbench::vsc_ui::active_tooltip_id().is_some());
}

fn localize(h: &mut Desktop) {
    let catalog = NlsCatalog::from_contents(
        "pl",
        [
            (
                "vs/workbench/contrib/files/browser/views/explorerView",
                vec![("createNewFile", "Nowy plik...")],
            ),
            (
                "vs/workbench/browser/parts/editor/editor.contribution",
                vec![
                    ("navigate.next.label", "Następna zmiana"),
                    ("swapDiffSides", "Zamień strony"),
                ],
            ),
            (
                "vs/workbench/contrib/preferences/browser/keybindingsEditor",
                vec![
                    ("editKeybindingLabel", "Zmień"),
                    ("addKeybindingLabel", "Dodaj"),
                ],
            ),
            (
                "vs/workbench/contrib/markers/browser/messages",
                vec![("markers.panel.title.problems", "Problemy")],
            ),
            (
                "vs/workbench/contrib/scm/browser/quickDiffWidget",
                vec![
                    ("show next change", "Następna zmiana"),
                    ("show previous change", "Poprzednia zmiana"),
                ],
            ),
        ],
    );
    h.app.set_nls_catalog(Arc::new(catalog));
    h.frame();
    h.settle();
}
fn tip_label(h: &mut Desktop, r: Rect, fallback: &str, expected: &str) -> bool {
    let count = |h: &Desktop, s: &str| {
        h.all(Role::Label)
            .into_iter()
            .filter(|e| e.name() == Some(s))
            .count()
    };
    let (before, other) = (count(h, expected), count(h, fallback));
    hover(h, r);
    let matched = count(h, expected) > before;
    assert!(
        matched || count(h, fallback) > other,
        "neither {expected} nor {fallback} displayed on hover"
    );
    matched
}
fn diff_tip(glyph: &str, english: &str, expected: &str) -> bool {
    let (_ws, mut h) = support::workspace();
    localize(&mut h);
    h.app
        .open_synthetic_diff_tab_for_test("a.txt", "left\n", "right\n");
    h.frame();
    h.settle();
    let area = h.app.last_layout.editor_rect;
    let action = support::label(&h, area, &icon(glyph));
    tip_label(&mut h, action, english, expected)
}

#[test]
fn hover_actions_diff_previous_change_fallback() {
    assert!(diff_tip("arrow-up", "Previous Change", "Previous Change"));
}
#[test]
#[ignore = "explicit difference suite"]
fn hover_actions_diff_next_change_localized() {
    assert!(
        diff_tip("arrow-down", "Next Change", "Następna zmiana"),
        "[RK-9003] Next Change tooltip did not use Następna zmiana from the Polish editor catalog"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn hover_actions_explorer_new_file_localized() {
    let (_ws, mut h) = support::workspace();
    localize(&mut h);
    let r = h.app.explorer_panes.stack.header_rects[0];
    h.move_to((r.x + 60., center(r).1));
    h.settle();
    let button = support::label(&h, r, &icon("new-file"));
    assert!(
        tip_label(&mut h, button, "New File...", "Nowy plik..."),
        "[RK-9004] Explorer New File tooltip did not use Nowy plik... from the Polish catalog"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn hover_actions_problems_localized() {
    let mut h = support::sample();
    localize(&mut h);
    h.app.execute_command(CommandId::VIEW_PROBLEMS);
    h.frame();
    h.settle();
    let area = h.app.last_layout.panel_rect.unwrap();
    let tab = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            matches!(e.name(), Some("Problems" | "Problemy"))
                && area.contains(e.center().0, e.center().1)
        })
        .unwrap()
        .rect();
    assert!(
        tip_label(&mut h, tab, "Problems", "Problemy"),
        "[RK-9005] Problems tooltip did not use Problemy from the Polish markers catalog"
    );
}
fn keybinding_title(bound: bool) -> bool {
    let mut h = support::sample();
    localize(&mut h);
    h.app.open_keybindings_editor();
    h.frame();
    h.settle();
    let cmd = if bound {
        "editor.action.clipboardCopyAction"
    } else {
        "workbench.action.clearCommandHistory"
    };
    h.type_text(cmd);
    h.advance(Duration::from_millis(500));
    h.frame();
    h.settle();
    let row = &h.app.keybindings_editor.rows[0];
    assert_eq!(row.command.0, cmd);
    assert_eq!(row.chord.is_some(), bound);
    let hit = h.find(Role::Label, &row.title).unwrap().center();
    h.move_to(hit);
    h.frame();
    h.settle();
    let (glyph, fallback, expected) = if bound {
        ("edit", "Change Keybinding", "Zmień")
    } else {
        ("add", "Add Keybinding", "Dodaj")
    };
    let pencil = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name() == Some(&icon(glyph))
                && (e.center().1 - hit.1).abs() < 10.
                && e.center().0 < hit.0
        })
        .unwrap()
        .rect();
    tip_label(&mut h, pencil, fallback, expected)
}
#[test]
#[ignore = "explicit difference suite"]
fn hover_actions_change_keybinding_localized() {
    assert!(
        keybinding_title(true),
        "[RK-9006] a bound shortcut showed Change Keybinding instead of Zmień"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn hover_actions_add_keybinding_localized() {
    assert!(
        keybinding_title(false),
        "[RK-9007] an unbound shortcut showed Add Keybinding instead of Dodaj"
    );
}

// Use the brightest RGB components in the ink box. A matched white
// reference run on the same black card checks font coverage independently.
fn peak(h: &mut Desktop, r: Rect) -> [u8; 3] {
    let snap = h.snapshot();
    let mut rgb = [0; 3];
    for y in r.y.ceil() as usize..r.bottom().floor() as usize {
        for x in r.x.ceil() as usize..r.right().floor() as usize {
            let pixel = snap.pixels[y * snap.width as usize + x];
            for (channel, shift) in rgb.iter_mut().zip([16, 8, 0]) {
                *channel = (*channel).max((pixel >> shift) as u8);
            }
        }
    }
    rgb
}
fn hover_color(custom: bool) -> ([u8; 3], [u8; 3]) {
    let ws = fixture();
    let mut h = lsp(&ws, "[MMMMMMMM](https://example.com)\n\nMMMMMMMMM");
    let mut colors = json!({"quickInput.background":"#000000","quickInput.foreground":"#ffffff","textLink.foreground":"#123456"});
    if custom {
        colors["editorHoverWidget.linkForeground"] = json!("#abcdef");
    } else {
        colors["textLink.activeForeground"] = json!("#654321");
    }
    h.app
        .apply_settings_jsonc(
            Some(&json!({"workbench.colorCustomizations":colors}).to_string()),
            None,
        )
        .unwrap();
    assert_eq!(
        h.app.active_theme().colors.text_link_fg.to_rgb_u32(),
        0x123456
    );
    h.frame();
    h.settle();
    let link = show(&mut h, "MMMMMMMM", false);
    let reference = visible(&h, "MMMMMMMMM").unwrap();
    let white = peak(&mut h, reference);
    assert_eq!(
        white, [255; 3],
        "white reference on the same card lacks opaque pixels"
    );
    let normal = peak(&mut h, link);
    h.move_to(center(link));
    h.frame();
    h.settle();
    assert_eq!(visible(&h, "MMMMMMMM").unwrap(), link);
    let active = peak(&mut h, link);

    (normal, active)
}
#[test]
#[ignore = "explicit difference suite"]
fn hover_actions_link_colors_without_override() {
    let r = hover_color(false);
    assert!(
        r == ([0x12, 0x34, 0x56], [0x65, 0x43, 0x21]),
        "[RK-9008] rendered markdown link did not use #123456 at rest and #654321 under the pointer"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn hover_actions_link_colors_with_override() {
    let r = hover_color(true);
    assert!(
        r == ([0xab, 0xcd, 0xef], [0xab, 0xcd, 0xef]),
        "[RK-9009] editorHoverWidget.linkForeground did not paint the link #abcdef before and during hover"
    );
}

// Git pretty-format fields and the shortstat line are the input, rather
// than an externally assembled tooltip or a pre-rendered markdown result.
fn history(line: &str) -> (Fixture, Desktop, Rect) {
    use rscode_workbench::{begin_scm_graph_geom_capture, take_scm_graph_geom_capture};
    use rscode_workspace::{
        GitHistorySnapshot, GitScmSnapshot, assign_swimlanes, parse_git_log_output,
    };
    let (tmp, mut h) = support::workspace();
    h.app.execute_command(CommandId::VIEW_SCM);
    let worker = rscode_workspace::GitScmWorker::open(tmp.0.clone(), Box::new(|| {})).unwrap();
    worker.set_autorefresh(false);
    h.app.attach_git_scm_worker(worker);
    h.app.scm_view_mut().set_snapshot(GitScmSnapshot {
        branch: Some("main".into()),
        ..Default::default()
    });
    let mut commits = parse_git_log_output(line.as_bytes(), Some("abc1234"));
    let max_lanes = assign_swimlanes(&mut commits);
    h.app.scm_view_mut().set_history(GitHistorySnapshot {
        commits,
        head_hash: Some("abc1234".into()),
        max_lanes,
    });
    h.frame();
    h.frame();
    begin_scm_graph_geom_capture();
    h.frame();
    let row = take_scm_graph_geom_capture().commit_rows[0];
    assert!(
        !h.all(Role::Label)
            .into_iter()
            .any(|e| e.name() == Some("abc1234") && e.rect().x > row.right())
    );
    hover(&mut h, row);
    (tmp, h, row)
}

#[test]
fn hover_actions_git_author_date_and_short_stats() {
    let (_tmp, h, row) = history(
        "abc1234\x1f\x1fAna\x1f1796839200\x1f\x1fFix the cursor\x002 days ago (December 9, 2026 at 6:00 PM)\0Fix the cursor\n\0\n 3 files changed, 12 insertions(+), 4 deletions(-)\n",
    );
    let field = |name: &str| {
        h.all(Role::Label)
            .into_iter()
            .find(|e| e.name() == Some(name) && e.rect().x > row.right())
            .unwrap_or_else(|| panic!("missing {name} in history hover"))
            .rect()
    };
    let author = field("Ana");
    let date = field("2 days ago (December 9, 2026 at 6:00 PM)");
    let subject = field("Fix the cursor");
    let stats = field("3 files changed, 12 insertions(+), 4 deletions(-)");
    let hash = field("abc1234");
    assert_eq!(center(author).1, center(date).1);
    assert!(author.right() <= date.x);
    assert!(date.bottom() <= subject.y && subject.bottom() <= stats.y && stats.bottom() <= hash.y);
}
