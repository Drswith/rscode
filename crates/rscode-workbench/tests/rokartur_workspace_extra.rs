//! File and workspace contracts from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::Key;
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use std::{
    fs,
    path::{Path, PathBuf},
};
use support::{Desktop, Fixture, desktop, fixture, shortcut, wait_for};

const REMOTE: &str = r#"{ "a": 1 }"#;
struct Workspace(Fixture);
impl Workspace {
    fn new() -> Self {
        let w = Self(fixture());
        for part in ["User", "folder", "other"] {
            fs::create_dir(w.path(part)).unwrap();
        }
        fs::write(w.settings(), "{}").unwrap();
        fs::write(w.path("folder/file_resolver.txt"), "Hello Html").unwrap();
        w
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.0.join(name)
    }
    fn settings(&self) -> PathBuf {
        self.path("User/settings.json")
    }
    fn window(&self, empty: bool) -> Desktop {
        let paths = if empty {
            vec![]
        } else {
            vec![self.path("folder")]
        };
        let mut a = WorkbenchApp::with_options(
            paths,
            Platform::MacOs,
            Some(self.settings()),
            Some(self.path("session.jsonc")),
            false,
        );
        a.timeline_state
            .local_history_mut()
            .set_history_root(self.path("History"));
        let mut h = desktop(a);
        if !empty {
            wait_for(&mut h, |a| {
                a.workspace_index
                    .as_ref()
                    .is_some_and(|i| i.file_count() > 0)
            });
        }
        h
    }
    fn settings_edit(&self) -> Desktop {
        let mut h = self.window(false);
        run(&mut h, CommandId::OPEN_SETTINGS_JSON);
        assert_eq!(
            h.app.active_buffer_entry().unwrap().buffer.path(),
            Some(self.settings().as_path())
        );
        assert_eq!(state(&h), ("{}".into(), false));
        h.type_text("x");
        h.settle();
        assert_eq!(state(&h), ("x{}".into(), true));
        h
    }

    fn memory(&self, path: &Path, value: &str) -> Desktop {
        let mut h = self.window(false);
        let id = h.app.open_memory_buffer(path.into(), value, false);
        h.settle();
        assert_eq!(h.app.active_buffer_id(), Some(id));
        assert_eq!(state(&h).0, value);
        h
    }
}
fn run(h: &mut Desktop, cmd: CommandId) {
    h.app.execute_command(cmd);
    h.settle();
}
fn state(h: &Desktop) -> (String, bool) {
    let buf = &h.app.active_buffer_entry().unwrap().buffer;
    (buf.rope().to_string(), buf.is_dirty())
}

#[test]
fn workspacemore_user_data_save_and_follow() {
    let w = Workspace::new();
    let mut h = w.settings_edit();
    run(&mut h, CommandId::SAVE);
    assert_eq!(fs::read_to_string(w.settings()).unwrap(), "x{}");
    fs::write(w.settings(), REMOTE).unwrap();
    h.app.reconcile_external_disk_path(&w.settings()).unwrap();
    h.settle();
    assert_eq!(state(&h), (REMOTE.into(), false));
}

#[test]
#[ignore = "explicit difference suite"]
fn workspacemore_user_data_revert_diff() {
    let w = Workspace::new();
    let mut h = w.settings_edit();
    let id = h.app.active_buffer_id().unwrap();
    fs::write(w.settings(), REMOTE).unwrap();
    h.app.reconcile_external_disk_path(&w.settings()).unwrap();
    assert!(h.app.buffer_external_conflict(id));
    h.app.open_external_conflict_diff(id).unwrap();
    h.settle();
    assert!(h.app.active_diff_tab().is_some());
    assert!(h.app.resolve_external_conflict_reload(id));
    h.settle();
    assert!(
        h.app.active_diff_tab().is_none(),
        "[RK-8100] Reverting the settings conflict left its diff open"
    );
    assert_eq!(h.app.active_buffer_id(), Some(id));
    assert_eq!(state(&h), (REMOTE.into(), false));
}

#[test]
#[ignore = "explicit difference suite"]
fn workspacemore_associated_initial() {
    let w = Workspace::new();
    let path = w.path("folder/file.txt");
    let h = w.memory(&path, "");
    assert!(!path.exists());
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.path(),
        Some(path.as_path())
    );
    assert!(
        state(&h).1,
        "[RK-8102] New empty memory document associated with an absent file started clean"
    );
}
fn replace(h: &mut Desktop, value: &str) {
    shortcut(h, "cmd-a");
    if value.is_empty() {
        h.key(Key::Backspace);
    } else {
        h.type_text(value);
    }
    h.settle();
    assert_eq!(state(h).0, value);
}
fn fill_clear(h: &mut Desktop) {
    replace(h, "foo bar");
    assert!(state(h).1);
    replace(h, "");
}

#[test]
fn workspacemore_associated_emptied() {
    let w = Workspace::new();
    let path = w.path("folder/file.txt");
    let mut h = w.memory(&path, "");
    fill_clear(&mut h);
    assert!(!path.exists());
    assert!(state(&h).1);
}

#[test]
#[ignore = "explicit difference suite"]
fn workspacemore_default_emptied() {
    let w = Workspace::new();
    let path = Path::new("Untitled-1");
    let mut h = w.memory(path, "");
    let id = h.app.active_buffer_id().unwrap();
    fill_clear(&mut h);
    assert!(
        !state(&h).1,
        "[RK-8104] Emptying the default memory document left it dirty"
    );
    h.app
        .open_memory_buffer("Untitled-2".into(), "Hello World", false);
    h.settle();
    assert_eq!(state(&h).0, "Hello World");
    assert!(h.app.open_file(path, false));
    h.settle();
    assert_eq!(h.app.active_buffer_id(), Some(id));
}

#[test]
#[ignore = "explicit difference suite"]
fn workspacemore_initial_value() {
    let w = Workspace::new();
    let h = w.memory(Path::new("Untitled-1"), "Hello World");
    assert!(
        state(&h).1,
        "[RK-8105] Memory document created with Hello World started clean"
    );
}

#[test]
fn workspacemore_open_file_in_current_window() {
    let w = Workspace::new();
    fs::write(w.settings(), r#"{"window.openFilesInNewWindow":"off"}"#).unwrap();
    let file = w.path("folder/file_resolver.txt");
    let mut h = w.window(true);
    h.app
        .open_cli_targets(&[file.clone().into_os_string()], None);
    h.settle();
    assert_eq!(
        h.app.active_buffer_entry().unwrap().buffer.path(),
        Some(file.as_path())
    );
    assert_eq!(state(&h), ("Hello Html".into(), false));
}

#[test]
#[ignore = "explicit difference suite"]
fn workspacemore_untrusted_entry_prompt() {
    let w = Workspace::new();
    fs::write(w.settings(),r#"{"security.workspace.trust.startupPrompt":"once","security.workspace.trust.enabled":true}"#).unwrap();
    let file = w.path("untrusted.code-workspace");
    fs::write(&file, r#"{"folders":[{"path":"folder"}]}"#).unwrap();
    let mut h = w.window(true);
    h.app.open_workspace_file(&file).unwrap();
    h.settle();
    assert_eq!(h.app.multi_root().roots().len(), 1);
    let shown = h.all(Role::Label).into_iter().any(|e| {
        e.name()
            .is_some_and(|s| s.to_lowercase().contains("do you trust"))
    });
    assert!(
        shown,
        "[RK-8107] Entering an unfamiliar workspace with startupPrompt once showed no trust prompt"
    );
}

// An isolated stdio peer observes workspace locations and serves a single
// Markdown link to a local directory, never a system URL.
const PEER: &str = r#"
import json,sys,pathlib
read=sys.stdin.buffer
def send(**kwargs):
    data=json.dumps(dict(jsonrpc='2.0',**kwargs)).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(data)+data)
    sys.stdout.buffer.flush()
def record(name,data):
    pathlib.Path(str(name)).write_text(json.dumps(data)+'\n',encoding='utf-8')
while True:
    n=0
    while True:
        line=read.readline()
        if not line: sys.exit()
        if not line.strip(): break
        k,v=line.split(b':',1)
        if k.lower()==b'content-length': n=int(v)
    req=json.loads(read.read(n))
    method=req.get('method')
    if method=='exit': break
    if method=='initialized':
        send(method='workspace/workspaceFolders',id=701,params=None)
    elif method=='workspace/didChangeWorkspaceFolders':
        record('change',req['params']['event'])
        send(method='workspace/workspaceFolders',id=702,params=None)
    elif not method: record(req['id'],req.get('result'))
    elif 'id' in req:
        result=None
        if method=='initialize':
            folders=dict(supported=True,changeNotifications=True)
            result=dict(capabilities=dict(workspace=dict(workspaceFolders=folders),textDocumentSync=1,hoverProvider=True))
        if method=='textDocument/hover':
            result=dict(contents=dict(kind='markdown',value='[Follow link]('+sys.argv[1]+')'))
        send(id=req['id'],result=result)
"#;
fn client(w: &Workspace) -> Desktop {
    use rscode_lsp::{LanguageServerSpec, LspSupervisor};
    use rscode_syntax::LanguageId;
    fs::create_dir(w.path("folder/sub")).unwrap();
    fs::write(w.path("folder/sub/marker.json"), "{}").unwrap();
    let uri = rscode_lsp::path_to_uri(&w.path("folder/sub")).unwrap();
    let language = LanguageId::from_path(Path::new("file_resolver.txt"));
    let spec = LanguageServerSpec::new(
        language,
        if cfg!(windows) { "python" } else { "python3" },
        vec![
            "-I".into(),
            "-S".into(),
            "-u".into(),
            "-c".into(),
            PEER.into(),
            uri.as_str().into(),
        ],
    );
    let mut h = w.window(false);
    h.app.attach_lsp_supervisor(LspSupervisor::with_specs(
        w.path("folder"),
        vec![spec],
        Box::new(|| {}),
    ));
    assert!(h.app.open_file(Path::new("file_resolver.txt"), false));
    h.settle();
    wait_for(&mut h, |a| {
        a.lsp_supervisor().unwrap().is_server_ready(language)
    });
    h
}

#[test]
#[ignore = "explicit difference suite"]
fn workspacemore_directory_link_focus() {
    let w = Workspace::new();
    let mut h = client(&w);
    h.app.execute_command(CommandId::SHOW_HOVER);
    assert!(h.app.hover_card().pending_req_id.is_some());
    wait_for(&mut h, |a| {
        a.hover_card().open && a.hover_card().pending_req_id.is_none()
    });
    h.frame();
    h.settle();
    let id = h
        .app
        .workspace_index
        .as_ref()
        .unwrap()
        .compact_tree_rows()
        .iter()
        .find(|row| row.rel_path == Path::new("sub"))
        .unwrap()
        .node_id;
    assert_ne!(h.app.explorer_panes.ux.focused_node_id, Some(id));
    let link = support::center(support::label(&h, h.app.last_layout.bounds, "Follow link"));
    h.click_at(link);
    h.settle();
    assert!(
        h.app.explorer_panes.ux.focused_node_id == Some(id),
        "[RK-8109] Clicking a local folder link in the hover did not focus sub in Explorer"
    );
}
