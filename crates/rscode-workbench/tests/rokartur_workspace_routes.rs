//! Editor rendering and media labels adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;

use cpui::{Font, Rect};
use cpui_test::Role;
use rscode_workbench::WorkbenchApp;
use rscode_workspace::{CommandId, Platform};
use std::{env, fs, path::Path, process::Command};
use support::{Desktop, caret, center, desktop, fixture, label, wait_for};

// WorkspaceIndex also starts a Git reader. Run the whole case under an isolated
// home so even commands launched internally inherit the same Git restrictions.
fn isolated(run: impl FnOnce(&Path)) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if env::var("RSCODE_FILES_CHILD").as_deref() == Ok(name) {
        assert!(env::current_dir().unwrap().join("hooks").is_dir());
        let project = fixture();
        run(&project.0);
        return;
    }
    let home = fixture();
    let root = &home.0;
    let user = root.join("a");
    fs::create_dir_all(user.join("src")).unwrap();
    fs::create_dir(root.join("ab")).unwrap();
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
        .env("RSCODE_FILES_CHILD", name)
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

fn start(root: &Path, path: &str, bytes: &[u8]) -> Desktop {
    let ws = root.join("repo");
    fs::create_dir_all(&ws).unwrap();
    fs::write(ws.join(path), bytes).unwrap();
    fs::write(root.join("settings.json"), "{}").unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![ws],
        Platform::MacOs,
        Some(root.join("settings.json")),
        Some(root.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(root.join("History"));
    app.set_extensions_dir(root.join("extensions"));
    app.set_extensions_transport(Arc::new(Offline));
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() > 0)
    });
    h.frame();
    h.settle();
    h
}

fn configure(h: &mut Desktop, relative: bool) {
    let settings = serde_json::json!({
    "editor.fontFamily":"","editor.cursorBlinking":"solid","editor.renderLineHighlight":"none","editor.lineHeight":20,
    "editor.cursorStyle":if relative{"block"}else{"line"},"editor.lineNumbers":if relative{"relative"}else{"on"},
    "zenMode.hideLineNumbers":true,
    "workbench.colorCustomizations":{"editorCursor.foreground":"#FF0033","editorLineNumber.foreground":"#22FF55","editorLineNumber.activeForeground":"#22FF55"}
    });
    h.app
        .apply_settings_jsonc(Some(&settings.to_string()), None)
        .unwrap();
    h.frame();
    h.settle();
}
fn far_js(root: &Path) -> Desktop {
    let mut h = start(root, "far.js", b"one\ntwo");
    assert!(h.app.open_file(Path::new("far.js"), false));
    h.settle();
    configure(&mut h, false);
    h
}
fn gutter(h: &Desktop, row: usize) -> Vec<u32> {
    let r = h.app.active_tab_view().unwrap().last_rect;
    let s = h.snapshot();
    let right = r.x as usize + 60;
    let top = r.y as usize + row * 20;
    (top..top + 20)
        .flat_map(|y| {
            let i = y * s.width as usize;
            s.pixels[i + r.x as usize..i + right].iter().copied()
        })
        .collect()
}
fn cursor_width(h: &Desktop) -> usize {
    let r = caret(h);
    let s = h.snapshot();
    let x = r.x as usize;
    let i = (r.y as usize + 2) * s.width as usize;
    let area = &s.pixels[i + x..i + x + 12];

    area.iter()
        .take_while(|p| (**p >> 16) & 255 > 120 && (**p >> 8) & 255 < 116)
        .count()
}

// Measure the user-visible option changes; no extension IPC assertions.
#[test]
fn editor_options_repaint_the_js_caret_and_relative_second_line() {
    isolated(|root| {
        let mut h = far_js(root);
        let one = gutter(&h, 0);
        let two = gutter(&h, 1);
        assert!(one.iter().any(|p| *p != one[0]) && two.iter().any(|p| *p != two[0]));
        assert_ne!(one, two);
        assert_eq!(cursor_width(&h), 2);
        configure(&mut h, true);
        assert_eq!(
            gutter(&h, 1),
            one,
            "relative second line should paint digit 1"
        );
        assert!(
            cursor_width(&h) > 2,
            "block caret should occupy more than the two-pixel bar"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn zen_mode_hides_relative_digits_and_restores_them_on_exit() {
    isolated(|root| {
        let mut h = far_js(root);
        let one = gutter(&h, 0);
        configure(&mut h, true);
        let before = gutter(&h, 1);
        assert_eq!(before, one);
        assert!(one.iter().any(|p| *p != one[0]));
        h.app.execute_command(CommandId::TOGGLE_ZEN_MODE);
        h.settle();
        assert!(
            h.app.last_layout.side_bar_rect.is_none()
                && h.app.last_layout.status_bar_rect.is_none()
        );
        let during = gutter(&h, 1);
        h.app.execute_command(CommandId::TOGGLE_ZEN_MODE);
        h.settle();
        assert!(h.app.last_layout.side_bar_rect.is_some());
        let restored = gutter(&h, 1);
        assert!(
            during.iter().all(|p| *p == during[0]) && restored == before,
            "[RK-10500] Zen Mode should hide relative line numbers and restore the relative digit after leaving"
        );
    });
}

// The upstream editor-type chevron case is a text + 1px canvas layout test.
#[test]
#[ignore = "explicit difference suite"]
fn editor_type_chevron_layout() {
    #[derive(Default)]
    struct Follow {
        measured: f32,
        x: f32,
    }
    impl cpui::App for Follow {
        fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
            let font = Font::mono(11.);
            self.measured = ui.font_system().measure(font, "Text");
            ui.row().gap(0).children(|ui| {
                ui.text("Text").font(font.kind).text_size(11.);
                self.x = ui.canvas(1, 1).paint(|_| {}).rect().x;
            });
        }
    }
    let mut h = cpui_test::Harness::with(
        cpui_test::Setup::new()
            .size(160, 60)
            .scale(2.)
            .motion(false),
        Follow::default(),
    );
    h.settle();
    let r = h.get(Role::Label, "Text").rect();
    assert!(
        (h.app.measured - 26.4).abs() < 0.01,
        "expected 0.6 em glyph advances"
    );
    assert!(
        h.app.x - r.x == 26.5,
        "[RK-10501] At 2x the 1px chevron canvas after Text at 11px should start at 26.5 logical pixels"
    );
}

fn image(root: &Path, len: usize) -> Desktop {
    let mut bytes=br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20" viewBox="0 0 20 20"><path fill="#187A93" d="M0 0H20V20H0Z"/></svg>"##.to_vec();
    bytes.resize(len, b' ');
    let mut h = start(root, "image.svg", &bytes);
    let file = Path::new("image.svg");
    assert!(h.app.open_file(file, false));
    h.settle();
    assert!(h.app.open_preview_current(false));
    wait_for(&mut h, |a| a.preview.svg_assets.contains_key(file));
    h.frame();
    h.settle();
    assert!(h.app.preview.has_loaded_image(file));
    h
}
fn names(h: &Desktop, area: Rect) -> Vec<String> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}

fn status(h: &Desktop) -> Vec<String> {
    names(h, h.app.last_layout.status_bar_rect.unwrap())
}
fn half_size(h: &mut Desktop) {
    let r = h.app.last_layout.editor_rect;
    label(h, r, "100%");
    for _ in 0..2 {
        h.click_at(center(label(h, r, "-")));
        h.settle();
    }
    label(h, r, "50%");
}

#[test]
#[ignore = "explicit difference suite"]
fn media_zoom_at_half_size_is_reported_in_the_status_bar() {
    isolated(|root| {
        let mut h = image(root, 1536);
        half_size(&mut h);
        assert!(
            status(&h).iter().any(|s| s == "50%"),
            "[RK-10502] At half scale the image preview should show 50% in the status bar"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn media_status_bar_formats_byte_kilobyte_and_megabyte_sizes() {
    isolated(|root| {
        let sizes = [
            (1000, "1000B"),
            (1536, "1.50KB"),
            (5 * 1024 * 1024, "5.00MB"),
        ];
        let observed = sizes.map(|(len, expected)| {
            let h = image(&root.join(len.to_string()), len);
            label(&h, h.app.last_layout.editor_rect, "20 × 20 px");
            status(&h).iter().any(|s| s == expected)
        });
        assert!(
            observed == [true; 3],
            "[RK-10503] The media status bar should show 1000B, 1.50KB and 5.00MB for the three loaded files"
        );
    });
}

// Minimal UI-only guest invoking the real publish_tree_view_rows import.
// Keep the upstream checkbox/themeIcon JSON intact all the way into the host.
fn tree_guest(rows: serde_json::Value) -> Vec<u8> {
    fn size(out: &mut Vec<u8>, mut n: usize) {
        while n >= 128 {
            out.push((n as u8) | 128);
            n >>= 7;
        }
        out.push(n as u8);
    }
    fn section(out: &mut Vec<u8>, tag: u8, bytes: &[u8]) {
        out.push(tag);
        size(out, bytes.len());
        out.extend_from_slice(bytes);
    }
    let mut wasm = b"\0asm\x01\0\0\0".to_vec();
    section(
        &mut wasm,
        1,
        &[2, 0x60, 4, 0x7f, 0x7f, 0x7f, 0x7f, 1, 0x7f, 0x60, 0, 0],
    );
    section(
        &mut wasm,
        2,
        b"\x01\x06rscode\x16publish_tree_view_rows\0\0",
    );
    section(&mut wasm, 3, &[1, 1]);
    section(&mut wasm, 5, &[1, 0, 1]);
    section(&mut wasm, 7, b"\x02\x06memory\x02\0\x08activate\0\x01");
    let json = rows.to_string();
    let view = b"test.tree";
    let mut body = vec![0];
    for n in [0, view.len(), view.len(), json.len()] {
        body.push(0x41);
        size(&mut body, n);
        // i32.const uses signed LEB128 even for positive arguments.
        if body.last().unwrap() & 64 != 0 {
            *body.last_mut().unwrap() |= 128;
            body.push(0);
        }
    }
    body.extend_from_slice(&[0x10, 0, 0x1a, 0x0b]);
    let mut code = vec![1];
    size(&mut code, body.len());
    code.extend(body);
    section(&mut wasm, 10, &code);
    let mut data = vec![1, 0, 0x41, 0, 0x0b];
    size(&mut data, view.len() + json.len());
    data.extend_from_slice(view);
    data.extend_from_slice(json.as_bytes());
    section(&mut wasm, 11, &data);
    wasm
}
fn show_tree(root: &Path, rows: serde_json::Value) -> Desktop {
    use rscode_ext_host::{CapabilityPolicy, WasmiSandboxLimits};
    use rscode_workbench::{ViewContainerId, ViewSlot};
    let mut h = start(root, "node.txt", b"");
    h.app
        .load_wasm_extension(
            "test.trees",
            tree_guest(rows),
            CapabilityPolicy::ui_only(),
            WasmiSandboxLimits::default(),
        )
        .unwrap();
    h.app
        .invoke_wasm_extension("test.trees", "activate")
        .unwrap();
    wait_for(&mut h, |app| !app.ext_ui().tree_views.is_empty());
    h.app
        .view_containers
        .sync_extension_trees(&["test.tree".into()]);
    let view = ViewContainerId::ExtensionTree("test.tree".into());
    h.app
        .move_view_to_slot(view.clone(), ViewSlot::SecondarySideBar);
    h.app.view_containers.set_active(&view);
    h.frame();
    h.settle();
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn tree_resource_free_folder_and_file_display_theme_icons() {
    isolated(|root| {
        let h = show_tree(
            root,
            serde_json::json!([
            {"id":"a","label":"A","themeIcon":{"id":"folder"}},
            {"id":"b","label":"B","themeIcon":{"id":"file"}}
            ]),
        );
        let side = h.app.last_layout.secondary_side_bar_rect.unwrap();
        let drawn = |name: &str, icon: &str| {
            let text = label(&h, side, name);
            let glyph = support::icon(icon);
            h.all(Role::Label).iter().any(|e| {
                let (x, y) = e.center();
                e.name() == Some(&glyph)
                    && side.contains(x, y)
                    && x < text.x
                    && (y - center(text).1).abs() < 6.
            })
        };
        let folder = drawn("A", "folder");
        let file = drawn("B", "file");
        assert!(
            folder && file,
            "[RK-10504] A resource-free TreeView item should draw its requested folder or file Codicon"
        );
    });
}
#[test]
#[ignore = "explicit difference suite"]
fn tree_nested_checkbox_is_visible_before_the_click() {
    isolated(|root| {
        let h = show_tree(
            root,
            serde_json::json!([
            {"id":"a","label":"a","expandable":true,"expanded":true,"checkbox":{"isChecked":false}},
            {"id":"a/1","label":"a/1","depth":1,"checkbox":{"isChecked":false}},
            {"id":"a/2","label":"a/2","depth":1,"checkbox":{"isChecked":true}}
            ]),
        );
        let side = h.app.last_layout.secondary_side_bar_rect.unwrap();
        let [parent, first, second] = ["a", "a/1", "a/2"].map(|s| label(&h, side, s));

        assert!(
            parent.y < first.y && first.y < second.y && first.x == second.x && parent.x != first.x
        );
        let hit = h.all(Role::CheckBox).iter().any(|e| {
            let (x, y) = e.center();
            side.contains(x, y) && (y - center(first).1).abs() < 10.
        });

        // A drawn checkbox may be a custom control with no CheckBox accessibility role.
        // Look for the square's border in the first child's leading area and the check
        // glyph in its checked sibling before treating that alternate rendering as visible.
        let snap = h.snapshot();
        let x0 = side.x as usize + 3;
        let x1 = first.x as usize - 1;
        let outline = (first.y.ceil() as usize..first.bottom() as usize).any(|y| {
            let i = y * snap.width as usize;
            let strip = &snap.pixels[i + x0..i + x1];
            strip.iter().any(|p| *p != strip[0])
        });
        let check = support::icon("check");
        let tick = h.all(Role::Label).iter().any(|e| {
            let (x, y) = e.center();
            side.contains(x, y)
                && x < second.x
                && (y - center(second).1).abs() < 10.
                && (e.name() == Some(&check) || e.name() == Some("✓"))
        });
        assert!(
            hit || (outline && tick),
            "[RK-10505] The first child a/1 should expose its unchecked TreeView checkbox before selection"
        );
    });
}
