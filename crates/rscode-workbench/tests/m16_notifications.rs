//! M16 integration tests for Global Notifications Center, Status Bar Bell &
//! Floating Progress Toast Stack (`DRS-327`, `ADR-0005` Decision E).

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui::{Context, Offscreen, Rect, Theme};
use cpui_test::{Harness, Role, Setup};
use lsp_types::MessageType;
use rscode_lsp::{LanguageServerSpec, LspProgressValue, LspServerId, LspSupervisor};
use rscode_syntax::LanguageId;
use rscode_workbench::WorkbenchApp;
use rscode_workbench::notifications::{
    CMD_CLEAR_ALL, CMD_SHOW_LIST, CMD_TOGGLE_DND, MAX_VISIBLE_TOASTS, NotificationProgress,
    NotificationSeverity, NotificationSource, TOAST_INSET_PX, extract_file_links,
};
use rscode_workbench::vsc_ui::{
    NOTIFICATIONS_CENTER_WIDTH, NOTIFICATION_TOAST_WIDTH, STATUS_BAR_HEIGHT,
};

fn rect_center(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rscode-m16-notifications-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn mock_lsp_python_script() -> &'static str {
    r#"
import json, os, sys

out_path = os.environ["MOCK_LSP_RESPONSE_FILE"]

def read_msg():
    content_len = 0
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        s = line.decode("ascii", errors="ignore").strip()
        if not s:
            break
        if s.lower().startswith("content-length:"):
            content_len = int(s.split(":", 1)[1].strip())
    if content_len <= 0:
        return None
    body = sys.stdin.buffer.read(content_len)
    return json.loads(body.decode("utf-8"))

def send_msg(obj):
    raw = json.dumps(obj).encode("utf-8")
    sys.stdout.buffer.write(f"Content-Length: {len(raw)}\r\n\r\n".encode("ascii"))
    sys.stdout.buffer.write(raw)
    sys.stdout.buffer.flush()

sent_events = False
while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get("method")
    if method == "initialize":
        send_msg({
            "jsonrpc": "2.0",
            "id": msg["id"],
            "result": {"capabilities": {"positionEncoding": "utf-8"}}
        })
    elif method == "initialized" and not sent_events:
        sent_events = True
        send_msg({
            "jsonrpc": "2.0",
            "method": "$/progress",
            "params": {
                "token": "idx-1",
                "value": {"kind": "begin", "title": "Indexing workspace", "message": "scanning", "percentage": 25}
            }
        })
        send_msg({
            "jsonrpc": "2.0",
            "method": "$/progress",
            "params": {
                "token": "idx-1",
                "value": {"kind": "report", "message": "halfway", "percentage": 60}
            }
        })
        send_msg({
            "jsonrpc": "2.0",
            "id": 9001,
            "method": "window/showMessageRequest",
            "params": {
                "type": 2,
                "message": "Cargo.toml changed in workspace. Reload?",
                "actions": [{"title": "Reload"}, {"title": "Ignore"}]
            }
        })
    elif "id" in msg and msg["id"] == 9001:
        with open(out_path, "w", encoding="utf-8") as f:
            json.dump(msg, f)
        send_msg({
            "jsonrpc": "2.0",
            "method": "$/progress",
            "params": {
                "token": "idx-1",
                "value": {"kind": "end", "message": "Indexing complete"}
            }
        })
    elif method == "shutdown":
        send_msg({"jsonrpc": "2.0", "id": msg["id"], "result": None})
    elif method == "exit":
        break
"#
}

fn make_setup() -> (Setup, rscode_workbench::WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    (setup, kinds)
}

#[test]
fn lsp_progress_and_show_message_request_roundtrip_and_dismiss() {
    let dir = temp_dir("lsp-roundtrip");
    let script_path = dir.join("mock_lsp.py");
    let resp_path = dir.join("lsp_response.json");
    let main_rs = dir.join("main.rs");
    fs::write(&script_path, mock_lsp_python_script()).expect("write mock lsp");
    fs::write(&main_rs, "fn main() {}\n").expect("write main.rs");

    let py = if cfg!(windows) { "python" } else { "python3" };
    let program;
    let args: Vec<String>;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let env_wrapper = format!(
            "#!/bin/sh\nexport MOCK_LSP_RESPONSE_FILE=\"{}\"\nexec {} \"{}\"\n",
            resp_path.display(),
            py,
            script_path.display()
        );
        let sh_path = dir.join("run_mock_lsp.sh");
        fs::write(&sh_path, &env_wrapper).expect("write wrapper");
        let mut perms = fs::metadata(&sh_path).expect("meta").permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&sh_path, perms).expect("chmod");
        program = sh_path.to_string_lossy().into_owned();
        args = Vec::new();
    }
    #[cfg(not(unix))]
    {
        program = py.to_owned();
        args = vec![script_path.to_string_lossy().into_owned()];
    }

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(vec![dir.clone()]);
    app.set_font_kinds(kinds);

    let sup = LspSupervisor::with_specs(
        dir.clone(),
        vec![LanguageServerSpec::new(LanguageId::Rust, program, args)],
        Box::new(|| {}),
    );
    app.attach_lsp_supervisor(sup);
    assert!(app.open_file(std::path::Path::new("main.rs"), false));

    let mut harness = Harness::with(setup, app);

    // Wait for $/progress begin+report and window/showMessageRequest toast.
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        harness.app.poll_background_updates();
        harness.frame();
        let has_req = harness
            .app
            .notifications
            .items
            .iter()
            .any(|n| n.message.contains("Cargo.toml changed"));
        let has_prog = harness
            .app
            .notifications
            .items
            .iter()
            .any(|n| n.progress == NotificationProgress::Determinate(60));
        if has_req && has_prog {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }

    let req_item = harness
        .app
        .notifications
        .items
        .iter()
        .find(|n| n.message.contains("Cargo.toml changed"))
        .expect("showMessageRequest toast must be present");
    assert_eq!(req_item.actions.len(), 2);
    assert_eq!(req_item.actions[0].label, "Reload");
    assert_eq!(req_item.actions[1].label, "Ignore");
    assert_eq!(req_item.source_footer, "Source: rust-analyzer");
    let req_id = req_item.id;

    let prog_item = harness
        .app
        .notifications
        .items
        .iter()
        .find(|n| n.progress_key.is_some())
        .expect("progress toast must be present");
    assert_eq!(prog_item.progress, NotificationProgress::Determinate(60));
    assert_eq!(prog_item.progress_message.as_deref(), Some("halfway"));

    // Settle layout so `Response::rect()` reflects the final frame bounds before clicking.
    harness.frame();
    harness.frame();
    let (_, req_rect) = harness
        .app
        .notifications
        .rects
        .toast_rects
        .iter()
        .find(|(id, _)| *id == req_id)
        .copied()
        .expect("rendered toast rect for showMessageRequest");
    assert!(
        (req_rect.w - NOTIFICATION_TOAST_WIDTH).abs() <= 1.0,
        "toast width must be 420px, got {req_rect:?}"
    );
    assert!(
        (req_rect.x + req_rect.w - (1280.0 - TOAST_INSET_PX)).abs() <= 1.5,
        "toast right edge must be 8px inset, got {req_rect:?}"
    );

    // Click the first action button ("Reload").
    let (_, _, btn_rect) = harness
        .app
        .notifications
        .rects
        .action_rects
        .iter()
        .find(|(id, a_idx, _)| *id == req_id && *a_idx == 0)
        .copied()
        .expect("Reload action button rect");
    assert!(btn_rect.w > 0.0 && btn_rect.h > 0.0, "Reload button rect must be laid out: {btn_rect:?}");
    harness.click_at(rect_center(btn_rect));
    harness.frame();

    // Toast must be dismissed immediately.
    assert!(
        !harness.app.notifications.items.iter().any(|n| n.id == req_id),
        "clicked showMessageRequest toast must be dismissed (req_rect={req_rect:?}, btn_rect={btn_rect:?})"
    );

    // Verify mock LSP server received the JSON-RPC response and sent $/progress end.
    let resp_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < resp_deadline {
        harness.app.poll_background_updates();
        if resp_path.is_file() {
            let progress_done = harness
                .app
                .notifications
                .items
                .iter()
                .all(|n| n.progress == NotificationProgress::None);
            if progress_done {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }

    let raw = fs::read_to_string(&resp_path).expect("mock server must receive JSON-RPC response");
    let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid JSON response");
    assert_eq!(parsed["id"], 9001);
    assert_eq!(parsed["result"]["title"], "Reload");
    assert!(
        harness
            .app
            .notifications
            .items
            .iter()
            .all(|n| n.progress == NotificationProgress::None),
        "$/progress end must clear active progress bar"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn collapse_archives_to_center_dnd_suppresses_info_and_clear_all_resets_bell() {
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    assert!(app.commands.resolve_id(CMD_SHOW_LIST.0).is_some());
    assert!(app.commands.resolve_id(CMD_CLEAR_ALL.0).is_some());
    assert!(app.commands.resolve_id(CMD_TOGGLE_DND.0).is_some());
    app.set_font_kinds(kinds);

    let mut harness = Harness::with(setup, app);
    harness.frame();
    assert_eq!(harness.app.notifications.bell_icon_name(), "bell");
    assert_eq!(harness.app.notifications.bell_tooltip(), "No Notifications");

    // Push an Info notification -> visible toast & bell-dot.
    let n1 = harness.app.route_lsp_show_message(
        LspServerId(1),
        LanguageId::Rust,
        MessageType::INFO,
        "Check src/main.rs:12:4 for details".to_owned(),
    );
    let links = extract_file_links("Check src/main.rs:12:4 for details");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].line_1, 12);
    assert_eq!(links[0].col_1, 4);

    // Two frames so `Response::rect()` caches the laid-out position of the new toast.
    harness.frame();
    harness.frame();
    assert_eq!(harness.app.notifications.bell_icon_name(), "bell-dot");
    assert_eq!(harness.app.notifications.bell_tooltip(), "1 New Notifications");
    assert!(harness.app.notifications.has_visible_toasts());

    // Click collapse `∨` chevron on the toast -> archives in Center, keeps unread & bell-dot.
    let (_, col_rect) = harness
        .app
        .notifications
        .rects
        .collapse_rects
        .iter()
        .find(|(id, _)| *id == n1)
        .copied()
        .expect("collapse chevron rect");
    assert!(col_rect.w > 0.0 && col_rect.h > 0.0, "collapse rect must be laid out: {col_rect:?}");
    harness.click_at(rect_center(col_rect));
    harness.frame();
    assert!(
        !harness.app.notifications.has_visible_toasts(),
        "collapse must archive toast (col_rect={col_rect:?}, items={:?})",
        harness.app.notifications.items.len()
    );
    assert_eq!(harness.app.notifications.items.len(), 1);
    assert!(harness.app.notifications.items[0].unread);
    assert_eq!(harness.app.notifications.bell_icon_name(), "bell-dot");

    // Toggle Do Not Disturb via command.
    harness.app.execute_command(CMD_TOGGLE_DND);
    harness.frame();
    assert!(harness.app.notifications.do_not_disturb);
    assert_eq!(harness.app.notifications.bell_icon_name(), "bell-slash-dot");

    // New Info notification is silently routed to Center without popping a Toast.
    let _n2 = harness.app.route_extension_message(
        "Demo Ext",
        NotificationSeverity::Info,
        "Silent update ready".to_owned(),
    );
    harness.frame();
    assert!(
        !harness.app.notifications.has_visible_toasts(),
        "DND must suppress non-urgent Info toast"
    );
    assert_eq!(harness.app.notifications.items.len(), 2);
    assert_eq!(harness.app.notifications.unread_count(), 2);

    // Urgent Error still pops a Toast even in DND mode.
    harness.app.route_git_error("git push rejected".to_owned());
    harness.frame();
    assert!(
        harness.app.notifications.has_visible_toasts(),
        "Error notification must bypass DND suppression"
    );

    // Show Notifications Center via command and verify geometry.
    harness.app.execute_command(CMD_SHOW_LIST);
    harness.frame();
    harness.frame();
    let center_rect = harness
        .app
        .notifications
        .rects
        .center_rect
        .expect("Center popover rect");
    assert!((center_rect.w - NOTIFICATIONS_CENTER_WIDTH).abs() <= 1.0);
    assert!(
        (center_rect.y + center_rect.h - (800.0 - STATUS_BAR_HEIGHT - TOAST_INSET_PX)).abs() <= 1.5
    );

    // Clear All restores bell / bell-slash and empty state "NO NEW NOTIFICATIONS".
    harness.app.execute_command(CMD_CLEAR_ALL);
    harness.app.execute_command(CMD_TOGGLE_DND);
    harness.frame();
    assert!(harness.app.notifications.items.is_empty());
    assert_eq!(harness.app.notifications.bell_icon_name(), "bell");
    assert_eq!(harness.app.notifications.bell_tooltip(), "No Notifications");
    assert!(
        harness.find(Role::Label, "NO NEW NOTIFICATIONS").is_some(),
        "empty Center must display NO NEW NOTIFICATIONS"
    );
}

#[test]
fn toast_stack_caps_at_three_and_indeterminate_progress_gates_repaints() {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();
    let mut ctx = Context::new(Theme::dark());
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);

    for i in 0..5 {
        app.notifications.push(
            NotificationSeverity::Info,
            format!("Toast #{i}"),
            NotificationSource::System("Test".into()),
            NotificationProgress::None,
            Vec::new(),
            Vec::new(),
            false,
            None,
        );
    }
    let out = ctx.frame(&mut renderer, &mut app);
    assert_eq!(
        app.notifications.rects.toast_rects.len(),
        MAX_VISIBLE_TOASTS,
        "at most 3 toast cards may be stacked simultaneously"
    );
    assert!(!out.repaint, "static toast stack must not request continuous repaints");
    assert!(out.wake.is_none(), "static toast stack must not schedule wake timers");

    // Adding an indeterminate progress toast triggers event-gated timed wake (~100ms) while focused.
    app.route_lsp_progress(
        LspServerId(7),
        LanguageId::Rust,
        "indet".into(),
        LspProgressValue::Begin {
            title: "Analyzing".into(),
            message: None,
            percentage: None,
            cancellable: false,
        },
    );
    let out_indet = ctx.frame(&mut renderer, &mut app);
    assert!(
        !out_indet.repaint,
        "indeterminate progress must throttle via wake timer, not spin every frame"
    );
    assert!(
        out_indet.wake.is_some(),
        "visible focused indeterminate progress toast must schedule throttled wake timer"
    );

    // Completing the progress stops wake timers and repaints immediately.
    app.route_lsp_progress(
        LspServerId(7),
        LanguageId::Rust,
        "indet".into(),
        LspProgressValue::End { message: None },
    );
    let _ = ctx.frame(&mut renderer, &mut app);
    let settled = ctx.frame(&mut renderer, &mut app);
    assert!(
        !settled.repaint && settled.wake.is_none(),
        "completed indeterminate progress must stop requesting repaints/wake timers"
    );
}
