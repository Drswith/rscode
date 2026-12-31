//! Behavioral assertions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[path = "rokartur/language_requests.rs"]
mod language_requests;
#[path = "rokartur/navigation.rs"]
mod navigation;
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui_test::Role;
use rscode_dap::{DapLaunchConfig, DapRequestKind, DapSupervisor};
use rscode_workbench::{ActivityView, DebugSessionStatus, WorkbenchApp};
use rscode_workspace::{CommandId, Platform, nls::NlsCatalog};
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::{Desktop, Fixture, desktop, fixture, icon, shortcut, wait_for};

fn workspace(file: &str, content: &str) -> (Fixture, Desktop) {
    let tmp = fixture();
    let dir = tmp.0.join("ws");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join(file), content).unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![dir],
        Platform::MacOs,
        Some(tmp.0.join("settings.json")),
        Some(tmp.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(tmp.0.join("History"));
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|idx| idx.file_count() > 0)
    });
    assert!(h.app.open_file(Path::new(file), true));
    h.settle();
    (tmp, h)
}
fn text(h: &Desktop) -> String {
    h.app.active_buffer_entry().unwrap().buffer.text()
}
fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.settle();
}
fn python() -> String {
    if cfg!(windows) { "python" } else { "python3" }.to_owned()
}

// Isolated stdio peer. Never launches a debuggee or an external language server.
// A logged request followed by a response provides a synchronization point.
const FRAMING: &str = r#"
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
"#;
const DAP: &str = r#"
reason=sys.argv[2]
line=int(sys.argv[3])
column=int(sys.argv[4])
scopes_sent=False
source={"name":"a.js","path":str(Path.cwd()/"a.js")}
for msg in messages():
    cmd=msg["command"]
    body={}
    if cmd=="initialize":body={"supportsConfigurationDoneRequest":True}
    if cmd=="stackTrace":
        body={"stackFrames":[dict(id=i,name=n,source=source,line=y,column=column)
           for i,n,y in [(20,"work",line),(21,"run",9)]]}
    if cmd=="scopes" and scopes_sent:continue
    if cmd=="scopes":
        scopes_sent=True
        body={"scopes":[{"name":"Local","variablesReference":4,"expensive":False}]}
    if cmd=="variables":body={"variables":[{"name":"a","value":"1","variablesReference":0}]}
    if cmd=="evaluate":body={"result":"barrier","variablesReference":0}
    seq=msg["seq"]*2
    send(dict(seq=seq,type="response",request_seq=msg["seq"],command=cmd,success=True,body=body))
    if cmd=="initialize":send(dict(seq=seq+1,type="event",event="initialized"))
    if cmd=="configurationDone":send(dict(seq=seq+1,type="event",event="stopped",body={"threadId":2,"reason":reason}))
    if cmd=="disconnect":break
"#;
fn log(tmp: &Fixture) -> Vec<Value> {
    let s = fs::read_to_string(tmp.0.join("trace")).unwrap();
    s.split_inclusive('\n')
        .filter(|l| l.ends_with('\n'))
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}
fn peer(tmp: &Fixture, source: &str) -> Vec<String> {
    vec![
        "-I".into(),
        "-S".into(),
        "-u".into(),
        "-c".into(),
        format!("{FRAMING}{source}"),
        tmp.0.join("trace").display().to_string(),
    ]
}
fn launch(tmp: &Fixture, h: &mut Desktop, line: u32, reason: &str) {
    launch_column(tmp, h, line, 1, reason)
}
fn launch_column(tmp: &Fixture, h: &mut Desktop, line: u32, column: u32, reason: &str) {
    let mut args = peer(tmp, DAP);
    args.extend([reason.to_owned(), line.to_string(), column.to_string()]);
    h.app.debug_state_mut().launch_configs = vec![DapLaunchConfig {
        name: "Mock".into(),
        adapter_program: python(),
        adapter_args: args,
        request: DapRequestKind::Launch,
        launch_arguments: json!({"type":"mock"}),
    }];
    h.app
        .attach_dap_supervisor(DapSupervisor::new(tmp.0.join("ws"), Box::new(|| {})));
    run(h, CommandId::DEBUG_START_CONTINUE);
    wait_for(h, |a| !a.debug_state().scopes.is_empty());
    h.settle();
    assert_eq!(h.app.debug_state().status, DebugSessionStatus::Stopped);
    assert_eq!(
        h.app.debug_state().stopped_line_for_path(Path::new("a.js")),
        Some(line)
    );
}
fn stopped(line: u32) -> (Fixture, Desktop) {
    let (tmp, mut h) = workspace("a.js", &"x\n".repeat(100));
    h.app.apply_settings_jsonc(
        Some(r#"{"workbench.experimental.enableFrozenViews":true}"#), None,
    ).unwrap();
    launch(&tmp, &mut h, line, "breakpoint");
    (tmp, h)
}
#[test]
fn providers_stop_scroll() {
    let (_tmp, h) = stopped(5);
    assert_eq!(h.app.active_tab_view().unwrap().scroll_y, 0.);
    let (_tmp2, h2) = stopped(80);
    assert!(h2.app.active_tab_view().unwrap().scroll_y > 0.);
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_stop_sidebar() {
    let (tmp, mut h) = workspace("a.js", "x");
    launch(&tmp, &mut h, 1, "debugger statement");
    assert_eq!(h.app.activity_view, ActivityView::Explorer);
    let (_tmp2, h2) = stopped(1);
    assert!(
        h2.app.activity_view == ActivityView::Debug,
        "[RK-5001] a breakpoint stop left Explorer active instead of showing Run and Debug"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_call_stack_row() {
    let (_tmp, mut h) = stopped(7);
    run(&mut h, CommandId::VIEW_DEBUG);
    let row = support::label(&h, h.app.last_layout.side_bar_rect.unwrap(), "work");
    h.secondary_click_at(support::center(row));
    h.settle();
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    let labels = active_menu_entries()
        .into_iter()
        .map(|e| match e {
            VscMenuEntry::Item { label, .. } => label,
            _ => "-".into(),
        })
        .collect::<Vec<_>>();
    assert!(
        labels
            == [
                "Restart Frame",
                "-",
                "Copy Call Stack",
                "-",
                "Open Disassembly View"
            ],
        "[RK-5003] the stopped frame menu lacks Restart Frame, Copy Call Stack and Open Disassembly View"
    );
}
#[test]
fn providers_stop_visible_by_default() {
    let (_tmp, h) = stopped(5);
    assert!(h.find(Role::Label, &icon("debug-stop")).is_some());
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_plain_text_debugger() {
    let (_tmp, mut h) = workspace("notes.txt", "notes");
    run(&mut h, CommandId::DEBUG_START_CONTINUE);
    wait_for(&mut h, |a| a.debug_state().configs_loaded());
    h.settle();
    assert!(
        h.app.extensions.search_query == "@category:debuggers 'Plain Text'",
        "[RK-5004] starting a plain text file without a debugger did not offer the Plain Text debugger search"
    );
}
const LSP: &str = r#"
mode=sys.argv[2]
features=json.loads(mode) if mode.startswith("{") else {}
def pos(line,column):return dict(line=line,character=column)
def span(line,col,n):return {"start":pos(line,col),"end":pos(line,col+n)}
uri=None
pending=None
for msg in messages():
    method=msg.get("method")
    params=msg.get("params") or {}
    if method=="exit":break
    if method=="textDocument/didOpen" and not uri:uri=params["textDocument"]["uri"]
    if "id" not in msg:continue
    reply={"jsonrpc":"2.0","id":msg["id"],"result":None}
    if method=="initialize":
        reply["result"]={"capabilities":{"textDocumentSync":2,"referencesProvider":True,
            "renameProvider":{"prepareProvider":True} if mode=="reject" else True,
            "inlayHintProvider":True,"workspaceSymbolProvider":True}}
        if mode.startswith("definition"):reply["result"]["capabilities"]["definitionProvider"]=True
        reply["result"]["capabilities"].update(features.get("advertise",{}))
    if method in features.get("responses",{}):reply["result"]=features["responses"][method]
    if method=="textDocument/definition":
        reply["result"]=[dict(uri=uri,range=span(0,0,3))]
        if mode=="definition-delay":
            pending=reply
            continue
        if mode=="definition-empty":reply["result"]=[]
        if mode=="definition-jar":
            reply["result"]=[dict(uri="jar:/libs/stdlib-sources.jar!/kotlin/io/Console.kt",range=span(1,4,7))]
    if method=="textDocument/prepareRename" and mode=="reject":
        del reply["result"]
        reply["error"]={"code":-32602,"message":"You cannot rename this element."}
    if method=="textDocument/inlayHint":
        reply["result"]=[dict(position=pos(0,0),label=": number")]
    if method=="textDocument/references":
        hits=[(0,0)] if mode=="external" else [(1,4),(2,0)]
        reply["result"]=[dict(uri=uri,range=span(line,c,3)) for line,c in hits]
    if method=="workspace/symbol":
        if params["query"]=="releaseDefinition" and pending:
            send(pending)
            pending=None
        reply["result"]=[dict(name=params["query"],kind=12,location=dict(uri=uri,range=span(0,0,1)))]
    send(reply)
"#;
fn language(tmp: &Fixture, h: &mut Desktop, mode: &str) {
    use rscode_lsp::{LanguageServerSpec, LspSupervisor};
    let mut args = peer(tmp, LSP);
    args.push(mode.to_owned());
    let lang = rscode_syntax::LanguageId::Rust;
    let spec = LanguageServerSpec::new(lang, python(), args);
    h.app.attach_lsp_supervisor(LspSupervisor::with_specs(
        tmp.0.join("ws"),
        vec![spec],
        Box::new(|| {}),
    ));
    wait_for(h, |a| a.lsp_supervisor().unwrap().is_server_ready(lang));
    sync_lsp(h, "initializedFixture");
    assert!(
        log(tmp)
            .iter()
            .any(|m| m["method"] == "textDocument/didOpen")
    );
}
fn sync_lsp(h: &mut Desktop, tag: &str) {
    h.app.request_workspace_symbols_live(tag);
    wait_for(h, |a| !a.workspace_symbols().search(tag, 1).is_empty());
}
fn requests(tmp: &Fixture, method: &str) -> usize {
    log(tmp).iter().filter(|m| m["method"] == method).count()
}
const ORIGINAL: &str = "main();\nfunction main() {}\n";
fn renaming(mode: &str) -> (Fixture, Desktop) {
    let (tmp, mut h) = workspace("a.rs", ORIGINAL);
    language(&tmp, &mut h, mode);
    h.app.goto_line_in_active_tab(1, Some(2));
    run(&mut h, CommandId::RENAME_SYMBOL);
    sync_lsp(&mut h, "afterRenameOpen");
    (tmp, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_rename_word_without_prepare() {
    let (tmp, h) = renaming("plain");
    assert!(h.app.rename_popup().open);
    assert_eq!(h.app.rename_popup().input, "main");
    assert!(
        requests(&tmp, "textDocument/prepareRename") == 0,
        "[RK-5006] rename requested prepareRename from a server that only advertised renameProvider true"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_rename_rejected() {
    let (tmp, h) = renaming("reject");
    assert_eq!(requests(&tmp, "textDocument/prepareRename"), 1);
    assert!(
        !h.app.rename_popup().open,
        "[RK-5007] a prepareRename rejection left the rename input open"
    );
    assert!(
        h.find(Role::Label, "You cannot rename this element.")
            .is_some()
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_rename_edit_cancels() {
    let (_tmp, mut h) = renaming("plain");
    assert!(h.app.rename_popup().open);
    h.app.goto_line_in_active_tab(2, Some(19));
    assert!(
        h.app
            .apply_edit_for_test(rscode_core::EditCommand::InsertText(" ".into()))
    );
    h.settle();
    assert_eq!(text(&h), "main();\nfunction main() {} \n");
    assert!(
        !h.app.rename_popup().open,
        "[RK-5008] an editor change at the end of the second line did not cancel the rename input"
    );
}
#[test]
fn providers_rename_escape() {
    let (_tmp, mut h) = renaming("plain");
    assert!(h.app.rename_popup().open);
    h.key(cpui::Key::Escape);
    h.settle();
    assert!(!h.app.rename_popup().open);
    assert!(
        h.app
            .when_context()
            .contains(rscode_workspace::WhenContext::EDITOR_FOCUS)
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_rename_no_result() {
    let (tmp, mut h) = renaming("plain");
    let catalog = NlsCatalog::from_contents(
        "pl",
        [(
            "vs/editor/contrib/rename/browser/rename",
            [("no result", "Brak wyniku.")],
        )],
    );
    h.app.set_nls_catalog(catalog.into());
    h.app.set_rename_input_for_test("start");
    h.app.submit_rename();
    sync_lsp(&mut h, "afterRenameResult");
    assert_eq!(requests(&tmp, "textDocument/rename"), 1);
    assert_eq!(text(&h), ORIGINAL);
    assert!(
        h.app
            .notifications
            .items
            .iter()
            .any(|item| item.message == "Brak wyniku."),
        "[RK-5010] a null rename result left the document unchanged but did not notify Brak wyniku."
    );
}
fn second_document(tmp: &Fixture, h: &mut Desktop) {
    fs::write(tmp.0.join("ws/b.rs"), "foo\n").unwrap();
    h.app
        .editor_groups
        .split_active(rscode_workbench::SplitAxis::Horizontal);
    assert!(h.app.open_file(Path::new("b.rs"), true));
    h.settle();
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
}
#[test]
fn providers_reference_preview_open_model() {
    let (tmp, mut h) = workspace("a.rs", "foo\n");
    language(&tmp, &mut h, "external");
    h.app.goto_line_in_active_tab(1, Some(4));
    assert!(
        h.app
            .apply_edit_for_test(rscode_core::EditCommand::InsertText("bar".into()))
    );
    assert_eq!(text(&h), "foobar\n");
    second_document(&tmp, &mut h);
    run(&mut h, CommandId::FIND_REFERENCES);
    wait_for(&mut h, |a| a.references_popup().open);
    let items = &h.app.references_popup().items;
    assert_eq!(items.len(), 1);
    assert!(items[0].path.ends_with("a.rs"));
    assert_eq!(fs::read_to_string(tmp.0.join("ws/a.rs")).unwrap(), "foo\n");
    assert_eq!(items[0].preview, "foobar");
}
fn side_reference() -> (Fixture, Desktop) {
    let (tmp, mut h) = workspace("a.rs", "foo\nbar foo\nfoo\n");
    language(&tmp, &mut h, "references");
    run(&mut h, CommandId::FIND_REFERENCES);
    wait_for(&mut h, |a| a.references_popup().open);
    let popup = h.app.references_popup();
    assert_eq!(popup.items.len(), 2);
    assert_eq!((popup.items[1].line_0, popup.items[1].col_utf16), (2, 0));
    h.key(cpui::Key::Down);
    h.settle();
    assert_eq!(h.app.references_popup().selected, 1);
    (tmp, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_reference_open_to_side() {
    let (_tmp, mut h) = side_reference();
    let first = h.app.editor_groups.active_group_id;
    run(&mut h, CommandId("openReferenceToSide"));
    assert!(
        h.app.editor_groups.leaf_count() == 2,
        "[RK-5011] openReferenceToSide on the second reference did not create a group"
    );
    assert_ne!(h.app.editor_groups.active_group_id, first);
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .selections()
            .primary()
            .head,
        12
    );
    assert!(h.app.editor_groups.focus_group(first));
    h.settle();
    assert!(h.app.references_popup().open);
}
fn file_uri(tmp: &Fixture, file: &str) -> lsp_types::Uri {
    rscode_lsp::path_to_uri(&tmp.0.join("ws").join(file)).unwrap()
}
fn insertion(tmp: &Fixture, file: &str, col: u32, value: &str, version: Option<u64>) -> Value {
    let pos = json!({"line":0,"character":col});
    json!({"textDocument":{"uri":file_uri(tmp,file),"version":version},"edits":[{"range":{"start":pos,"end":pos},"newText":value}]})
}
fn batch(h: &mut Desktop, steps: Vec<Value>) -> bool {
    let edit = serde_json::from_value(json!({"documentChanges":steps})).unwrap();
    h.app.open_rename_preview_for_edit("batch".into(), &edit);
    let applied = h.app.apply_rename_preview_batch();
    h.settle();
    applied
}

#[test]
#[ignore = "explicit difference suite"]
fn providers_bulk_stale_edit() {
    let (tmp, mut h) = workspace("a.txt", "hell");
    let stale = h.app.active_buffer_entry().unwrap().buffer.version();
    h.type_text("# ");
    h.settle();
    assert_eq!(text(&h), "# hell");
    assert_ne!(h.app.active_buffer_entry().unwrap().buffer.version(), stale);
    let applied = batch(
        &mut h,
        vec![
            insertion(&tmp, "a.txt", 4, "o", Some(stale)),
            insertion(&tmp, "a.txt", 5, " world", None),
        ],
    );
    let current = text(&h);
    assert!(
        !applied && current == "# hell",
        "[RK-5013] stale workspace edit should leave # hell intact, got {current:?}"
    );
}
fn mixed_batch(extra: bool) -> (Fixture, Desktop) {
    let (tmp, mut h) = workspace("a.txt", "alpha");
    let create = |name: &str| json!({"kind":"create","uri":file_uri(&tmp,name)});
    let mut steps = vec![create("c.txt"), insertion(&tmp, "a.txt", 0, "1", None)];
    if extra {
        steps.push(create("d.txt"));
    }
    batch(&mut h, steps);
    (tmp, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_bulk_file_then_text() {
    let (tmp, mut h) = mixed_batch(false);
    let file = tmp.0.join("ws/c.txt");
    assert!(
        text(&h) == "1alpha" && file.exists(),
        "[RK-5014] a workspace edit requesting CreateFile then insert did not produce both 1alpha and c.txt"
    );
    run(&mut h, CommandId::UNDO);
    assert_eq!(text(&h), "alpha");
    assert!(!file.exists());
    run(&mut h, CommandId::REDO);
    assert_eq!(text(&h), "1alpha");
    assert!(file.exists());
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_bulk_text_between_creates() {
    let (tmp, mut h) = mixed_batch(true);
    let state = |h: &Desktop| {
        (
            text(h),
            tmp.0.join("ws/c.txt").exists(),
            tmp.0.join("ws/d.txt").exists(),
        )
    };
    let expected = ("1alpha".to_owned(), true, true);
    assert!(
        state(&h) == expected,
        "[RK-5015] an insert between two CreateFile operations did not produce 1alpha, c.txt and d.txt together"
    );
    run(&mut h, CommandId::UNDO);
    assert_eq!(state(&h), ("alpha".to_owned(), false, false));
    run(&mut h, CommandId::REDO);
    assert_eq!(state(&h), expected);
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_bulk_closed_model() {
    let (tmp, mut h) = workspace("a.txt", "alpha");
    let b = Path::new("b.txt");
    fs::write(tmp.0.join("ws/b.txt"), "beta").unwrap();
    assert!(h.app.open_file(b, false));
    assert!(h.app.open_file(Path::new("a.txt"), false));
    assert!(batch(
        &mut h,
        vec![
            insertion(&tmp, "a.txt", 0, "1", None),
            insertion(&tmp, "b.txt", 0, "2", None)
        ]
    ));
    assert_eq!(text(&h), "1alpha");
    assert!(h.app.open_file(b, false));
    assert_eq!(text(&h), "2beta");
    assert!(h.app.save_active_buffer());
    h.settle();
    run(&mut h, CommandId::CLOSE_ACTIVE_EDITOR);
    assert!(h.app.buffer_id_for_rel_path(b).is_none());
    assert_eq!(text(&h), "1alpha");
    run(&mut h, CommandId::UNDO);
    let restored = h
        .app
        .buffer_id_for_rel_path(b)
        .and_then(|id| h.app.buffer_text_and_dirty(id))
        .map(|pair| pair.0);
    assert!(
        text(&h) == "alpha" && restored.as_deref() == Some("beta"),
        "[RK-5016] undo did not reload the closed b.txt model and restore both texts"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_bulk_group_redo() {
    let (tmp, mut h) = workspace("a.txt", "");
    let changes = ["h", "i", "!"]
        .into_iter()
        .enumerate()
        .map(|(i, val)| insertion(&tmp, "a.txt", i as u32, val, None))
        .collect();
    assert!(batch(&mut h, changes));
    assert_eq!(text(&h), "hi!");
    run(&mut h, CommandId::UNDO);
    let undo = text(&h);
    run(&mut h, CommandId::REDO);
    let redo = text(&h);
    assert!(
        undo.is_empty() && redo == "hi!",
        "[RK-5017] grouped inserts should undo to empty and redo to hi!, got {undo:?} then {redo:?}"
    );
}

fn move_over_open(split: bool) -> (Fixture, Desktop) {
    let (tmp, mut h) = workspace("a.txt", "alpha");
    fs::write(tmp.0.join("ws/b.txt"), "beta").unwrap();
    for file in ["b.txt", "a.txt"] {
        assert!(h.app.open_file(Path::new(file), false));
    }
    assert_eq!(h.app.editor_groups.active_group().unwrap().tabs.len(), 2);
    h.settle();
    h.type_text("1");
    h.settle();
    assert_eq!(text(&h), "1alpha");
    if split {
        run(&mut h, CommandId::SPLIT_EDITOR);
        assert_eq!(h.app.editor_groups.leaf_count(), 2);
    }
    let mv = json!({"kind":"rename","oldUri":file_uri(&tmp,"a.txt"),"newUri":file_uri(&tmp,"b.txt"),"options":{"overwrite":true}});
    batch(&mut h, vec![mv]);
    (tmp, h)
}
fn moved(h: &Desktop) -> bool {
    let group = h.app.editor_groups.active_group().unwrap();
    group.tabs.len() == 1
        && group.tabs[0].rel_path == Path::new("b.txt")
        && text(h) == "1alpha"
        && h.app.active_buffer_entry().unwrap().buffer.is_dirty()
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_bulk_move_dirty() {
    let (_tmp, h) = move_over_open(false);
    assert!(
        moved(&h),
        "[RK-5018] workspace RenameFile overwrite did not replace the open target with the dirty source"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_bulk_move_split() {
    let (_tmp, h) = move_over_open(true);
    let groups = &h.app.editor_groups;
    let first = groups.root.find_group(groups.leaf_ids()[0]).unwrap();
    assert!(
        moved(&h) && first.tabs.len() == 1 && first.tabs[0].rel_path == Path::new("b.txt"),
        "[RK-5019] workspace RenameFile did not reconcile the open target in both groups"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_bulk_delete_parent() {
    let (tmp, mut h) = workspace("a.txt", "alpha");
    h.type_text("1");
    h.settle();
    assert_eq!(text(&h), "1alpha");
    assert!(h.app.active_buffer_entry().unwrap().buffer.is_dirty());
    let deletion = json!({"kind":"delete","uri":file_uri(&tmp,""),"options":{"recursive":true}});
    batch(&mut h, vec![deletion]);
    assert!(
        h.app
            .active_buffer_entry()
            .is_some_and(|e| !e.buffer.is_dirty() && e.buffer.text() == "1alpha"),
        "[RK-5020] workspace DeleteFile on the parent should keep the modified text but soft-revert its dirty state"
    );
}

fn undo_stops(groups: &[&[&str]]) -> Vec<String> {
    let (tmp, mut h) = workspace("a.txt", "");
    let mut expected = String::new();
    for group in groups {
        let mut entries = Vec::new();
        for fragment in *group {
            entries.push(insertion(
                &tmp,
                "a.txt",
                expected.len() as u32,
                fragment,
                None,
            ));
            expected.push_str(fragment);
        }
        assert!(batch(&mut h, entries));
        assert_eq!(text(&h), expected);
    }
    groups
        .iter()
        .map(|_| {
            run(&mut h, CommandId::UNDO);
            text(&h)
        })
        .collect()
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_bulk_sequence() {
    let undo = undo_stops(&[&["hell", "o"], &[" world"], &["!"]]);
    assert!(
        undo == ["hello world", "hello", ""],
        "[RK-5021] three workspace batches should undo to hello world, hello and empty, got {undo:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_bulk_before_stop() {
    let undo = undo_stops(&[&["h", "i"], &[" ", "y", "o"], &["!"]]);
    assert!(
        undo == ["hi yo", "hi", ""],
        "[RK-5022] undo should respect the group before the space in hi yo!, got {undo:?}"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn providers_word_navigation() {
    let (_tmp, mut h) = workspace("a.txt", "foo bar foo\n\nfoo\n");
    h.app.goto_line_in_active_tab(1, Some(1));
    h.settle();
    assert!(
        h.app
            .when_context()
            .contains(rscode_workspace::WhenContext::EDITOR_FOCUS)
    );
    let mut heads = vec![];
    for key in ["f7", "f7", "f7", "shift-f7"] {
        shortcut(&mut h, key);
        heads.push(
            h.app
                .active_buffer_entry()
                .unwrap()
                .buffer
                .selections()
                .primary()
                .head,
        );
    }
    assert!(
        heads == [8, 13, 0, 13],
        "[RK-5026] F7 and Shift+F7 should wrap among three occurrences of foo, got offsets {heads:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_gutter_while_paused() {
    let (_tmp, mut h) = stopped(1);
    let rect = h.app.active_tab_view().unwrap().last_rect;
    let target = (
        rect.x + 6.,
        rect.y + h.app.active_editor_settings().render.line_height * 1.5,
    );
    h.secondary_click_at(target);
    h.settle();
    use rscode_workbench::vsc_ui::floating_menu::{VscMenuEntry, active_menu_entries};
    let labels = active_menu_entries()
        .into_iter()
        .map(|e| match e {
            VscMenuEntry::Item { label, .. } => label,
            _ => "---".into(),
        })
        .collect::<Vec<_>>();
    assert!(
        labels
            == [
                "Add Breakpoint",
                "Add Conditional Breakpoint...",
                "Add Logpoint...",
                "Add Triggered Breakpoint...",
                "---",
                "Run to Line"
            ],
        "[RK-5027] empty second line gutter lacked the four breakpoint actions and Run to Line in a paused session"
    );
}

fn hint(line: u32, col: u32, value: &str) -> lsp_types::InlayHint {
    serde_json::from_value(json!({"position":{"line":line,"character":col},"label":value})).unwrap()
}
fn set_hints(h: &mut Desktop, hints: Vec<lsp_types::InlayHint>) {
    let id = h.app.active_buffer_id().unwrap();
    h.app.inlay_hints_mut_for_test().set_hints(id, hints);
    h.settle();
}

// Compare each anchor to the same label at a line end of exactly the requested column.
// The reference row removes assumptions about the current font and editor gutters.
fn check_anchor(col: u32, label: &str) -> bool {
    let source = "let value = f(arg);";
    let (_tmp, mut h) = workspace("a.txt", &format!("{source}\n{}", &source[..col as usize]));
    h.app.set_editor_cursor_blinking(false);
    h.settle();
    let before = h.snapshot().pixels.clone();
    set_hints(&mut h, vec![hint(0, col, label), hint(1, col, label)]);
    let rect = h.app.active_tab_view().unwrap().last_rect;
    let s = h.snapshot();
    let x_start = |row: usize| {
        let y = rect.y as usize + 10 + 20 * row;
        (rect.x as usize..rect.right() as usize)
            .find(|&x| {
                let i = y * s.width as usize + x;
                before[i] != s.pixels[i]
            })
            .expect("inlay label changed the editor row")
    };
    x_start(0) == x_start(1)
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_hint_word() {
    let after = check_anchor(9, ": number");
    let before = check_anchor(14, "x:");
    assert!(
        after && before,
        "[RK-5030] inline labels did not align after value and before arg"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_hint_equals() {
    assert!(
        check_anchor(10, "x"),
        "[RK-5031] the inlay label was not anchored at the equals token"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn providers_frame_column_arrow() {
    let suffix = |column| {
        let (tmp, mut h) = workspace("a.js", "let a = f();\n  g();\n");
        h.app.set_editor_cursor_blinking(false);
        launch_column(&tmp, &mut h, 1, column, "breakpoint");
        assert_eq!(h.app.debug_state().call_stack[0].col, column);
        let r = h.app.active_tab_view().unwrap().last_rect;
        let snap = h.snapshot();
        let top = r.y as usize;
        let x0 = r.x as usize;
        let last = (x0 + 60..x0 + 260)
            .rev()
            .find(|&x| {
                (top + 3..top + 17).any(|y| {
                    let i = y * snap.width as usize;
                    snap.pixels[i + x] != snap.pixels[i + x0 + 270]
                })
            })
            .expect("visible statement");
        last - x0
    };
    let start = suffix(1);
    let middle = suffix(9);
    assert!(
        middle >= start + 17 && middle <= start + 20,
        "[RK-5033] stopping at column 9 did not reserve the expected 18.4 px before f()"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_inlay_inactive_group() {
    let (tmp, mut h) = workspace("a.rs", "let x = 1;\n");
    h.app.set_editor_cursor_blinking(false);
    let first = h.app.editor_groups.active_group_id;
    second_document(&tmp, &mut h);
    let second = h.app.editor_groups.active_group_id;
    let before = h.snapshot().pixels.clone();
    set_hints(&mut h, vec![hint(0, 0, ": number")]);
    let rect = h.app.active_tab_view().unwrap().last_rect;
    let snapshot = |h: &Desktop, pixels: &[u32]| {
        let mut row = Vec::new();
        for y in rect.y as usize + 2..rect.y as usize + 18 {
            let i = y * h.snapshot().width as usize + rect.x as usize;
            row.extend_from_slice(&pixels[i + 66..i + 180]);
        }
        row
    };
    assert_ne!(snapshot(&h, &before), snapshot(&h, &h.snapshot().pixels));
    assert!(h.app.editor_groups.focus_group(first));
    h.settle();
    assert_ne!(first, second);
    let visible = snapshot(&h, &h.snapshot().pixels);
    h.app.toggle_inlay_hints();
    h.settle();
    assert!(
        visible == snapshot(&h, &h.snapshot().pixels),
        "[RK-5034] the inactive side group still painted its hint after focus returned to the other editor"
    );
}
fn marker_fixture(lines: &[(u32, u32, u32, &str)]) -> (Fixture, Desktop) {
    let (tmp, mut h) = workspace("a.txt", &["let value = 1;"; 20].join("\n"));
    let root = tmp.0.join("ws");
    let items=lines.iter().map(|&(line,start,end,msg)| {
 let severity=match line{5=>2,9=>3,_=>1};
 serde_json::from_value(json!({"range":{"start":{"line":line-1,"character":start-1},"end":{"line":line-1,"character":end-1}},"severity":severity,"message":msg})).unwrap()
 }).collect();
    h.app
        .diagnostics_mut_for_test()
        .set_diagnostics(root.join("a.txt"), Some(&root), items);
    h.settle();
    assert_eq!(h.app.diagnostics().rows().len(), lines.len());
    (tmp, h)
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_marker_scroll_message() {
    let message = (1..=40)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let (_tmp, mut h) = marker_fixture(&[(1, 1, 4, &message)]);
    run(&mut h, CommandId("editor.action.marker.next"));
    let r = h.app.active_tab_view().unwrap().last_rect;
    let visible = h.all(Role::Label).iter().any(|e| {
        e.name().is_some_and(|s| s.starts_with("line 1"))
            && r.contains(e.center().0, e.center().1)
            && e.rect().h > 0.
    });
    assert!(
        visible,
        "[RK-5035] Next Problem did not lay out the 40-line marker message inside the editor"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_marker_wrap() {
    let (_tmp, mut h) =
        marker_fixture(&[(2, 1, 4, "error"), (5, 1, 4, "warning"), (9, 1, 4, "info")]);
    h.app.goto_line_in_active_tab(3, Some(1));
    let mut lines = Vec::new();
    for _ in 0..3 {
        run(&mut h, CommandId("editor.action.marker.next"));
        lines.push(
            h.app
                .editor_groups
                .active_group()
                .unwrap()
                .active_tab_ref()
                .unwrap()
                .cursor_line,
        );
    }
    assert!(
        lines == [5, 9, 2],
        "[RK-5036] Next Problem from line 3 should visit lines 5, 9 and 2, got {lines:?}"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn providers_add_configuration() {
    let (tmp, mut h) = workspace("a.js", "x");
    let path = tmp.0.join("ws/.vscode/launch.json");
    fs::create_dir(path.parent().unwrap()).unwrap();
    let initial = r#"{"version":"0.2.0","configurations":[]}"#;
    fs::write(&path, initial).unwrap();
    assert!(h.app.open_file(Path::new(".vscode/launch.json"), false));
    h.settle();
    let draft = r#"{ /* é [ */ "configurations": [{"name":"keep"}]}"#;
    shortcut(&mut h, "cmd-a");
    assert!(
        h.app
            .apply_edit_for_test(rscode_core::EditCommand::InsertText(draft.into()))
    );
    assert_eq!(text(&h), draft);
    run(&mut h, CommandId("debug.addConfiguration"));
    assert_eq!(fs::read_to_string(path).unwrap(), initial);
    assert!(text(&h).contains("\"keep\""));
    assert!(
        text(&h)
            .lines()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|l| l[0].trim_end().ends_with('[') && l[1].trim().is_empty())
            && h.app.completion_popup().open,
        "[RK-5037] Add Configuration did not insert a blank array line with suggestions in the unsaved launch draft"
    );
}

fn comment_style(rules: Value, semantic: Value) -> rscode_theme::HighlightStyle {
    let source = json!({"name":"fixture","tokenColors":rules,"semanticTokenColors":semantic});
    let theme = rscode_theme::ThemeLoader::load_from_jsonc("fixture", &source.to_string()).unwrap();
    theme.style_for(rscode_theme::SyntaxCapture::Comment.style_id())
}
#[test]
fn providers_semantic_properties() {
    let rules = json!([{"scope":"comment","settings":{"foreground":"#ff0000","fontStyle":"bold underline"}}]);
    let base = comment_style(rules.clone(), json!({}));
    assert_eq!(base.fg, Some(rscode_theme::Rgba8::rgb(0xff0000)));
    assert!(base.bold && base.underline && !base.italic);
    let over = json!({"comment":{"foreground":"#0000ff","italic":true,"underline":false}});
    let merged = comment_style(rules, over.clone());
    assert_eq!(merged.fg, Some(rscode_theme::Rgba8::rgb(0xff)));
    assert!(merged.bold && merged.italic && !merged.underline);
    let outside = comment_style(json!([]), over);
    assert_eq!(outside.fg, merged.fg);
    assert!(!outside.bold && outside.italic && !outside.underline);
}
#[test]
fn providers_semantic_not_bold() {
    let rules = json!([{"scope":"comment","settings":{"fontStyle":"bold"}}]);
    assert!(comment_style(rules.clone(), json!({})).bold);
    for bold in [false, true] {
        let overlay = json!({"comment":{"bold":bold}});
        assert_eq!(comment_style(rules.clone(), overlay.clone()).bold, bold);
        assert_eq!(comment_style(json!([]), overlay).bold, bold);
    }
}
