//! Focused ports from rokartur/rscode edb1012d, Workbench debug tests.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
//! All adapter messages pass through the real stdio transport. The local peer
//! has no debuggee, network transport or dependency on the user's launch setup.
#[path = "rokartur/debug_more/console.rs"]
mod console;
#[path = "rokartur/debug_more/inline.rs"]
mod inline;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
#[path = "rokartur/debug_more/views.rs"]
mod views;

use rscode_dap::{DapLaunchConfig, DapRequestKind, DapSupervisor};
use rscode_workbench::{DebugSessionStatus, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use serde_json::{Value, json};
use std::{env, fs, path::Path, process::Command};
use support::fixture;
use support::{Desktop, desktop, wait_for};

// WorkspaceIndex also starts a Git reader. Run the whole case under an isolated
// home so even commands launched internally inherit the same Git restrictions.
fn isolated(run: impl FnOnce(&Path)) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if env::var("RSCODE_DEBUG_CHECK").as_deref() == Ok(name) {
        let project = fixture();
        run(&project.0);
        return;
    }
    let home = fixture();
    let root = &home.0;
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
    let o = cmd
        .current_dir(root)
        .env("RSCODE_DEBUG_CHECK", name)
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("XDG_CONFIG_HOME", root)
        .env("GIT_CONFIG_GLOBAL", root.join("config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_TEMPLATE_DIR", &hooks)
        .env("GIT_CONFIG_COUNT", "2")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", &hooks)
        .env("GIT_CONFIG_KEY_1", "core.fsmonitor")
        .env("GIT_CONFIG_VALUE_1", "false")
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

fn window(root: &Path) -> Desktop {
    fs::create_dir_all(root.join("ws")).unwrap();
    fs::create_dir_all(root.join("user/User")).unwrap();
    let mut a = WorkbenchApp::with_options(
        vec![root.join("ws")],
        Platform::MacOs,
        Some(root.join("user/User/settings.json")),
        Some(root.join("user/session.jsonc")),
        false,
    );
    a.set_local_history_root_for_test(root.join("user/History"));
    a.set_extensions_dir(root.join("extensions"));
    let mut h = desktop(a);
    wait_for(&mut h, |a| a.workspace_index.is_some());
    h
}

const PEER: &str = r#"
import json,sys
from pathlib import Path
def send(o):
    data=json.dumps(o).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(data)+data)
    sys.stdout.buffer.flush()
def messages():
    while True:
        size=0
        while True:
            line=sys.stdin.buffer.readline()
            if not line:return
            if not line.strip():break
            if line.lower().startswith(b'content-length:'):size=int(line.split(b':')[1])
        msg=json.loads(sys.stdin.buffer.read(size))
        with open(sys.argv[1],"a",encoding="utf-8") as log:
            print(json.dumps(msg),file=log)
        yield msg

config=json.loads(sys.argv[2])
sequence=0
def event(name, **body):
    global sequence
    sequence+=1
    send(dict(seq=sequence,type="event",event=name,body=body))

def output(line):
    event("output",category="stdout",output=line+"\n")

for msg in messages():
    cmd=msg["command"]
    args=msg.get("arguments",{})
    body={}
    if cmd=="initialize":
        body=dict(supportsConfigurationDoneRequest=True,**config.get("capabilities",{}))
    elif cmd=="setBreakpoints":
        body={"breakpoints":[dict(id=i+1,verified=False,line=bp["line"],message="Some breakpoints are unbound.") for i,bp in enumerate(args["breakpoints"])]}
    elif cmd=="stackTrace":
        frame=dict(id=9,name="f",line=2,column=11,source={"name":"a.js","path":str(Path.cwd()/"a.js")})
        frame.update(config.get("frame",{}))
        body={"stackFrames":[frame]}
    elif cmd=="scopes":
        body={"scopes":config.get("scopes",[])}
    elif cmd=="variables":
        body={"variables":config["variables"][str(args["variablesReference"])]}
    elif cmd=="evaluate":
        expr=args["expression"]
        body=config.get("evaluate",{}).get(expr,dict(result="seen "+expr,variablesReference=0))
    elif cmd=="completions":
        body={"targets":config["targets"].get(args["text"],[])}
    elif cmd=="disassemble":
        start=0x1000 if args["instructionOffset"]==0 else 0xffc
        body={"instructions":[dict(address=hex(i),instruction="nop") for i in range(start,0x1008,4)]}
    sequence+=1
    send(dict(seq=sequence,type="response",request_seq=msg["seq"],command=cmd,success=True,body=body))
    if cmd=="initialize":event("initialized")
    if cmd=="configurationDone":
        if "output" in config:output(config["output"])
        if config.get("end"):event("terminated")
        elif not config.get("running"):event("stopped",reason="step",threadId=1)
    if cmd=="continue":event("continued",threadId=1)
    if cmd=="evaluate" and expr=="notify-restart":event("terminated",restart={"port":9229})
    if cmd=="disconnect":break
"#;

const CODE: &str = "function f(obj) {\n  return obj;\n}\n";

// Pass data as JSON, never interpolate fixture values into Python code.
fn prepare(root: &Path, source: &str, options: &Value) -> Desktop {
    let ws = root.join("ws");
    fs::create_dir_all(&ws).unwrap();
    fs::write(ws.join("a.js"), source).unwrap();
    let mut h = window(root);
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    assert!(h.app.open_file(Path::new("a.js"), false));
    h.settle();
    h.app.debug_state_mut().launch_configs = vec![DapLaunchConfig {
        name: "A".into(),
        adapter_program: if cfg!(windows) { "python" } else { "python3" }.into(),
        adapter_args: vec![
            "-I".into(),
            "-S".into(),
            "-u".into(),
            "-c".into(),
            PEER.into(),
            root.join("trace").display().to_string(),
            options.to_string(),
        ],
        request: DapRequestKind::Launch,
        launch_arguments: json!({"name":"A","type":"node","request":"launch"}),
    }];
    h.app
        .attach_dap_supervisor(DapSupervisor::new(ws, Box::new(|| {})));
    h
}
fn start(h: &mut Desktop) {
    h.app.execute_command(CommandId::DEBUG_START_CONTINUE);
    wait_for(h, |a| {
        a.debug_state().status == DebugSessionStatus::Stopped
            && a.debug_state().active_frame_id().is_some()
    });
}
fn stopped(root: &Path, options: &Value) -> Desktop {
    let mut h = prepare(root, CODE, options);
    start(&mut h);
    h
}
fn sidebar(h: &mut Desktop) {
    h.app.execute_command(CommandId::VIEW_DEBUG);
    h.frame();
    h.settle();
    assert_eq!(h.app.activity_view, rscode_workbench::ActivityView::Debug);
    assert!(h.app.side_bar_visible);
}

fn log(root: &Path) -> Vec<Value> {
    let text = fs::read_to_string(root.join("trace")).unwrap();
    text.split_inclusive('\n')
        .filter(|s| s.ends_with('\n'))
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

// Wait for a named reply after an interaction. This avoids sleeps and
// distinguishes "the app sent no request" from "the adapter did not read it".
fn barrier(h: &mut Desktop) {
    let index = h.app.debug_state().watches.len();
    let name = format!("barrier_{index}");
    let expected = format!("seen {name}");
    h.app.debug_add_watch(name);
    wait_for(h, |a| {
        a.debug_state().watches[index].value.as_deref() == Some(&expected)
    });
}
fn arguments(root: &Path, command: &str) -> Vec<Value> {
    log(root)
        .into_iter()
        .filter(|m| m["command"] == command)
        .map(|m| m["arguments"].clone())
        .collect()
}
