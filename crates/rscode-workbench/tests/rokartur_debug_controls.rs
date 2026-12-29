//! Keyboard build and debugger interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{DebugSessionStatus, PanelTab, WorkbenchApp};
use rscode_workspace::Platform;
use serde_json::json;
use std::{env, fs, path::Path, process::Command};
use support::{Desktop, caret, center, desktop, fixture, label, shortcut, wait_for};

// WorkspaceIndex also starts a Git reader. Run the whole case under an isolated
// home so even commands launched internally inherit the same Git restrictions.
fn isolated(run: impl FnOnce(&Path)) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if env::var("RSCODE_PANEL_FIXTURE").as_deref() == Ok(name) {
        if env::args().any(|s| s == "fixture:build") {
            println!("\nKEYBOARD BUILD FINISHED");
            return;
        }
        assert!(env::current_dir().unwrap().join("hooks").is_dir());
        let project = fixture();
        run(&project.0);
        return;
    }
    let home = fixture();
    let root = &home.0;
    let user = root.join("a");
    fs::create_dir_all(&user).unwrap();
    let hooks = root.join("hooks");
    fs::create_dir(&hooks).unwrap();
    fs::write(root.join("config"), "").unwrap();
    let mut cmd = Command::new(env::current_exe().unwrap());
    cmd.env_clear();
    for key in [
        "PATH",
        "TMPDIR",
        "TMP",
        "TEMP",
        "SYSTEMROOT",
        "WINDIR",
        "LD_LIBRARY_PATH",
        "DYLD_FALLBACK_LIBRARY_PATH",
        "DYLD_LIBRARY_PATH",
        "PATHEXT",
    ] {
        if let Some(v) = env::var_os(key) {
            cmd.env(key, v);
        }
    }
    // Restrict adapter lookup to an empty directory. Never run a host mono binary.
    if name == "debug_unsupported_attach_offers_install_or_open_launch" {
        cmd.env("PATH", &hooks);
    }
    let o = cmd
        .current_dir(root)
        .env("RSCODE_PANEL_FIXTURE", name)
        .env("HOME", &user)
        .env("USERPROFILE", &user)
        .env("XDG_CONFIG_HOME", root)
        .env("GIT_CONFIG_GLOBAL", root.join("config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_TEMPLATE_DIR", &hooks)
        .env("GIT_CONFIG_COUNT", "3")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", &hooks)
        .env("GIT_CONFIG_KEY_1", "core.fsmonitor")
        .env("GIT_CONFIG_VALUE_1", "false")
        .env("GIT_CONFIG_KEY_2", "commit.gpgSign")
        .env("GIT_CONFIG_VALUE_2", "false")
        .args([
            "--exact",
            name,
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
            "--color",
            "never",
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        out.contains("running 1 test"),
        "missing child {name}: {out} {err}"
    );
    if !o.status.success()
        && err.matches("panicked at").count() == 1
        && out.contains("1 failed")
        && let Some(line) = err
            .lines()
            .skip_while(|s| !s.contains("panicked at"))
            .nth(1)
        && line.starts_with("[RK-")
    {
        panic!("{line}")
    }
    assert!(
        o.status.success() && out.contains("1 passed") && !err.contains("panicked at"),
        "{name}: {out} {err}"
    );
}

use rscode_vsix::{HttpTransport, VsixError};
use std::sync::Arc;
struct Offline;
impl HttpTransport for Offline {
    fn get_bytes(&self, _: &str) -> Result<Vec<u8>, VsixError> {
        Err(VsixError::Transport("offline".to_string()))
    }
}

fn workspace(root: &Path, file: &str, config: serde_json::Value) -> Desktop {
    let ws = root.join("ws");
    let vscode = ws.join(".vscode");
    fs::create_dir_all(&vscode).unwrap();
    fs::write(vscode.join(file), config.to_string()).unwrap();
    fs::write(ws.join("a.txt"), "first\nsecond\n").unwrap();
    fs::write(
        root.join("settings.json"),
        r#"{"window.dialogStyle":"custom"}"#,
    )
    .unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![ws],
        Platform::MacOs,
        Some(root.join("settings.json")),
        Some(root.join("session.jsonc")),
        false,
    );
    app.set_extensions_dir(root.join("extensions"));
    app.set_extensions_transport(Arc::new(Offline));
    app.set_local_history_root_for_test(root.join("History"));
    let mut h = desktop(app);
    wait_for(&mut h, |a| a.workspace_index.is_some());
    assert!(h.app.open_file(Path::new("a.txt"), false));
    h.settle();
    h.click_at(center(caret(&h)));
    h.settle();
    h
}

fn contains(h: &Desktop, area: Rect, text: &str) -> bool {
    h.all(Role::Label)
        .into_iter()
        .chain(h.all(Role::Button))
        .any(|e| {
            area.contains(e.center().0, e.center().1)
                && e.name().is_some_and(|name| name.contains(text))
        })
}

// The process task re-enters only this test with a fixed libtest skip argument.
// The process prints a marker without starting a shell or a language tool.
#[test]
fn tasks_build_shortcut_runs_the_default_build_in_the_workbench() {
    isolated(|root| {
        let name = env::var("RSCODE_PANEL_FIXTURE").unwrap();
        let task = json!({
           "label": "build",
           "type": "process",
           "group": {"kind": "build", "isDefault": true},
           "command": env::current_exe().unwrap(),
           "args": ["--exact",name,"--nocapture","--test-threads=1","--skip","fixture:build"],
           "problemMatcher": []
        });
        let mut other = task.clone();
        other["label"] = json!("prepare");
        other["group"] = json!("test");
        let mut h = workspace(
            root,
            "tasks.json",
            json!({"version":"2.0.0","tasks":[other,task]}),
        );
        assert!(
            h.app
                .when_context()
                .contains(rscode_workspace::WhenContext::EDITOR_FOCUS)
        );
        assert!(h.app.tasks_ui().active_label.is_none());
        shortcut(&mut h, "cmd-shift-b");
        wait_for(&mut h, |a| a.tasks_ui().exit_summary.is_some());
        assert_eq!(h.app.tasks_ui().active_label.as_deref(), Some("build"));
        assert_eq!(
            h.app.tasks_ui().exit_summary.as_deref(),
            Some("Succeeded (exit 0)")
        );
        assert_eq!(h.app.panel_tab, PanelTab::Output);
        label(
            &h,
            h.app.last_layout.panel_rect.unwrap(),
            "KEYBOARD BUILD FINISHED",
        );
    });
}

// On Unix the child PATH is the only executable search location for mono.
// Windows can search host executable directories even with a restricted PATH.
#[cfg(unix)]
#[test]
#[ignore = "explicit difference suite"]
fn debug_unsupported_attach_offers_install_or_open_launch() {
    isolated(|root| {
        let path = env::var_os("PATH").unwrap();
        assert_eq!(env::split_paths(&path).count(), 1);
        assert_eq!(
            fs::canonicalize(&path).unwrap(),
            env::current_dir().unwrap().join("hooks")
        );
        assert_eq!(fs::read_dir(path).unwrap().count(), 0);
        let config = json!({"name":"Attach","type":"mono","request":"attach"});
        let mut h = workspace(
            root,
            "launch.json",
            json!({"version":"0.2.0","configurations":[config]}),
        );
        shortcut(&mut h, "f5");
        wait_for(&mut h, |a| {
            a.debug_state().last_error.is_some() || a.debug_state().selected_config().is_some()
        });
        h.frame();
        h.settle();
        let state = h.app.debug_state();
        let selected = state.selected_config().unwrap();
        assert_eq!(selected.name, "Attach");
        assert_eq!(selected.launch_arguments["type"], "mono");
        assert_eq!(selected.request, rscode_dap::DapRequestKind::Attach);
        let window = Rect {
            x: 0.,
            y: 0.,
            w: 1024.,
            h: 768.,
        };
        let expected = [
            "Configured debug type 'mono' is not supported.",
            "Install mono Extension",
            "Open 'launch.json'",
            "Cancel",
        ];
        let shown = expected.map(|s| contains(&h, window, s));
        let failed_spawn = h
            .app
            .last_layout
            .panel_rect
            .is_some_and(|r| contains(&h, r, "failed to launch debug adapter"));
        assert!(
            failed_spawn || shown[0],
            "expected a launch failure or the unsupported-type dialog"
        );
        assert!(
            shown == [true; 4],
            "[RK-10700] Starting a mono attach should offer Install mono Extension, Open 'launch.json' and Cancel in the unsupported-type dialog"
        );
    });
}

// The real stdio adapter reports an exception or advertises breakpointLocations.
// Upstream exception_widget.rs uses stopped.text as the fallback description.
const ADAPTER: &str = r#"
import json,sys
from pathlib import Path
filename=sys.argv[1]
exception=filename=='a.txt'
seq=0
def send(**message):
    global seq
    seq+=1
    data=json.dumps(dict(seq=seq,**message)).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(data)+data)
    sys.stdout.buffer.flush()
while True:
    size=0
    while True:
        line=sys.stdin.buffer.readline()
        if not line:sys.exit()
        if not line.strip():break
        if line.lower().startswith(b'content-length:'):size=int(line.split(b':')[1])
    req=json.loads(sys.stdin.buffer.read(size))
    cmd=req['command']
    body={}
    if cmd=='initialize':body={'supportsConfigurationDoneRequest':True,'supportsExceptionInfoRequest':False,'supportsBreakpointLocationsRequest':not exception}
    if cmd=='stackTrace':
        frame=dict(id=9,name='thrower',line=1,column=1,source={'name':filename,'path':str(Path.cwd()/filename)})
        body={'stackFrames':[frame]}
    if cmd=='scopes':body={'scopes':[]}
    if cmd=='evaluate':body={'result':'adapter ready','variablesReference':0}
    if cmd=='setBreakpoints':
        points=req['arguments']['breakpoints']
        body={'breakpoints':[dict(id=i+1,line=p['line'],verified=True) for i,p in enumerate(points)]}
    if cmd=='breakpointLocations':
        args=req['arguments']
        assert args['line']==1 and args['source']['name']=='a.js'
        body={'breakpoints':[dict(line=1,column=c) for c in (2,10,10,40)]}
    send(type='response',request_seq=req['seq'],command=cmd,success=True,body=body)
    if cmd=='initialize':send(type='event',event='initialized',body={})
    if cmd=='configurationDone':send(type='event',event='stopped',body=dict(reason='exception',text='boom',threadId=1) if exception else dict(reason='step',threadId=1))
    if cmd=='setBreakpoints' and points and points[0]['line']==1:
        assert Path(req['arguments']['source']['path']).name==filename
        send(type='event',event='output',body=dict(category='console',output='accepted first breakpoint'))
    if cmd=='disconnect':break
"#;

fn start_adapter(root: &Path, filename: &str) -> Desktop {
    let config = json!({
       "name": "Local fixture",
       "type": "node",
       "request": "launch",
       "adapterProgram": if cfg!(windows) { "python" } else { "python3" },
       "adapterArgs": ["-I", "-S", "-u", "-c", ADAPTER,filename]
    });
    workspace(
        root,
        "launch.json",
        json!({"version":"0.2.0","configurations":[config]}),
    )
}

// Wait for a later reply on the same stream before inspecting the UI.
fn flush_adapter(h: &mut Desktop) {
    h.app.debug_add_watch("barrier".into());
    wait_for(h, |a| {
        a.debug_state()
            .watches
            .last()
            .and_then(|watch| watch.value.as_deref())
            == Some("adapter ready")
    });
    h.frame();
    h.settle();
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_exception_stops_with_widget_in_focused_editor_before_escape() {
    isolated(|root| {
        let mut h = start_adapter(root, "a.txt");
        let visible = |h: &Desktop| contains(h, h.app.active_tab_view().unwrap().last_rect, "boom");
        assert!(!visible(&h));
        shortcut(&mut h, "f5");
        wait_for(&mut h, |a| {
            a.debug_state().status == DebugSessionStatus::Stopped
                && a.debug_state().active_frame_id() == Some(9)
        });
        flush_adapter(&mut h);
        let state = h.app.debug_state();
        assert_eq!(
            state
                .stopped_location
                .as_ref()
                .map(|(p, line)| (p.as_path(), *line)),
            Some((Path::new("a.txt"), 1))
        );
        assert!(
            h.app
                .when_context()
                .contains(rscode_workspace::WhenContext::EDITOR_FOCUS)
        );
        assert!(
            visible(&h),
            "[RK-10701] Stopping on the first line of a.txt with an exception should show boom in the focused editor before Escape"
        );
        h.key(Key::Escape);
        h.settle();
        assert!(!visible(&h));
    });
}

// Measure the visible displacement across source column 10. Starting at
// line start and stepping across the tab keeps visual and source columns apart.
fn candidate_span(h: &mut Desktop) -> f32 {
    h.app.goto_line_in_active_tab(1, Some(1));
    h.frame();
    h.settle();
    for _ in 0..8 {
        h.key(Key::Right);
    }
    h.settle();
    assert_eq!(support::selection(h).1, 8);
    let left = caret(h).x;
    for _ in 0..2 {
        h.key(Key::Right);
    }
    h.settle();
    assert_eq!(support::selection(h).1, 10);
    caret(h).x - left
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_candidate_placeholder_after_f9_on_a_stopped_source_line() {
    isolated(|root| {
        fs::create_dir_all(root.join("ws")).unwrap();
        let js = "\tconsole.log(a, b);\n";
        fs::write(root.join("ws/a.js"), js).unwrap();
        let mut h = start_adapter(root, "a.js");
        // A 20px font makes the 0.9em advance an integer at 1x.
        h.app
            .apply_settings_jsonc(Some(r#"{"editor.fontSize":20}"#), None)
            .unwrap();
        h.frame();
        h.settle();
        shortcut(&mut h, "f5");
        wait_for(&mut h, |a| {
            a.debug_state().status == DebugSessionStatus::Stopped
                && a.debug_state().active_frame_id() == Some(9)
        });
        assert_eq!(h.app.active_buffer_entry().unwrap().buffer.text(), js);
        assert_eq!(h.app.debug_state().stopped_location.as_ref().unwrap().1, 1);
        h.click_at(center(caret(&h)));
        h.settle();
        let before = candidate_span(&mut h);
        assert!(before > 0.);
        shortcut(&mut h, "f9");
        wait_for(&mut h, |a| {
            a.debug_state()
                .console_output
                .iter()
                .any(|row| row.text == "accepted first breakpoint")
        });
        assert!(h.app.debug_state().breakpoints[Path::new("a.js")].contains(&1));
        flush_adapter(&mut h);
        let after = candidate_span(&mut h);
        let width = 0.9 * h.app.active_editor_settings().render.font_size;
        assert_eq!(width, 18.);
        assert!(
            after - before == width,
            "[RK-10702] A stopped adapter offering breakpointLocations should reserve one 0.9em candidate slot at column 10 after adding a line breakpoint"
        );
    });
}
