use super::{
    Desktop, arguments, barrier, isolated, prepare, sidebar, start, stopped,
    support::{desktop, icon, label},
};
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use serde_json::{Value, json};
use std::{fs, path::Path, time::Duration};

fn mount(app: &mut WorkbenchApp, root: &Path, name: &str, contributes: Value) {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    let manifest =
        json!({"name":name,"publisher":"test","version":"1.0.0","contributes":contributes});
    fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
    let id = rscode_vsix::ExtensionId::new("test", name);
    app.mount_and_hot_reload_package(rscode_vsix::InstalledVsixPackage {
        id: id.clone(),
        version: "1.0.0".into(),
        display_name: name.into(),
        install_dir: dir,
        has_ignored_js_entrypoint: false,
        contributes: serde_json::from_value(manifest["contributes"].clone()).unwrap(),
    });
    assert!(app.extensions.installed.iter().any(|e| e.pkg.id == id));
}

fn visible(h: &Desktop, text: &str) -> bool {
    let area = h.app.last_layout.side_bar_rect.unwrap();
    h.all(Role::Label)
        .into_iter()
        .any(|e| e.name() == Some(text) && area.contains(e.center().0, e.center().1))
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_more_offline_welcome_conditions() {
    isolated(|root| {
        let mut app = WorkbenchApp::with_options(
            vec![],
            Platform::MacOs,
            Some(root.join("settings.json")),
            Some(root.join("session.jsonc")),
            false,
        );
        app.set_extensions_dir(root.join("extensions"));
        let rows = [
            (
                "workbench-key",
                json!({"view":"debug","when":"workbenchState == 'empty'","contents":"On a workbench key"}),
            ),
            (
                "unset-key",
                json!({"view":"debug","when":"someKeyNobodySets == 'yes'","contents":"On an unset key"}),
            ),
            ("no-when", json!({"view":"debug","contents":"With no when"})),
        ];
        for (name, row) in rows {
            mount(&mut app, root, name, json!({"viewsWelcome":[row]}));
        }
        let mut h = desktop(app);
        sidebar(&mut h);
        assert_eq!(h.app.menu_when_env().workspace_folder_count, 0);
        assert!(visible(&h, "JavaScript Debug Terminal"));
        assert!(
            visible(&h, "On a workbench key")
                && visible(&h, "With no when")
                && !visible(&h, "On an unset key"),
            "[RK-8220] empty Debug view did not draw the conditional and unconditional viewsWelcome contributions"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_more_breakpoint_warning_waits_four_seconds() {
    isolated(|root| {
        let mut h = prepare(root, "1\n2\n3\n4\n5\n6\n", &json!({}));
        let warning = "Some breakpoints are unbound.";
        mount(
            &mut h.app,
            root,
            "node",
            json!({"debuggers":[{"type":"node","languages":["javascript"],
            "strings":{"unverifiedBreakpoints":warning}}]}),
        );
        start(&mut h);
        sidebar(&mut h);
        let side = h.app.last_layout.side_bar_rect.unwrap();
        let header = label(&h, side, "BREAKPOINTS");
        let warning_shown = |h: &Desktop| {
            let glyph = icon("warning");
            h.all(Role::Label).into_iter().any(|e| {
                let (x, y) = e.center();
                side.contains(x, y)
                    && (e.name() == Some(warning)
                        || (e.name() == Some(glyph.as_str())
                            && (y - header.y - header.h / 2.).abs() < 10.))
            })
        };
        assert!(!warning_shown(&h));
        h.app.toggle_breakpoint_at(Path::new("a.js"), 5);
        barrier(&mut h);
        let req = arguments(root, "setBreakpoints");
        assert_eq!(req.last().unwrap()["breakpoints"][0]["line"], 5);
        assert!(visible(&h, "a.js:5"));
        h.advance(Duration::from_millis(3999));
        assert!(!warning_shown(&h));
        h.advance(Duration::from_millis(1));
        assert!(
            warning_shown(&h),
            "[RK-8222] Debug breakpoints header had no warning after 4 s for an unverified JavaScript breakpoint"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn debug_more_disassembly_around_stopped_frame() {
    isolated(|root| {
        let mut h = stopped(
            root,
            &json!({
                "capabilities":{"supportsDisassembleRequest":true,"supportsInstructionBreakpoints":true},
                "frame":{"instructionPointerReference":"0x1000","source":null}
            }),
        );
        assert_eq!(h.app.debug_state().active_frame_id(), Some(9));
        h.app
            .execute_command(CommandId("debug.action.openDisassemblyView"));
        h.settle();
        barrier(&mut h);
        let calls = arguments(root, "disassemble");
        assert!(
            calls.iter().any(|args| args["memoryReference"] == "0x1000"),
            "[RK-8223] Open Disassembly View did not request instructions for the stopped frame at 0x1000"
        );
        for addr in ["0xffc", "0x1000", "0x1004"] {
            assert!(
                h.all(Role::Label)
                    .into_iter()
                    .any(|e| e.name().is_some_and(|s| s.starts_with(addr)))
            );
        }
    });
}
