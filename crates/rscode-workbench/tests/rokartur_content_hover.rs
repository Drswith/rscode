//! Content, debug and workbench hover ports from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_lsp::{LanguageServerSpec, LspSupervisor};
use rscode_syntax::LanguageId;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform, WhenContext};
use std::{fs, path::Path, time::Duration};
use support::{Desktop, Fixture, caret, center, desktop, fixture, icon, label, wait_for};

// A real local LSP connection. The protocol handler returns only the test's markdown.
const SERVER: &str = r#"
import json,sys,pathlib
body=pathlib.Path('reply.md').read_text(encoding='utf-8')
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
    if body=='problems' and msg['method']=='textDocument/didOpen':
        uri=msg['params']['textDocument']['uri']
        diags=[dict(severity=1,message='bad',range={'start':dict(line=n,character=0),'end':dict(line=n,character=1)}) for n in (0,1)]
        packet=json.dumps(dict(jsonrpc='2.0',method='textDocument/publishDiagnostics',params=dict(uri=uri,diagnostics=diags))).encode()
        sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(packet)+packet)
        sys.stdout.buffer.flush()
    if 'id' not in msg: continue
    result=None
    if msg['method']=='initialize': result={'capabilities':{'textDocumentSync':1,'hoverProvider':True}}
    if msg['method']=='textDocument/hover':
        result={'contents':{'kind':'markdown','value':body if msg['params']['textDocument']['uri'].endswith('a.rs') else 'right editor'}}
        if body=='short': result['canIncreaseVerbosity']=True
    packet=json.dumps(dict(jsonrpc='2.0',id=msg['id'],result=result)).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(packet)+packet)
    sys.stdout.buffer.flush()
"#;
fn provider(contents: &str, reply: &str) -> (Fixture, Desktop) {
    let tmp = fixture();
    let root = &tmp.0;
    fs::write(root.join("a.rs"), contents).unwrap();
    fs::write(root.join("b.rs"), "first\nsecond\nthird").unwrap();
    let url = rscode_lsp::path_to_uri(&root.join("b.rs")).unwrap();
    fs::write(
        root.join("reply.md"),
        reply.replace("FILE_URI", url.as_str()),
    )
    .unwrap();
    let spec = LanguageServerSpec::new(
        LanguageId::Rust,
        if cfg!(windows) { "python" } else { "python3" },
        vec![
            "-I".into(),
            "-S".into(),
            "-u".into(),
            "-c".into(),
            SERVER.into(),
        ],
    );
    let mut a = WorkbenchApp::with_platform(vec![root.clone()], Platform::MacOs);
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
    (tmp, h)
}
fn show(h: &mut Desktop) {
    h.app.execute_command(CommandId::SHOW_HOVER);
    assert!(h.app.hover_card().pending_req_id.is_some());
    wait_for(h, |a| {
        a.hover_card().open && a.hover_card().pending_req_id.is_none()
    });
    h.frame();
    h.settle();
}
fn editor_focus(h: &Desktop) -> bool {
    h.app.when_context().contains(WhenContext::EDITOR_FOCUS)
}
fn find(h: &Desktop, caption: &str) -> Option<Rect> {
    h.all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(caption))
        .map(|e| e.rect())
}
// The second invocation requests focus. RK-2901 checks that distinct precondition.
// Visibility-only assertions do not claim that RSCode actually transferred focus.
fn twice() -> (Fixture, Desktop) {
    let (ws, mut h) = provider("text\nsecond", "some docs");
    show(&mut h);
    assert!(editor_focus(&h));
    show(&mut h);
    assert!(find(&h, "some docs").is_some());
    (ws, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn showing_the_hover_again_focuses_it() {
    let (_ws, h) = twice();
    assert!(
        !editor_focus(&h),
        "[RK-2901] Running Show Hover twice should transfer focus from the editor to the hover"
    );
}
#[test]
fn escape_in_the_hover_hides_it_and_focuses_the_editor() {
    let (_ws, mut h) = twice();
    h.key(Key::Escape);
    h.frame();
    h.settle();
    assert!(!h.app.hover_card().open && find(&h, "some docs").is_none() && editor_focus(&h));
}
#[test]
#[ignore = "explicit difference suite"]
fn a_click_in_the_text_hides_a_focused_hover() {
    let (_ws, mut h) = twice();
    h.click_at(center(h.app.active_tab_view().unwrap().last_rect));
    h.settle();
    assert!(
        !h.app.hover_card().open && editor_focus(&h),
        "[RK-2902] A click in the text should dismiss the hover and return focus to the editor"
    );
}
#[test]
fn a_focused_hover_stays_while_the_mouse_moves_over_the_text() {
    let (_ws, mut h) = provider("text\nsecond", "some docs");
    h.app
        .apply_settings_jsonc(Some(r#"{"editor.hover.sticky":false}"#), None)
        .unwrap();
    show(&mut h);
    show(&mut h);
    h.move_to(center(h.app.active_tab_view().unwrap().last_rect));
    h.advance(Duration::from_secs(1));
    assert!(h.app.hover_card().open && find(&h, "some docs").is_some());
}
#[test]
fn a_focused_hover_stays_when_the_mouse_leaves_the_editor() {
    let (_ws, mut h) = twice();
    let r = h.app.active_tab_view().unwrap().last_rect;
    h.move_to(center(r));
    h.move_to((r.x, r.y - 10.));
    h.settle();
    assert!(h.app.hover_card().open && find(&h, "some docs").is_some());
}
#[test]
#[ignore = "explicit difference suite"]
fn a_scroll_of_the_editor_hides_its_hover() {
    let (_ws, mut h) = provider(&"text\n".repeat(500), "docs");
    show(&mut h);
    let r = h.app.active_tab_view().unwrap().last_rect;
    h.scroll_at(center(r), 0., 40.);
    h.settle();
    assert!(h.app.active_tab_view().unwrap().scroll_y > 0.);
    assert!(
        !h.app.hover_card().open,
        "[RK-2903] A 40px scroll of the editor left its hover open"
    );
}
#[test]
fn terminal_output_keeps_the_editor_s_hover() {
    let (_ws, mut h) = provider("text", "docs");
    h.app.execute_command(CommandId::TOGGLE_PANEL);
    h.settle();
    assert!(h.app.panel_visible && h.app.active_terminal().unwrap().child_pid().is_none());
    show(&mut h);
    for text in ["first\r\n", "second\r\n", "third\r\n"] {
        h.app
            .active_terminal_mut()
            .unwrap()
            .feed_output(text.as_bytes());
        h.frame();
        h.settle();
        assert!(h.app.hover_card().open && find(&h, "docs").is_some());
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn the_keys_scroll_a_focused_hover() {
    let body = (0..80)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n\n");
    let (_ws, mut h) = provider("text\nsecond", &body);
    show(&mut h);
    show(&mut h);
    let first = find(&h, "line 0").unwrap();
    h.key(Key::Down);
    h.settle();
    let moved = find(&h, "line 0").is_some_and(|r| r.y < first.y);
    assert!(
        moved,
        "[RK-2904] Down should scroll a long hover by a line after Show Hover twice"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_copy_button_copies_the_part_and_announces_it() {
    let (_ws, mut h) = provider("text", "some **docs**");
    show(&mut h);
    let docs = find(&h, "docs").unwrap();
    let button = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(icon("copy").as_str()) && (e.rect().y - docs.y).abs() < 24.)
        .map(|e| e.rect());
    assert!(
        button.is_some(),
        "[RK-2905] The rendered markdown hover has no per-part Copy button"
    );
    let frame = h.click_at(center(button.unwrap()));
    assert_eq!(frame.clipboard.as_deref(), Some("some docs"));
}
#[test]
#[ignore = "explicit difference suite"]
fn a_click_on_a_markdown_file_link_goes_to_its_position() {
    let (_ws, mut h) = provider("text", "[Follow the link](FILE_URI#L2,1)");
    show(&mut h);
    h.click_at(center(label(
        &h,
        h.app.last_layout.bounds,
        "Follow the link",
    )));
    h.settle();
    let t = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert!(
        t.rel_path == Path::new("b.rs"),
        "[RK-2906] Clicking a markdown file link with #L2,1 did not open its target"
    );
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .selections()
            .primary()
            .head,
        6
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn middle_click_on_a_markdown_file_link_opens_it_in_the_modal_editor() {
    let (_ws, mut h) = provider("text", "[Follow the link](FILE_URI)");
    show(&mut h);
    h.middle_click_at(center(label(
        &h,
        h.app.last_layout.bounds,
        "Follow the link",
    )));
    h.settle();
    assert!(
        h.all(Role::Label)
            .into_iter()
            .any(|e| e.name() == Some("b.rs")
                && h.app
                    .last_layout
                    .editor_rect
                    .contains(e.center().0, e.center().1))
            || h.app
                .active_buffer_entry()
                .unwrap()
                .buffer
                .text()
                .contains("second"),
        "[RK-2907] Middle-clicking a markdown hover file link did not display the target document"
    );
}
fn split_hover() -> (Fixture, Desktop, (f32, f32), f32) {
    let (ws, mut h) = provider("fn test() {}", "docs");
    let first = caret(&h);
    h.key(Key::Right);
    h.settle();
    let advance = caret(&h).x - first.x;
    let at = (first.x + 4. * advance, first.y + first.h * 0.5);
    assert!(h.app.open_file(Path::new("b.rs"), false));
    h.app.execute_command(CommandId::MOVE_EDITOR_RIGHT_GROUP);
    h.settle();
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    let active = h.app.editor_groups.active_group_id;
    assert!(
        !h.app
            .active_tab_view()
            .unwrap()
            .last_rect
            .contains(at.0, at.1)
    );
    h.move_to(at);
    // Dwell uses std::time::Instant, so a virtual clock step cannot replace elapsed time.
    std::thread::sleep(Duration::from_millis(350));
    h.move_to(at);
    if h.app.hover_card().pending_req_id.is_some() {
        wait_for(&mut h, |a| a.hover_card().pending_req_id.is_none());
    }
    assert_eq!(h.app.editor_groups.active_group_id, active);
    let hover = h.app.hover_card();
    assert!(hover.open && hover.char_idx == Some(3));
    assert!(find(&h, "docs").is_some(), "expected a.rs hover");
    (ws, h, at, advance)
}

#[test]
#[ignore = "explicit difference suite"]
fn the_mouse_over_another_groups_editor_shows_its_hover() {
    let (_ws, mut h, _, _) = split_hover();
    h.move_to((3., 4.));
    h.advance(Duration::from_secs(1));
    h.settle();
    assert!(
        !h.app.hover_card().open,
        "[RK-2908] Leaving the inactive editor should dismiss its hover"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_move_for_an_editor_closed_since_the_last_frame_does_nothing() {
    let (_ws, mut h, at, advance) = split_hover();
    let left = h.app.editor_groups.leaf_ids()[0];
    assert!(h.app.editor_groups.focus_group(left));
    h.app.execute_command(CommandId::CLOSE_ACTIVE_EDITOR);
    h.move_to((at.0 + advance / 4., at.1));
    h.advance(Duration::from_secs(1));
    h.settle();
    assert!(
        !h.app.hover_card().open && h.app.hover_card().pending_req_id.is_none(),
        "[RK-2909] Moving before the next frame after closing an editor left a stale hover or request"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn the_hover_position_is_the_nearer_edge_of_a_tab() {
    use rscode_workbench::{
        EditorHitTarget, EditorLayout, editor_canvas::hit_test_editor_point_with_options,
    };
    let h = support::editor("\tvalue\n");
    let layout = EditorLayout::compute(2, 8.);
    let buf = &h.app.active_buffer_entry().unwrap().buffer;
    let edges = [1., 3., 4.2].map(|x| {
        match hit_test_editor_point_with_options(
            buf,
            &layout,
            &[],
            &[],
            0.,
            0.,
            layout.code_origin_x + x * layout.cell_w,
            layout.pad_top + 4.,
            4,
            None,
        ) {
            EditorHitTarget::Text { char_idx } => Some(char_idx),
            _ => None,
        }
    });
    assert!(
        edges == [Some(0), Some(1), Some(1)],
        "[RK-2910] Expected hover tab edges 0, 1, 1, got {edges:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn without_hover_evaluation_the_value_comes_from_the_scopes() {
    use rscode_dap::{DapScope, DapStackFrame, DapVariable};
    use rscode_workbench::DebugSessionStatus;
    let mut h = support::sample();
    h.app.open_memory_buffer(
        "test.js".into(),
        "function f(obj) {\n  return obj.b + missing;\n}\n",
        false,
    );
    h.settle();
    let d = h.app.debug_state_mut();
    d.status = DebugSessionStatus::Stopped;
    d.stopped_thread_id = Some(1);
    d.call_stack = vec![DapStackFrame {
        id: 9,
        name: "f".into(),
        source: Some("test.js".into()),
        line: 2,
        col: 10,
    }];
    d.call_stack_labels = vec!["test.js:2".into()];
    d.scopes = vec![
        DapScope {
            name: "Local".into(),
            variables_ref: 4,
            expensive: false,
        },
        DapScope {
            name: "Global".into(),
            variables_ref: 5,
            expensive: true,
        },
    ];
    for (reference, name, value, child) in [(4, "obj", "Object", 6), (6, "b", "2", 0)] {
        d.variables_by_ref.insert(
            reference,
            vec![DapVariable {
                name: name.into(),
                value: value.into(),
                var_type: None,
                variables_ref: child,
            }],
        );
    }
    assert_eq!(d.active_frame_id(), Some(9));
    h.app.goto_line_in_active_tab(2, Some(15));
    h.settle();
    let area = h.app.active_tab_view().unwrap().last_rect;
    let count = |h: &Desktop| {
        h.all(Role::Label)
            .into_iter()
            .filter(|e| e.name() == Some("2") && area.contains(e.center().0, e.center().1))
            .count()
    };
    let before = count(&h);
    h.app
        .execute_command(CommandId("editor.debug.action.showDebugHover"));
    h.frame();
    h.settle();
    assert!(
        count(&h) > before,
        "[RK-2911] Show Debug Hover on obj.b did not display the cached Local scope value 2 in the stopped editor"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_panel_tab_hover_appends_the_badge_description() {
    let (_ws, mut h) = provider("a\nb\n", "problems");
    wait_for(&mut h, |a| a.diagnostics().counts().errors == 2);
    h.app
        .execute_command(CommandId("workbench.actions.view.problems"));
    h.frame();
    h.settle();
    let panel = h.app.last_layout.panel_rect.unwrap();
    let at = center(label(&h, panel, "Problems"));
    h.move_to(at);
    h.frame();
    h.advance(Duration::from_secs(2));
    h.frame();
    assert!(rscode_workbench::vsc_ui::active_tooltip_id().is_some());
    let shown = h
        .all(Role::Label)
        .into_iter()
        .any(|e| e.name().is_some_and(|s| s.ends_with("Total 2 Problems")));
    assert!(
        shown,
        "[RK-2912] Problems hover with two LSP errors did not append Total 2 Problems"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn focusing_a_hover_of_one_part_focuses_the_part() {
    let (_ws, h) = twice();
    let focus = h.focused().and_then(|e| e.name().map(str::to_owned));
    assert!(
        focus.as_deref() == Some("some docs") && !editor_focus(&h),
        "[RK-2913] A one-part hover did not focus its sole part after a second invocation"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_verbosity_actions_ask_the_provider_for_a_more_verbose_hover() {
    let (_ws, mut h) = provider("text", "short");
    show(&mut h);
    let r = find(&h, "short").unwrap();
    let minus = h
        .all(Role::Label)
        .into_iter()
        .any(|e| e.name() == Some(icon("remove").as_str()) && (e.rect().y - r.y).abs() < 24.);
    assert!(
        minus,
        "[RK-2914] The displayed hover is missing its decrease-verbosity control"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_accessible_view_reads_the_focused_hover_part() {
    let (_ws, mut h) = provider("text", "first part\n\nshort");
    show(&mut h);
    show(&mut h);
    assert!(find(&h, "short").is_some());
    for _ in 0..5 {
        h.key(Key::Tab);
        h.settle();
    }
    h.app
        .execute_command(CommandId("editor.action.accessibleView"));
    h.frame();
    h.settle();
    let focus = h.focused().and_then(|e| e.name().map(str::to_owned));
    assert!(
        focus.is_some_and(|v| v.contains("short")),
        "[RK-2915] Accessible View did not expose the hover text as the focused content"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_tall_hover_above_a_line_sits_flush_with_the_line() {
    let docs = (1..=30)
        .map(|n| format!("paragraph {n} {}", "lorem ipsum ".repeat(6)))
        .collect::<Vec<_>>()
        .join("\n\n");
    let (_ws, mut h) = provider(&"line\n".repeat(40), &docs);
    h.app.goto_line_in_active_tab(21, Some(1));
    h.settle();
    let anchor = caret(&h).y;
    show(&mut h);
    let rows = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| e.name().is_some_and(|s| s.starts_with("paragraph ")))
        .map(|e| e.rect())
        .collect::<Vec<_>>();
    assert!(!rows.is_empty());
    assert!(
        rows.iter().all(|r| r.bottom() <= anchor),
        "[RK-2916] Rendered tall hover text overlaps or extends below the anchored line instead of fitting above it"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_hover_wider_than_the_window_keeps_clear_of_both_window_edges() {
    let (_ws, mut h) = provider("text", &"lorem ipsum ".repeat(200));
    h.resize(600, 900);
    h.frame();
    h.settle();
    show(&mut h);
    let first = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name().is_some_and(|s| s.starts_with("lorem ipsum")))
        .unwrap();
    // The card border and content padding account for 1px + 8px.
    assert!(
        (first.rect().x - 9. - 15.).abs() <= 0.5,
        "[RK-2917] At 600px the wide hover does not start 15px from the left edge"
    );
}
#[test]
fn a_hovered_status_item_is_outlined_and_its_icons_take_the_hover_foreground() {
    let mut h = support::sample();
    h.app.colors.status_bar_item_hover_fg = rscode_theme::Rgba8::rgb(0xff0000);
    h.frame();
    h.settle();
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    let [error, warn] = ["error", "warning"].map(|id| label(&h, bar, &icon(id)));
    let red = |h: &mut Desktop, r: Rect| {
        let frame = h.snapshot();
        (r.y as usize..r.bottom() as usize).any(|y| {
            (r.x as usize..r.right() as usize).any(|x| {
                let p = frame.pixels[y * frame.width as usize + x];
                ((p >> 16) & 255) > 180 && ((p >> 8) & 255) < 60 && (p & 255) < 60
            })
        })
    };
    for r in [error, warn] {
        assert!(!red(&mut h, r));
    }
    h.move_to(center(error));
    h.frame();
    h.settle();
    for r in [error, warn] {
        assert!(
            red(&mut h, r),
            "A hovered Problems status icon does not use the requested red hover foreground"
        );
    }
    h.key(Key::Right);
    h.settle();
    for r in [error, warn] {
        assert!(
            red(&mut h, r),
            "A key press cleared the status icon hover foreground"
        );
    }
}

#[path = "rokartur/hover_extra.rs"]
mod hover_extra;
