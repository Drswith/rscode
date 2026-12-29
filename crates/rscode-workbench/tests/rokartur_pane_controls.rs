//! User-facing panes and dialogs adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{WorkbenchApp, begin_scm_graph_geom_capture, take_scm_graph_geom_capture};
use rscode_workspace::{CommandId, Platform};
use std::{env, fs, path::Path, process::Command};
use support::{Desktop, center, desktop, fixture, label, shortcut, wait_for};

// WorkspaceIndex also starts a Git reader. Run the whole case under an isolated
// home so even commands launched internally inherit the same Git restrictions.
fn isolated(run: impl FnOnce(&Path)) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if env::var("RSCODE_SURFACE_CHILD").as_deref() == Ok(name) {
        assert!(env::current_dir().unwrap().join("hooks").is_dir());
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
        .env("RSCODE_SURFACE_CHILD", name)
        .env("HOME", root)
        .env("USERPROFILE", root)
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

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn repo(dir: &Path, files: &[&str]) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "--template=", "-b", "main"]);
    git(dir, &["config", "user.name", "Fixture"]);
    git(dir, &["config", "user.email", "test@example.invalid"]);
    for name in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "a\n").unwrap();
    }
    git(dir, &["add", "--", "."]);
    git(dir, &["commit", "--allow-empty", "-m", "initial"]);
}

fn launch(root: &Path) -> Desktop {
    let mut app = WorkbenchApp::with_options(
        vec![root.join("project")],
        Platform::MacOs,
        Some(root.join("settings.json")),
        Some(root.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(root.join("History"));
    app.set_extensions_dir(root.join("extensions"));
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() >= 3)
    });
    h.frame();
    h.settle();
    h
}
fn start(root: &Path, git: bool) -> Desktop {
    let dir = root.join("project");
    let files = ["a.txt", "b.txt", "c.txt"];
    if git {
        repo(&dir, &files);
        fs::write(dir.join("a.txt"), "edit\n").unwrap();
    } else {
        fs::create_dir_all(&dir).unwrap();
        for s in files {
            fs::write(dir.join(s), "text\n").unwrap();
        }
    }
    let settings = serde_json::json!({
        "workbench.experimental.modernUI":true,
        "explorer.openEditors.visible":2,
        "explorer.openEditors.minVisible":0
    });
    fs::write(root.join("settings.json"), settings.to_string()).unwrap();
    launch(root)
}
fn drag(h: &mut Desktop, from: (f32, f32), to: (f32, f32)) {
    h.move_to(from);
    h.press_at(from);
    h.frame();
    h.move_to(to);
    h.frame();
    h.release_at(to);
    h.settle();
    h.frame();
    h.settle();
}
fn fit(h: &mut Desktop, height: f32) {
    let diff = height - h.app.explorer_panes.stack.last_total_height;
    h.resize(1024., h.snapshot().height as f32 + diff);
    h.frame();
    h.settle();
    h.frame();
    h.settle();
    assert_eq!(h.app.explorer_panes.stack.last_total_height, height);
}

fn visible_headers<const N: usize>(h: &Desktop) -> [String; N] {
    let s = h.app.explorer_panes.stack;
    assert_eq!(s.last_count, N);
    std::array::from_fn(|i| {
        let r = s.header_rects[i];
        assert_eq!(r.h, 28.);
        h.all(Role::Label)
            .into_iter()
            .find_map(|e| {
                let n = e.name()?;
                (r.contains(e.center().0, e.center().1)
                    && ["Open Editors", "project", "Outline", "Timeline"].contains(&n))
                .then(|| n.to_owned())
            })
            .expect("Explorer pane title")
    })
}

// Measure the actual header-to-header distances, rounded to display pixels.
fn sizes<const N: usize>(h: &Desktop) -> [i32; N] {
    let s = h.app.explorer_panes.stack;
    assert_eq!(s.last_count, N);
    std::array::from_fn(|i| {
        let header = s.header_rects[i];
        let bottom = if i + 1 < N {
            s.header_rects[i + 1].y
        } else {
            s.header_rects[0].y + s.last_total_height
        };
        assert!((s.body_rects[i].bottom() - bottom).abs() < 0.001);
        (bottom - header.y).round() as i32
    })
}

#[test]
fn explorer_collapsed_headers_leave_the_rest_to_files() {
    isolated(|root| {
        let mut h = start(root, false);
        fit(&mut h, 662.);
        assert_eq!(visible_headers(&h), ["project", "Outline", "Timeline"]);
        let s = h.app.explorer_panes.stack;
        label(&h, s.body_rects[0], "a.txt");
        assert_eq!(s.body_rects[1].h, 0.);
        assert_eq!(s.body_rects[2].h, 0.);
        assert_eq!(sizes(&h), [606, 28, 28]);
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn explorer_restores_sash_then_reorders_collapsed_timeline() {
    isolated(|root| {
        let mut h = start(root, false);
        fit(&mut h, 662.);
        let r = label(&h, h.app.explorer_panes.stack.header_rects[1], "Outline");
        h.click_at(center(r));
        h.settle();
        let s = h.app.explorer_panes.stack;
        let p = center(s.sash_rects[0].unwrap());
        let shift = s.header_rects[0].y + 300. - s.header_rects[1].y;
        drag(&mut h, p, (p.0, p.1 + shift));
        assert_eq!(sizes(&h), [300, 334, 28]);
        h.app.save_session_now().unwrap();
        drop(h);

        let mut h = launch(root);
        fit(&mut h, 662.);
        assert_eq!(visible_headers(&h), ["project", "Outline", "Timeline"]);
        assert_eq!(sizes(&h), [300, 334, 28]);
        let s = h.app.explorer_panes.stack;
        let src = center(label(&h, s.header_rects[2], "Timeline"));
        let folder = s.header_rects[0];
        drag(&mut h, src, (src.0, folder.y + 4.));
        let order = visible_headers::<3>(&h);
        let heights = sizes::<3>(&h);
        assert!(
            order == ["Timeline", "project", "Outline"]
                && heights == [28, 300, 334]
                && h.app.explorer_panes.stack.body_rects[0].h == 0.,
            "[RK-9900] Moving collapsed Timeline above Files should retain 28, 300, 334 pixels, got {order:?} {heights:?}"
        );
    });
}

#[test]
fn explorer_open_editors_body_clamp_reallocates_space_to_files() {
    use rscode_workbench::vsc_ui::floating_menu::active_menu_rect;
    isolated(|root| {
        let mut h = start(root, false);
        fit(&mut h, 600.);
        for file in ["a.txt", "b.txt", "c.txt"] {
            assert!(h.app.open_file(Path::new(file), false));
            h.settle();
        }
        for name in ["Open Editors", "Outline", "Timeline"] {
            let side = h.app.last_layout.side_bar_rect.unwrap();
            h.click_at((side.right() - 22., side.y + 17.));
            h.settle();
            let r = label(
                &h,
                active_menu_rect().expect("Explorer visibility menu"),
                name,
            );
            h.click_at(center(r));
            h.settle();
        }
        assert_eq!(visible_headers(&h), ["Open Editors", "project"]);
        let s = h.app.explorer_panes.stack;
        let rows = ["a.txt", "b.txt", "c.txt"].map(|n| label(&h, s.body_rects[0], n));
        assert_eq!(rows[2].y - rows[0].y, 44.);
        // The two visible rows setting and three open editors give the
        // upstream body's 44..=66px bounds. No open editors gives 0..=0px.
        let full = sizes::<2>(&h);
        h.app.execute_command(CommandId::CLOSE_ALL_EDITORS);
        h.frame();
        h.settle();
        assert!(h.all(Role::Label).into_iter().all(|e| {
            !h.app.explorer_panes.stack.body_rects[0].contains(e.center().0, e.center().1)
                || !e.name().is_some_and(|s| s.ends_with(".txt"))
        }));
        let empty = sizes::<2>(&h);
        for chevron in ["chevron-right", "chevron-down"] {
            let r = label(
                &h,
                h.app.explorer_panes.stack.header_rects[0],
                "Open Editors",
            );
            h.click_at(center(r));
            h.frame();
            h.settle();
            label(
                &h,
                h.app.explorer_panes.stack.header_rects[0],
                &support::icon(chevron),
            );
        }
        let reopened = sizes::<2>(&h);
        assert!(
            full == [94, 506] && empty == [28, 572] && reopened == [28, 572],
            "[RK-9901] Expected 94 and 506 then 28 and 572 twice, got {full:?} with three editors, {empty:?} empty and {reopened:?} reopened"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_history_split_accounts_for_the_bottom_gap() {
    isolated(|root| {
        let mut h = start(root, true);
        fit(&mut h, 662.);
        // The same sidebar body hosts Explorer and Source Control.
        let top = h.app.explorer_panes.stack.header_rects[0].y;
        let side = h.app.last_layout.side_bar_rect.unwrap();
        h.app.execute_command(CommandId::VIEW_SCM);
        wait_for(&mut h, |a| {
            a.scm_view().snapshot().is_some() && a.scm_view().commit_input_rect.is_some()
        });
        h.frame();
        h.settle();
        assert_eq!(side, h.app.last_layout.side_bar_rect.unwrap());
        begin_scm_graph_geom_capture();
        h.frame();
        let graph = take_scm_graph_geom_capture().header_rect.unwrap();
        label(&h, graph, "Graph");
        label(&h, Rect::new(side.x, top, side.w, graph.h), "Changes");
        assert!(label(&h, side, "a.txt").bottom() < graph.y);
        let split = graph.y - top;
        let actual = [split, 662. - split];
        assert!(
            actual == [328., 334.],
            "[RK-9902] Equal-weight Changes and Graph panes should occupy 328 and 334 pixels including the bottom gap, got {actual:?}"
        );
    });
}

#[test]
fn dialog_cancel_is_next_to_the_rightmost_primary_button() {
    isolated(|root| {
        let mut h = start(root, false);
        // The prompt requires the last copy of a.txt to be in the closing group.
        assert!(h.app.open_file(Path::new("b.txt"), false));
        h.app.execute_command(CommandId::SPLIT_EDITOR);
        assert!(h.app.open_file(Path::new("a.txt"), false));
        h.settle();
        h.type_text("x");
        shortcut(&mut h, "cmd-k");
        shortcut(&mut h, "w");
        assert!(
            h.find(
                Role::Label,
                "Do you want to save the changes you made to a.txt?"
            )
            .is_some()
        );
        let [primary, discard, cancel] = ["Save All & Close", "Don't Save", "Cancel"]
            .map(|n| h.find(Role::Label, n).unwrap().rect());
        assert_eq!(primary.y, discard.y);
        assert_eq!(primary.y, cancel.y);
        let mut row = [
            (discard.x, "discard"),
            (cancel.x, "cancel"),
            (primary.x, "primary"),
        ];
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        let order = row.map(|(_, n)| n);
        assert!(
            discard.right() < cancel.x && cancel.right() < primary.x,
            "[RK-9903] The macOS three-button close dialog should place Cancel between Don't Save and Save All & Close, got {order:?}"
        );
    });
}

// Finite local DAP peer. It never starts a debuggee or opens a socket.
const ADAPTER: &str = r#"
import json,sys
def emit(**fields):
    emit.seq += 1
    raw = json.dumps(dict(seq=emit.seq, **fields)).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n'%len(raw)+raw)
    sys.stdout.buffer.flush()
emit.seq=0
for line in sys.stdin.buffer:
    size = int(line.split(b':')[1])
    assert not sys.stdin.buffer.readline().strip()
    msg = json.loads(sys.stdin.buffer.read(size))
    cmd = msg['command']
    data = {}
    if cmd == 'initialize':
        data = dict(supportsConfigurationDoneRequest=True,supportsLoadedSourcesRequest=True)
    if cmd == 'setBreakpoints':
        data = dict(breakpoints=[dict(verified=True,line=b['line']) for b in msg['arguments']['breakpoints']])
    if cmd == 'stackTrace':
        data = dict(stackFrames=[dict(id=1,name='sample',source=dict(name='sample.js',path=sys.argv[1]),line=2,column=1)])
    if cmd == 'scopes': data = dict(scopes=[])
    if cmd == 'loadedSources': data = dict(sources=[dict(name='sample.js',path=sys.argv[1])])
    emit(type='response',request_seq=msg['seq'],success=True,command=cmd,body=data)
    if cmd == 'initialize': emit(type='event',event='initialized',body={})
    if cmd == 'configurationDone': emit(type='event',event='stopped',body=dict(threadId=1,reason='breakpoint'))
    if cmd == 'disconnect': break
"#;
#[test]
#[ignore = "explicit difference suite"]
fn debug_stopped_session_uses_five_weighted_panes() {
    isolated(|root| {
        let dir = root.join("project");
        fs::create_dir_all(dir.join(".vscode")).unwrap();
        let file = dir.join("sample.js");
        fs::write(&file, "let x=1;\nx++;\nx++;\n").unwrap();
        let program = if cfg!(windows) { "python" } else { "python3" };
        let config = serde_json::json!({
            "configurations":[ {
                "type":"node", "name":"Test", "request":"launch",
                "adapterProgram":program,
                "adapterArgs":["-I","-S","-u","-c",ADAPTER,rscode_dap::strip_windows_verbatim_prefix(&file)]
            } ]
        });
        fs::write(dir.join(".vscode/launch.json"), config.to_string()).unwrap();
        let mut h = start(root, false);
        // The launch selector (26px) and gap (6px) precede the 662px pane area.
        fit(&mut h, 662. + 32.);
        let top = h.app.explorer_panes.stack.header_rects[0].y + 32.;
        assert!(h.app.open_file(Path::new("sample.js"), false));
        h.settle();
        h.app.load_debug_launch_configs();
        wait_for(&mut h, |app| !app.debug_state().launch_configs.is_empty());
        h.app
            .attach_dap_supervisor(rscode_dap::DapSupervisor::new(dir, Box::new(|| {})));
        for i in 1..=3 {
            if i > 1 {
                h.key(Key::Down);
            }
            h.key(Key::F9);
            h.settle();
        }
        h.app.execute_command(CommandId::DEBUG_START_CONTINUE);
        wait_for(&mut h, |a| {
            a.debug_state().status == rscode_workbench::DebugSessionStatus::Stopped
                && a.debug_state().active_frame_id().is_some()
        });
        h.app.execute_command(CommandId::VIEW_DEBUG);
        h.frame();
        h.settle();
        let side = h.app.last_layout.side_bar_rect.unwrap();
        let [variables, watch, stack, breaks] =
            ["VARIABLES", "WATCH", "CALL STACK", "BREAKPOINTS"].map(|n| label(&h, side, n));
        assert!(variables.y >= top && label(&h, side, "sample").y > stack.y);
        let list = Rect::new(
            side.x,
            breaks.bottom(),
            side.w,
            side.bottom() - breaks.bottom(),
        );
        let bp = ["sample.js:1", "sample.js:2", "sample.js:3"].map(|n| label(&h, list, n));
        assert!(bp[0].y < bp[1].y && bp[1].y < bp[2].y);
        // Header offsets give the heights of the preceding panes independently
        // of whether Loaded Scripts is rendered by this workbench.
        let scripts = h
            .all(Role::Label)
            .into_iter()
            .find(|e| {
                side.contains(e.center().0, e.center().1)
                    && e.name()
                        .is_some_and(|n| n.eq_ignore_ascii_case("Loaded Scripts"))
            })
            .map(|e| e.rect());
        let first = [watch.y - variables.y, stack.y - watch.y];
        let last = scripts.map(|r| {
            [
                r.y - stack.y,
                breaks.y - r.y,
                662. - (breaks.y - variables.y),
            ]
        });
        assert!(
            first == [201., 148.] && last == Some([191., 28., 94.]),
            "[RK-9904] A stopped session with loaded sources and three breakpoint rows should allocate 201, 148, 191, 28 and 94 pixels to the five Debug panes, got {first:?} then {last:?} for the split around Loaded Scripts"
        );
    });
}
