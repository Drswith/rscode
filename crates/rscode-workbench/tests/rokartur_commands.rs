//! Input dispatch, code actions and completion through the real workbench.
//! Provider replies are deterministic. The server only speaks JSON-RPC on
//! stdio, never invokes an installed language server or extension.
#[path = "rokartur/cmd_format.rs"]
mod formatting;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::Key;
use rscode_lsp::{LanguageServerSpec, LspSupervisor};
use rscode_syntax::LanguageId;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::{Desktop, Fixture, desktop, fixture, shortcut, wait_for};

fn text(h: &Desktop) -> String {
    h.app.active_buffer_entry().unwrap().buffer.text()
}
fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.settle();
}
fn key(h: &mut Desktop, k: Key) {
    h.key(k);
    h.settle();
}
fn edit(line: u32, start: u32, end: u32, replacement: &str) -> Value {
    json!({"range":{"start":{"line":line,"character":start},"end":{"line":line,"character":end}},"newText":replacement})
}

// A file barrier lets the caller type, close or save while the request is
// still outstanding. No wall-clock sleep is used as a success condition.
const SERVER: &str = r#"
import json, sys, time
from pathlib import Path
root=Path(sys.argv[1])
handlers=json.loads((root/'answers.json').read_text(encoding='utf-8'))
stream=sys.stdin.buffer
def recv():
    size=0
    while True:
        line=stream.readline()
        if not line: sys.exit()
        if not line.strip(): break
        key,value=line.split(b':',1)
        if key.lower()==b'content-length': size=int(value)
    return json.loads(stream.read(size))
def send(rid,result):
    body=json.dumps(dict(jsonrpc='2.0',id=rid,result=result)).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(body)+body)
    sys.stdout.buffer.flush()
while True:
    msg=recv()
    method=msg.get('method','')
    if method=='exit': break
    if 'id' not in msg: continue
    if method=='initialize':
        answer={'capabilities':{'textDocumentSync':1,'documentFormattingProvider':True,
            'completionProvider':{'triggerCharacters':['@','.'],'resolveProvider':'completionItem/resolve' in handlers},
            'documentOnTypeFormattingProvider':{'firstTriggerCharacter':';'},
            'codeActionProvider':True,'hoverProvider':True}}
    elif method=='textDocument/hover':
        answer={'contents':'delivered'}
    else:
        answer=handlers.get(method)
        if method in handlers:
            with open(root/'requests','a',encoding='utf-8') as f:
                f.write(json.dumps(msg)+'\n')
            until=time.monotonic()+10
            while (root/'pause').exists() and time.monotonic()<until: time.sleep(.005)
    send(msg['id'],answer)
"#;

fn provider(
    contents: &str,
    settings: Value,
    paused: bool,
    answers: impl FnOnce(&Path) -> Value,
) -> (Fixture, Desktop) {
    let ws = fixture();
    let root = &ws.0;
    let file = root.join("a.rs");
    fs::write(&file, contents).unwrap();
    let config = root.join("settings.json");
    fs::write(&config, settings.to_string()).unwrap();
    fs::write(root.join("answers.json"), answers(&file).to_string()).unwrap();
    if paused {
        fs::write(root.join("pause"), "").unwrap();
    }
    let spec = LanguageServerSpec::new(
        LanguageId::Rust,
        if cfg!(windows) { "python" } else { "python3" },
        vec!["-c".into(), SERVER.into(), root.display().to_string()],
    );
    let mut app =
        WorkbenchApp::with_platform_and_settings(vec![root.clone()], Platform::MacOs, Some(config));
    app.attach_lsp_supervisor(LspSupervisor::with_specs(
        root.clone(),
        vec![spec],
        Box::new(|| {}),
    ));
    assert!(app.open_file(Path::new("a.rs"), false));
    let mut h = desktop(app);
    wait_for(&mut h, |app| {
        app.lsp_supervisor()
            .is_some_and(|s| s.is_server_ready(LanguageId::Rust))
    });
    (ws, h)
}
fn await_request(ws: &Fixture, h: &mut Desktop) -> Value {
    let log = ws.0.join("requests");
    wait_for(h, |_| {
        fs::read_to_string(&log).is_ok_and(|s| s.ends_with('\n'))
    });
    let messages = fs::read_to_string(log).unwrap();
    assert_eq!(messages.lines().count(), 1);
    serde_json::from_str(&messages).unwrap()
}
fn release(ws: &Fixture) {
    fs::remove_file(ws.0.join("pause")).unwrap();
}

#[path = "rokartur/cmd_actions.rs"]
mod actions;
#[path = "rokartur/cmd_keyboard.rs"]
mod keyboard;
#[path = "rokartur/cmd_suggestions.rs"]
mod suggestions;
