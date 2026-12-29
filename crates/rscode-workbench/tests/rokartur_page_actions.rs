//! Extensions, project search, and folder picker interactions adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::Key;
use cpui_test::Role;
use rscode_vsix::{HttpTransport, VsixError};
use rscode_workbench::{ActivityView, WorkbenchApp};
use rscode_workspace::Platform;
use serde_json::{Value, json};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use support::{Desktop, Fixture, center, desktop, fixture, label, shortcut, wait_for};

const PRIMARY: &str = "https://open-vsx.org/api";
const MIRROR: &str = "https://mirror.invalid/api";
const RED: &str = "Red TOML";
const BETA: &str = "Beta TOML";

fn both() -> Value {
    json!([{"id":"open-vsx","url":PRIMARY},{"id":"mirror","name":"Mirror","type":"vscode","url":MIRROR},{"id":"zed-community","enabled":false}])
}
fn neither() -> Value {
    json!([{"id":"open-vsx","enabled":false},{"id":"zed-community","enabled":false}])
}

// Never synthesize a merged response or a filter result on the client's behalf.
// Each URL can only return its own package, even if the query mentions another store.
#[derive(Default)]
struct Gallery {
    offline: AtomicBool,
    calls: AtomicUsize,
    stale: AtomicBool,
    fail_on: AtomicUsize,
}
impl HttpTransport for Gallery {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        let mirror = url.starts_with(MIRROR);
        let path = url
            .strip_prefix(if mirror { MIRROR } else { PRIMARY })
            .ok_or_else(|| VsixError::Transport("no fixture for this store".into()))?;
        let query = path
            .strip_prefix("/-/search?query=")
            .and_then(|s| s.split('&').next())
            .ok_or_else(|| VsixError::Transport("no package transfer".into()))?;
        let (publisher, title) = if mirror {
            ("beta", BETA)
        } else {
            ("redhat", RED)
        };
        let mut rows = vec![];
        if !query.is_empty() {
            let ordinal = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if (!mirror && self.offline.load(Ordering::SeqCst))
                || self.fail_on.load(Ordering::SeqCst) == ordinal
            {
                return Err(VsixError::Transport("offline".into()));
            }
            if query.contains("toml") {
                let title = if self.stale.swap(false, Ordering::SeqCst) {
                    "Obsolete TOML"
                } else if query.contains("redhat.toml") {
                    "Latest TOML"
                } else {
                    title
                };
                rows.push(json!({"namespace":publisher,"name":"toml","publisherDisplayName":"Red Hat","displayName":title,"version":"1.0.0"}));
            }
        }
        Ok(serde_json::to_vec(&json!({"totalSize":rows.len(),"extensions":rows})).unwrap())
    }
}
fn frame(h: &mut Desktop) {
    h.frame();
    h.settle();
}
fn settled(h: &mut Desktop) {
    wait_for(h, |a| !a.extensions.searching);
    frame(h);
}
fn open(stores: Value) -> (Fixture, Desktop, Arc<Gallery>) {
    let f = fixture();
    let gallery = Arc::new(Gallery::default());
    for name in ["User", "workspace", "extensions"] {
        fs::create_dir(f.0.join(name)).unwrap();
    }
    let config = f.0.join("User/settings.json");
    let mut s = json!({"window.dialogStyle":"custom"});
    if !stores.is_null() {
        s["extensions.stores"] = stores.clone();
    }
    fs::write(&config, s.to_string()).unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![f.0.join("workspace")],
        Platform::MacOs,
        Some(config),
        Some(f.0.join("session.jsonc")),
        false,
    );
    app.apply_settings_jsonc(Some(&s.to_string()), None)
        .unwrap();
    assert_eq!(
        app.resolved_settings().user_raw().get("extensions.stores"),
        (!stores.is_null()).then_some(&stores)
    );
    app.set_extensions_dir(f.0.join("extensions"));
    app.set_extensions_transport(gallery.clone());
    app.set_locale_transport(gallery.clone());
    app.side_bar_width = 520.;
    let mut h = desktop(app);
    h.resize(1360, 860);
    shortcut(&mut h, "cmd-shift-x");
    assert_eq!(h.app.activity_view, ActivityView::Extensions);
    settled(&mut h);
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let input = h
        .all(Role::TextInput)
        .into_iter()
        .find(|e| side.contains(e.center().0, e.center().1))
        .unwrap();
    h.click_at(input.center());
    frame(&mut h);
    (f, h, gallery)
}
fn type_query(h: &mut Desktop, query: &str) {
    shortcut(h, "cmd-a");
    h.type_text(query);
    frame(h);
    assert_eq!(h.app.extensions.search_query, query);
    settled(h)
}
fn visible(h: &Desktop) -> Vec<String> {
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let query = h
        .all(Role::TextInput)
        .into_iter()
        .find(|e| side.contains(e.center().0, e.center().1))
        .unwrap()
        .rect();
    h.all(Role::Label)
        .into_iter()
        .filter(|e| side.contains(e.center().0, e.center().1) && e.center().1 > query.bottom())
        .filter_map(|e| e.name().map(str::to_owned))
        .collect()
}
fn shows(h: &Desktop, name: &str) -> bool {
    visible(h).iter().any(|s| s == name)
}

#[test]
#[ignore = "explicit difference suite"]
fn bundled_zed_catppuccin_has_its_publisher_and_source_without_settings() {
    let (_f, mut h, _) = open(Value::Null);
    type_query(&mut h, "@store:zed-community Catppuccin");
    assert!(
        visible(&h)
            .iter()
            .any(|s| s.eq_ignore_ascii_case("Catppuccin"))
            && shows(&h, "catppuccin · Zed Community"),
        "[RK-10300] the bundled Zed Community catalog should list Catppuccin and identify its source without an extensions.stores setting"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn disabled_galleries_offer_the_store_manager_instead_of_packages() {
    let (_f, mut h, _) = open(neither());
    type_query(&mut h, "toml");
    assert!(
        shows(&h, "No stores are enabled.") && shows(&h, "Manage Stores") && !shows(&h, RED),
        "[RK-10301] disabling both stores should replace the TOML results with No stores are enabled and a Manage Stores action"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_scoped_query_for_a_disabled_store_uses_the_ordinary_empty_message() {
    let (_f, mut h, _) = open(neither());
    type_query(&mut h, "toml");
    type_query(&mut h, "@store:\"Open VSX\" toml");
    assert!(
        shows(&h, "No extensions found.")
            && !shows(&h, "No stores are enabled.")
            && !shows(&h, RED),
        "[RK-10302] an explicit disabled Open VSX filter should show No extensions found without an unscoped store warning or old results"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn both_toml_rows_name_their_stores_in_search_order() {
    let (_f, mut h, _) = open(both());
    type_query(&mut h, "toml");
    let rows = visible(&h);
    assert!(rows.iter().any(|s| s == RED));
    let relevant = rows
        .iter()
        .map(String::as_str)
        .filter(|name| {
            matches!(
                *name,
                RED | BETA | "Red Hat · Open VSX" | "Red Hat · Mirror"
            )
        })
        .collect::<Vec<_>>();
    assert!(
        relevant == [RED, "Red Hat · Open VSX", BETA, "Red Hat · Mirror"],
        "[RK-10303] a TOML search across Open VSX and Mirror should list both publishers with their store names in configuration order"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn the_mirror_filter_removes_the_open_vsx_toml_card() {
    let (_f, mut h, _) = open(both());
    type_query(&mut h, "toml");
    assert!(shows(&h, RED));
    type_query(&mut h, "@store:Mirror toml");
    assert!(
        shows(&h, BETA) && !shows(&h, RED),
        "[RK-10304] filtering the results to Mirror should leave only beta.toml and remove the Open VSX result"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_failed_gallery_has_an_inline_retry_while_the_mirror_still_lists_toml() {
    let (_f, mut h, g) = open(both());
    g.offline.store(true, Ordering::SeqCst);
    type_query(&mut h, "toml");
    assert!(g.calls.load(Ordering::SeqCst) > 0);
    let rows = visible(&h);
    assert!(
        rows.iter()
            .any(|s| s.contains("offline") || s.contains("couldn't connect"))
    );
    assert!(
        shows(&h, "Open VSX: couldn't connect.") && shows(&h, "Retry") && shows(&h, BETA),
        "[RK-10305] the unavailable Open VSX store should have its own Retry row alongside the Mirror result beta.toml"
    );
    g.offline.store(false, Ordering::SeqCst);
    let side = h.app.last_layout.side_bar_rect.unwrap();
    h.click_at(center(label(&h, side, "Retry")));
    settled(&mut h);
    let rows = visible(&h);
    assert!(!rows.iter().any(|s| s == "Retry"));
    assert!(
        rows.iter().position(|s| s == BETA).unwrap() < rows.iter().position(|s| s == RED).unwrap()
    );
}
fn refresh_pair(h: &mut Desktop, g: &Gallery, fail_latest: bool) {
    let q = h.app.extensions.search_query.clone();
    let start = g.calls.load(Ordering::SeqCst);
    g.stale.store(true, Ordering::SeqCst);
    if fail_latest {
        g.fail_on.store(start + 2, Ordering::SeqCst);
    }
    // The worker handles queries FIFO. Dispatch twice before any UI frame
    // can process either answer, so the first reply is stale on receipt.
    h.app.trigger_extensions_search(&q);
    h.app.trigger_extensions_search(&q);
    settled(h);
    assert_eq!(g.calls.load(Ordering::SeqCst), start + 2);
    assert_eq!(h.app.extensions.search_query, q);
}
#[test]
fn refreshing_toml_twice_renders_the_latest_card_exactly_once() {
    let (_f, mut h, g) = open(both());
    type_query(&mut h, "toml");
    assert!(shows(&h, RED));
    type_query(&mut h, "@id:redhat.toml");
    refresh_pair(&mut h, &g, false);
    assert!(shows(&h, "redhat.toml · v1.0.0"));
    assert_eq!(
        visible(&h)
            .iter()
            .filter(|s| s.as_str() == "Latest TOML")
            .count(),
        1
    );
    assert!(!shows(&h, "Obsolete TOML"));
}
#[test]
#[ignore = "explicit difference suite"]
fn the_latest_offline_refresh_replaces_an_older_visible_toml_result() {
    let (_f, mut h, g) = open(both());
    type_query(&mut h, "toml");
    type_query(&mut h, "@id:redhat.toml");
    assert!(shows(&h, RED));
    refresh_pair(&mut h, &g, true);
    let rows = visible(&h);
    assert!(!shows(&h, "Obsolete TOML"));
    assert!(rows.iter().any(|s| s.contains("offline")));
    assert!(
        !shows(&h, RED)
            && rows
                .iter()
                .any(|s| s.starts_with("Unable to search the Marketplace")),
        "[RK-10306] the latest offline Marketplace reply should replace redhat.toml with the offline message"
    );
}

fn search_workspace() -> (Fixture, Desktop) {
    let f = fixture();
    let dir = f.0.join("workspace");
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(dir.join("a.txt"), "alpha beta\nAlpha\n").unwrap();
    fs::write(dir.join("sub/b.txt"), "alphabet alpha\n").unwrap();
    let config = f.0.join("settings.json");
    fs::write(&config,r#"{"search.searchEditor.defaultNumberOfContextLines":1,"search.searchOnType":true,"editor.find.seedSearchStringFromSelection":"always"}"#).unwrap();
    let mut a = WorkbenchApp::with_options(
        vec![dir],
        Platform::MacOs,
        Some(config),
        Some(f.0.join("session.jsonc")),
        false,
    );
    a.set_extensions_dir(f.0.join("extensions"));
    a.set_extensions_transport(Arc::new(Gallery::default()));
    let mut h = desktop(a);
    h.resize(1360, 860);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|w| w.file_count() == 2)
    });
    (f, h)
}
fn searched(h: &mut Desktop) {
    h.advance(std::time::Duration::from_secs(3));
    wait_for(h, |a| !a.search_view.is_searching());
    frame(h);
}
#[test]
#[ignore = "explicit difference suite"]
fn opening_a_search_editor_from_alpha_carries_case_and_one_context_line() {
    let (_f, mut h) = search_workspace();
    assert!(h.app.open_file(std::path::Path::new("a.txt"), false));
    h.app.goto_line_in_active_tab(2, Some(1));
    frame(&mut h);
    for _ in 0..5 {
        shortcut(&mut h, "shift-right");
    }
    assert_eq!(support::selection(&h), (11, 16));
    shortcut(&mut h, "cmd-shift-f");
    if h.app.search_view.query.is_empty() {
        h.type_text("Alpha");
    }
    assert_eq!(h.app.search_view.query, "Alpha");
    let side = h.app.last_layout.side_bar_rect.unwrap();
    h.click_at(center(label(&h, side, &support::icon("case-sensitive"))));
    frame(&mut h);
    searched(&mut h);
    assert_eq!(support::selection(&h), (11, 16));
    assert!(h.app.search_view.case_sensitive);
    assert_eq!(h.app.search_view.results.total_matches(), 1);
    label(&h, side, "a.txt");
    h.click_at(center(label(&h, side, &support::icon("new-file"))));
    frame(&mut h);
    let editor = h.app.last_layout.editor_rect;
    let shown = h
        .all(Role::Label)
        .into_iter()
        .any(|e| editor.contains(e.center().0, e.center().1) && e.name() == Some("Search: Alpha"));
    assert!(
        shown,
        "[RK-10307] Open New Search Editor with Alpha selected and Match Case enabled should display Search: Alpha"
    );
    assert_eq!(
        h.app
            .active_buffer_entry()
            .unwrap()
            .buffer
            .rope()
            .to_string(),
        "1 result - 1 file\n\na.txt:\n  1  alpha beta\n  2: Alpha\n"
    );
}
// The input exposes its bounds, but the placeholder is painted rather than
// recorded as a separate accessibility label. Compare the run after "Search",
// excluding the caret, the query border, and the three option buttons.
fn query_ink(h: &Desktop) -> [usize; 2] {
    let rect = h.app.search_view.query_rect.unwrap();
    let input = h
        .all(Role::TextInput)
        .into_iter()
        .find(|e| rect.contains(e.center().0, e.center().1))
        .unwrap()
        .rect();
    assert!(input.w >= 160.);
    let frame = h.snapshot();
    let mut ink = [0usize; 2];
    for y in input.y as usize..input.bottom() as usize {
        let offset = y * frame.width as usize + input.x as usize;
        let bg = frame.pixels[offset + input.w as usize - 3];
        for x in 4..input.w as usize - 5 {
            if frame.pixels[offset + x] != bg {
                ink[usize::from(x >= 60)] += 1;
            }
        }
    }
    ink
}

#[test]
#[ignore = "explicit difference suite"]
fn a_completed_search_hints_at_history_until_previous_is_rebound() {
    let (_f, mut h) = search_workspace();
    shortcut(&mut h, "cmd-shift-f");
    for (term, count) in [("alpha", 4), ("beta", 1)] {
        shortcut(&mut h, "cmd-a");
        h.type_text(term);
        searched(&mut h);
        assert_eq!(h.app.search_view.results.total_matches(), count);
        label(&h, h.app.last_layout.side_bar_rect.unwrap(), "a.txt");
    }
    shortcut(&mut h, "cmd-a");
    h.key(Key::Backspace);
    frame(&mut h);
    assert!(h.app.search_view.input_focused && h.app.search_view.query.is_empty());
    let before = query_ink(&h);
    h.app.apply_user_keybindings_jsonc(Some(
        r#"[{"key":"alt+up","command":"history.showPrevious"}]"#.to_owned(),
    ));
    frame(&mut h);
    assert!(h.app.search_view.input_focused && h.app.search_view.query.is_empty());
    let after = query_ink(&h);
    assert!(
        before[0] > 0 && before[1] > 0 && after[0] > 0 && after[1] == 0,
        "[RK-10308] a focused Search box with prior queries should lose its history hint when Previous is rebound to Alt+Up"
    );
}

// workspace_editing.rs::pick_and_add_folders opens the simple folder picker
// with multiple=true and defaults to the parent of the active workspace root.
fn folder_picker() -> (Fixture, Desktop) {
    let f = fixture();
    let parent = f.0.join("folders");
    let root = parent.join("project");
    for sub in ["project", "child", "another"] {
        fs::create_dir_all(parent.join(sub)).unwrap();
    }
    fs::write(root.join("a.txt"), "project").unwrap();
    let config = f.0.join("settings.json");
    let options = r#"{"files.simpleDialog.enable":true}"#;
    fs::write(&config, options).unwrap();
    let mut a = WorkbenchApp::with_options(
        vec![root],
        Platform::MacOs,
        Some(config),
        Some(f.0.join("session.jsonc")),
        false,
    );
    a.set_extensions_dir(f.0.join("extensions"));
    a.set_extensions_transport(Arc::new(Gallery::default()));
    a.apply_settings_jsonc(Some(options), None).unwrap();
    let mut h = desktop(a);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|w| w.file_count() == 1)
    });
    shortcut(&mut h, "cmd-shift-p");
    h.type_text("Add Folder to Workspace");
    frame(&mut h);
    let popup = h.app.quick_input_rect().unwrap();
    let y = center(label(&h, popup, "File: ")).1;
    let action = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            popup.contains(e.center().0, e.center().1)
                && (e.center().1 - y).abs() < 3.0
                && e.name() == Some("Add Folder to Workspace")
        })
        .unwrap();
    h.click_at(action.center());
    frame(&mut h);
    assert!(h.app.quick_input_rect().is_some());
    assert!(!h.app.quick_input_query.starts_with('>'));
    let area = h.app.quick_input_rect().unwrap();
    let input = h
        .all(Role::TextInput)
        .into_iter()
        .find(|e| area.contains(e.center().0, e.center().1))
        .unwrap();
    h.click_at(input.center());
    frame(&mut h);
    (f, h)
}
fn picker_label(h: &Desktop, name: &str) -> Option<(f32, f32)> {
    let popup = h.app.quick_input_rect()?;
    h.all(Role::Label)
        .into_iter()
        .find(|e| popup.contains(e.center().0, e.center().1) && e.name() == Some(name))
        .map(|e| e.center())
}
#[test]
#[ignore = "explicit difference suite"]
fn adding_a_workspace_folder_offers_child_for_directory_navigation() {
    let (f, mut h) = folder_picker();
    let child = picker_label(&h, "child");
    assert!(
        child.is_some() && picker_label(&h, "another").is_some(),
        "[RK-10309] Add Folder to Workspace with simple dialogs should offer child and another from the parent of the workspace"
    );
    h.click_at(child.unwrap());
    frame(&mut h);
    assert!(h.app.quick_input_rect().is_some());
    assert_eq!(
        h.app.quick_input_query,
        format!(
            "{}{sep}",
            f.0.join("folders/child").display(),
            sep = std::path::MAIN_SEPARATOR
        )
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn entering_a_missing_folder_prompts_to_create_it() {
    let (_f, mut h) = folder_picker();
    h.type_text("missing");
    frame(&mut h);
    assert!(h.app.quick_input_query.ends_with("missing"));
    h.key(Key::Enter);
    frame(&mut h);
    assert!(
        picker_label(
            &h,
            "The folder missing does not exist. Would you like to create it?"
        )
        .is_some()
            && h.app.quick_input_query.ends_with("missing"),
        "[RK-10310] accepting missing in the simple folder picker should retain the path and ask whether to create the directory"
    );
    for _ in "missing".chars() {
        h.key(Key::Left);
    }
    h.type_text("X");
    frame(&mut h);
    assert!(h.app.quick_input_query.ends_with("Xmissing"));
}
#[test]
#[ignore = "explicit difference suite"]
fn a_tilde_replaces_the_cleared_folder_path_with_the_isolated_home() {
    // Give the entire picker a disposable home directory without mutating this test process.
    const CHILD: &str = "RSCODE_SIMPLE_FOLDER_TEST_HOME";
    if let Some(home) = std::env::var_os(CHILD) {
        let (_f, mut h) = folder_picker();
        shortcut(&mut h, "cmd-a");
        h.key(Key::Backspace);
        frame(&mut h);
        assert_eq!(h.app.quick_input_query, "");
        h.type_text("~");
        frame(&mut h);
        assert!(!h.app.quick_input_query.is_empty());
        assert!(h.app.quick_input_rect().is_some());
        let expected = format!(
            "{}{}",
            std::path::Path::new(&home).display(),
            std::path::MAIN_SEPARATOR
        );
        assert!(
            h.app.quick_input_query == expected,
            "isolated folder picker did not expand tilde"
        );
        return;
    }
    let f = fixture();
    let home = f.0.join("home");
    fs::create_dir(&home).unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_tilde_replaces_the_cleared_folder_path_with_the_isolated_home",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD, &home)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("XDG_CONFIG_HOME", &home)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&result.stderr);
    assert!(
        !errors.contains("isolated folder picker did not expand tilde"),
        "[RK-10311] a tilde typed in the cleared simple folder picker should expand to the home folder with a trailing separator"
    );
    assert!(
        result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
        "{errors}"
    );
}
