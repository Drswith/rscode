//! Menu and picker interaction checks adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::{Key, Rect, Shortcut};
use cpui_test::Role;
use rscode_syntax::LanguageId;
use rscode_workbench::{
    OutlineSymbol, WorkbenchApp, WorkspaceFileEntry, WorkspaceSymbolEntry as Symbol,
    WorkspaceSymbolIndex as Index, vsc_ui::floating_menu::active_menu_rect,
};
use rscode_workspace::{CommandDescriptor, CommandId, Platform, nls::NlsCatalog};
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::{
    Desktop, Fixture, center, classic, desktop, fixture, icon, label, sample, selection, shortcut,
    wait_for,
};
fn refresh(h: &mut Desktop) {
    h.frame();
    h.settle();
}
fn key(h: &mut Desktop, k: Key) {
    h.key(k);
    h.settle();
}
fn input(h: &mut Desktop, s: &str) {
    h.type_text(s);
    h.settle();
}
fn labels(h: &Desktop, area: Rect) -> Vec<(String, Rect)> {
    h.all(Role::Label)
        .into_iter()
        .filter(|e| area.contains(e.center().0, e.center().1))
        .filter_map(|e| Some((e.name()?.to_string(), e.rect())))
        .collect()
}
fn find(h: &Desktop, area: Rect, s: &str) -> Option<Rect> {
    labels(h, area)
        .into_iter()
        .find_map(|(n, r)| (n == s).then_some(r))
}
fn names(h: &Desktop, area: Rect) -> Vec<String> {
    labels(h, area).into_iter().map(|(s, _)| s).collect()
}
fn picker(h: &Desktop) -> Rect {
    h.app.quick_input_rect().expect("visible picker")
}
fn project(files: &[(&str, &str)], platform: Platform) -> (Fixture, Desktop) {
    let ws = fixture();
    let root = ws.0.join("project");
    for (name, text) in files {
        let file = root.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    let mut app = WorkbenchApp::with_options(
        vec![root],
        platform,
        Some(ws.0.join("User/settings.json")),
        Some(ws.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(ws.0.join("History"));
    app.set_extensions_dir(ws.0.join("extensions"));
    let mut h = desktop(app);
    wait_for(&mut h, |a| {
        a.workspace_index
            .as_ref()
            .is_some_and(|i| i.file_count() == files.len())
    });
    (ws, h)
}
fn open(h: &mut Desktop, file: &str) {
    assert!(h.app.open_file(Path::new(file), false));
    refresh(h);
}
fn run(h: &mut Desktop, id: &'static str) {
    h.app.execute_command(CommandId(id));
    refresh(h);
}
fn settings(h: &mut Desktop, settings: Value) {
    h.app
        .apply_settings_jsonc(Some(&settings.to_string()), None)
        .unwrap();
    refresh(h);
}
fn palette(h: &mut Desktop) {
    shortcut(h, "cmd-shift-p");
    assert_eq!(h.app.quick_input_query, ">");
}
fn register(h: &mut Desktop, id: &'static str, title: &'static str) {
    h.app.commands.register(CommandDescriptor {
        id: CommandId(id),
        category: "Port",
        title,
    });
}
fn symbols() -> (Fixture, Desktop) {
    let (ws, mut h) = project(
        &[(
            "src/main.ts",
            "class Main {\nrun() {}\n}\nfunction rename() {}\n",
        )],
        Platform::MacOs,
    );
    open(&mut h, "src/main.ts");
    h.app.set_workspace_symbols(Index::from_entries(
        vec![("run", "Runner", 1), ("Main", "", 0), ("rename", "", 3)]
            .into_iter()
            .map(|(name, scope, row)| {
                Symbol::new(
                    name.into(),
                    scope.into(),
                    "src/main.ts".into(),
                    "src/main.ts".into(),
                    row,
                    0,
                )
            })
            .collect(),
    ));
    run(&mut h, "workbench.action.showAllSymbols");
    (ws, h)
}
const TEXT: &str = "function main() {\n  return 1;\n}\nconst other = 2;\n";
fn outline() -> (Fixture, Desktop) {
    let (ws, mut h) = project(&[("a.txt", TEXT)], Platform::MacOs);
    open(&mut h, "a.txt");
    run(&mut h, "workbench.action.splitEditor");
    assert_eq!(h.app.editor_groups.leaf_count(), 2);
    let editor = h.app.last_layout.editor_rect;
    let first = label(&h, editor, "a.txt");
    h.click_at(center(first));
    h.settle();
    assert_eq!(
        h.app.editor_groups.active_group_id,
        h.app.editor_groups.leaf_ids()[0]
    );
    h.app.workspace_files = vec![WorkspaceFileEntry {
        rel_path: "a.txt".into(),
        name: "a.txt".into(),
        language: LanguageId::PlainText,
        line_ending: rscode_core::LineEnding::Lf,
        depth: 0,
        lines: vec![],
        breadcrumbs: vec![],
        symbols: vec![OutlineSymbol {
            name: "other".into(),
            kind_codicon: "symbol-variable",
            line: 4,
        }],
    }];
    shortcut(&mut h, "cmd-p");
    input(&mut h, "@");
    (ws, h)
}
const COPY: &str = "Kopiuj ścieżkę";
const PATH: &str = "folder/{0}.txt";
fn copy_menu(explorer: bool) -> (Fixture, Desktop) {
    let (ws, mut h) = project(&[(PATH, "text"), ("a.txt", "second")], Platform::MacOs);
    let module = "vs/workbench/contrib/files/browser/fileActions.contribution";
    h.app
        .set_nls_catalog(NlsCatalog::from_contents("pl", [(module, [("copyPath", COPY)])]).into());
    assert!(h.app.nls().contains(module, "copyPath"));
    open(&mut h, PATH);
    open(&mut h, "a.txt");
    h.app
        .workspace_index
        .as_mut()
        .unwrap()
        .expand_ancestors(Path::new(PATH));
    refresh(&mut h);
    let area = if explorer {
        h.app.last_layout.side_bar_rect.unwrap()
    } else {
        h.app.last_layout.editor_rect
    };
    h.secondary_click_at(center(label(&h, area, "{0}.txt")));
    h.settle();
    (ws, h)
}

fn recent() -> Desktop {
    let mut h = sample();
    for (id, c) in [
        ("port.a", "Special Apricot"),
        ("port.b", "Special Berry"),
        ("port.c", "Special Citrus"),
    ] {
        register(&mut h, id, c);
    }
    for q in ["Special Berry", "Special Apricot"] {
        palette(&mut h);
        input(&mut h, q);
        key(&mut h, Key::Enter);
    }
    palette(&mut h);
    input(&mut h, "Special");
    key(&mut h, Key::Down);
    h
}
fn scm(ws: &Fixture) -> Desktop {
    let mut h = desktop(WorkbenchApp::with_options(
        vec![],
        Platform::MacOs,
        Some(ws.0.join("User/settings.json")),
        Some(ws.0.join("session.jsonc")),
        false,
    ));
    h.app
        .scm_view_mut()
        .set_snapshot(rscode_workspace::GitScmSnapshot {
            branch: Some("main".into()),
            ..Default::default()
        });
    shortcut(&mut h, "ctrl-shift-g");
    h
}
fn extension(name: &str, contributes: Value) -> (Fixture, Desktop) {
    let ws = fixture();
    let file = ws.0.join("a.txt");
    fs::write(&file, "a").unwrap();
    let mut app = WorkbenchApp::with_options(
        vec![file],
        Platform::MacOs,
        Some(ws.0.join("User/settings.json")),
        Some(ws.0.join("session.jsonc")),
        false,
    );
    app.timeline_state
        .local_history_mut()
        .set_history_root(ws.0.join("History"));
    app.set_extensions_dir(ws.0.join("extensions"));
    let mut h = desktop(app);
    h.resize(1680, 800);
    refresh(&mut h);
    wait_for(&mut h, |a| a.active_buffer_entry().is_some());
    let dir =
        ws.0.join("extensions")
            .join(format!("test.{name}"))
            .join("extension");
    fs::create_dir_all(&dir).unwrap();
    let mut manifest = json!({
    "name":name,
    "publisher":"test",
    "version":"1.0.0",
    "engines":{"vscode":"*"},
    "contributes":contributes
    });
    if name == "content" {
        manifest["enabledApiProposals"] = json!(["contribEditorContentMenu"]);
    }
    fs::write(dir.join("package.json"), manifest.to_string()).unwrap();
    h.app.refresh_installed_extensions();
    wait_for(&mut h, |a| {
        a.extensions.installed.len() == 1 || a.extensions.error_message.is_some()
    });
    assert!(h.app.extensions.error_message.is_none());
    assert_eq!(h.app.extensions.installed.len(), 1);
    refresh(&mut h);
    (ws, h)
}
fn line(platform: Platform, modifier: &str, pinned: bool) -> (Fixture, Desktop) {
    let (ws, mut h) = project(&[("a.txt", TEXT)], platform);
    settings(
        &mut h,
        json!({"workbench.editor.enablePreview":true,"workbench.editor.enablePreviewFromQuickOpen":!pinned}),
    );
    open(&mut h, "a.txt");
    run(&mut h, "workbench.action.gotoLine");
    input(&mut h, "3:2");
    assert_eq!(h.app.quick_input_query, ":3:2");
    assert_eq!(selection(&h), (0, 0));
    shortcut(&mut h, modifier);
    (ws, h)
}

// The picker is an overlay. Use the row's y center and its own icon/label
// to exclude underlying tabs, tree entries and breadcrumbs from assertions.
fn same_row(a: Rect, b: Rect) -> bool {
    (center(a).1 - center(b).1).abs() < 4.
}
fn on_row(h: &Desktop, area: Rect, row: Rect, name: &str) -> Option<Rect> {
    labels(h, area)
        .into_iter()
        .find_map(|(s, r)| (s == name && same_row(row, r)).then_some(r))
}
fn row(h: &Desktop, name: &str) -> Rect {
    label(h, picker(h), name)
}
fn is_highlighted(h: &mut Desktop, r: Rect) -> bool {
    let c = h.app.active_theme().colors.quick_input_focus_highlight_fg;
    let image = h.snapshot();
    (r.y.ceil() as usize..r.bottom() as usize).any(|y| {
        (r.x.ceil() as usize..r.right() as usize).any(|x| {
            let color = image.pixels[y * image.width as usize + x];
            ((color >> 16) as u8).abs_diff(c.r) < 20
                && ((color >> 8) as u8).abs_diff(c.g) < 20
                && (color as u8).abs_diff(c.b) < 20
        })
    })
}

#[test]
fn menu_visibility_settings_render_the_expected_titles() {
    let titles = [
        "File",
        "Edit",
        "Selection",
        "View",
        "Go",
        "Run",
        "Terminal",
        "Help",
    ];
    let rendered = |h: &Desktop, r| {
        names(h, r)
            .into_iter()
            .filter(|n| titles.contains(&n.as_str()))
            .collect::<Vec<_>>()
    };
    for mode in [
        json!("compact"),
        json!("hidden"),
        json!("toggle"),
        json!("visible"),
        json!("default"),
        Value::Null,
    ] {
        let mut h = classic();
        h.resize(1680, 800);
        settings(&mut h, json!({"window.menuBarVisibility":mode}));
        let bar = h.app.last_layout.title_bar_rect.unwrap();
        match mode.as_str() {
            Some("compact") => {
                assert!(rendered(&h, bar).is_empty());
                h.click_at(center(label(&h, bar, &icon("menu"))));
                h.settle();
                assert_eq!(
                    rendered(&h, h.app.menubar_state.last_dropdown_rect.unwrap()),
                    titles
                );
            }
            Some("hidden" | "toggle") => {
                assert!(rendered(&h, bar).is_empty());
                assert!(find(&h, bar, &icon("menu")).is_none());
                key(&mut h, Key::F10);
                if mode == "toggle" {
                    assert_eq!(rendered(&h, bar), titles);
                } else {
                    assert!(rendered(&h, bar).is_empty());
                }
            }
            _ => {
                assert_eq!(rendered(&h, bar), titles);
                assert!(find(&h, bar, &icon("menu")).is_none());
            }
        }
    }
}

#[test]
fn context_copy_path_keeps_shortcut_and_copies_the_right_clicked_path() {
    for explorer in [true, false] {
        let (ws, mut h) = copy_menu(explorer);
        let menu = active_menu_rect().unwrap();
        let item = find(&h, menu, COPY).unwrap_or_else(|| label(&h, menu, "Copy Path"));
        let accel = label(&h, menu, "⌥⌘C");
        assert!(same_row(accel, item) && accel.x > item.right());
        let path = h.click_at(center(item)).clipboard.unwrap();
        assert_eq!(Path::new(&path), ws.0.join("project").join(PATH));
        h.settle();
        assert!(active_menu_rect().is_none());
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn explorer_context_renders_the_polish_copy_path_label() {
    let (_ws, h) = copy_menu(true);
    let menu = active_menu_rect().unwrap();
    let shortcut = label(&h, menu, "⌥⌘C");
    assert!(
        on_row(&h, menu, shortcut, COPY).is_some(),
        "[RK-9500] Explorer should display Kopiuj ścieżkę beside ⌥⌘C"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn editor_tab_context_renders_the_polish_copy_path_label() {
    let (_ws, h) = copy_menu(false);
    let menu = active_menu_rect().unwrap();
    let shortcut = label(&h, menu, "⌥⌘C");
    assert!(
        on_row(&h, menu, shortcut, COPY).is_some(),
        "[RK-9501] Editor title should display Kopiuj ścieżkę beside ⌥⌘C"
    );
}

// Adapt the UI-only guest pattern in rokartur_tree.rs. activate provides
// port.hello and only the guest's on_command can publish its receipt.
fn palette_guest() -> Vec<u8> {
    fn section(out: &mut Vec<u8>, tag: u8, bytes: &[u8]) {
        assert!(bytes.len() < 128);
        out.extend([tag, bytes.len() as u8]);
        out.extend(bytes);
    }
    let mut wasm = b"\0asm\x01\0\0\0".to_vec();
    section(
        &mut wasm,
        1,
        &[2, 0x60, 4, 0x7f, 0x7f, 0x7f, 0x7f, 1, 0x7f, 0x60, 0, 0],
    );
    section(&mut wasm, 2, b"\x01\x06rscode\x10register_command\0\0");
    section(&mut wasm, 3, &[2, 1, 1]);
    section(&mut wasm, 5, &[1, 0, 1]);
    section(
        &mut wasm,
        7,
        b"\x03\x06memory\x02\0\x08activate\0\x01\x0aon_command\0\x02",
    );
    let mut code = vec![2];
    let mut data = vec![1, 0, 0x41, 0, 0x0b, 0];
    for (id, title) in [
        ("port.hello", "Say Hello"),
        ("port.receipt", "Hello Executed"),
    ] {
        let start = data[5];
        let len = id.len() as u8;
        let width = title.len() as u8;
        let body = [
            0,
            0x41,
            start,
            0x41,
            len,
            0x41,
            start + len,
            0x41,
            width,
            0x10,
            0,
            0x1a,
            0x0b,
        ];
        code.push(body.len() as u8);
        code.extend(body);
        data.extend(id.as_bytes());
        data.extend(title.as_bytes());
        data[5] += len + width;
    }
    section(&mut wasm, 10, &code);
    section(&mut wasm, 11, &data);
    wasm
}
fn hello_palette() -> Desktop {
    use rscode_ext_host::{CapabilityPolicy, WasmiSandboxLimits};
    use rscode_workspace::nls::NlsKey;
    let mut h = sample();
    assert!(h.app.preview_theme("dark-modern"));
    h.app
        .load_wasm_extension(
            "port.hello",
            palette_guest(),
            CapabilityPolicy::ui_only(),
            WasmiSandboxLimits::default(),
        )
        .unwrap();
    h.app
        .invoke_wasm_extension("port.hello", "activate")
        .unwrap();
    wait_for(&mut h, |a| a.commands.resolve_id("port.hello").is_some());
    // Wasm commands carry the Extension dispatch category. Supply the
    // upstream display category through the command's localized label.
    h.app.commands.bind_nls(
        CommandId("port.hello"),
        Some(NlsKey::new("port.hello", "category", "Port")),
        None,
    );
    assert!(h.app.commands.resolve_id("port.receipt").is_none());
    palette(&mut h);
    h
}

#[test]
fn palette_matches_the_contributed_label_and_remembers_the_action() {
    let mut h = hello_palette();
    input(&mut h, "say hel");
    let prefix = row(&h, "Port: ");
    let matched = row(&h, "Say Hel");
    let suffix = row(&h, "lo");
    assert!(
        prefix.x < matched.x
            && matched.x < suffix.x
            && same_row(prefix, matched)
            && same_row(matched, suffix)
    );
    assert!(is_highlighted(&mut h, matched));
    assert!(!is_highlighted(&mut h, prefix));
    assert_eq!(h.app.quick_input_items().len(), 1);
    key(&mut h, Key::Enter);
    assert!(h.app.quick_input_rect().is_none());
    assert_eq!(
        h.app.ext_ui().last_invoked_command.as_deref(),
        Some("port.hello")
    );
    wait_for(&mut h, |a| a.commands.resolve_id("port.receipt").is_some());
    palette(&mut h);
    let title = row(&h, "Port: Say Hello");
    let recent = row(&h, "recently used");
    let other = row(&h, "other commands");
    assert!(same_row(title, recent) && title.bottom() < other.y);
    assert!(same_row(title, row(&h, &icon("gear"))));
    assert_eq!(h.app.quick_input_selected, 0);
}
fn theme_search() -> Desktop {
    let mut h = sample();
    palette(&mut h);
    input(&mut h, "color theme");
    h
}
#[test]
fn palette_theme_row_renders_both_chord_steps() {
    let h = theme_search();
    let title = row(&h, "Preferences: ");
    let theme = on_row(&h, picker(&h), title, "Color Theme").unwrap();
    let keys = labels(&h, picker(&h))
        .into_iter()
        .skip_while(|(_, r)| *r != theme)
        .filter(|(s, r)| same_row(*r, title) && r.x > theme.right() && s != &icon("gear"))
        .map(|(s, _)| s)
        .collect::<Vec<_>>();
    assert_eq!(keys, ["⌘", "K", "⌘", "T"]);
}
#[test]
#[ignore = "explicit difference suite"]
fn palette_theme_query_ranks_the_theme_selector_first() {
    let h = theme_search();
    let title = row(&h, "Preferences: ");
    on_row(&h, picker(&h), title, "Color Theme").unwrap();
    assert_eq!(h.app.quick_input_selected, 0);
    assert!(
        same_row(title, row(&h, &icon("gear"))),
        "[RK-9502] Color theme should select Preferences: Color Theme as the first match"
    );
}
fn no_commands() -> Desktop {
    let mut h = theme_search();
    shortcut(&mut h, "cmd-a");
    key(&mut h, Key::Backspace);
    input(&mut h, ">zzzz");
    assert_eq!(h.app.quick_input_query, ">zzzz");
    assert!(h.app.quick_input_items().is_empty());
    h
}
#[test]
fn palette_no_match_keeps_picker_until_escape() {
    let mut h = no_commands();
    picker(&h);
    key(&mut h, Key::Enter);
    picker(&h);
    assert_eq!(h.app.quick_input_query, ">zzzz");
    key(&mut h, Key::Escape);
    assert!(h.app.quick_input_rect().is_none());
}
#[test]
#[ignore = "explicit difference suite"]
fn palette_no_match_displays_empty_results_label() {
    let h = no_commands();
    assert!(
        find(&h, picker(&h), "No matching commands").is_some(),
        "[RK-9503] An empty command palette should show No matching commands"
    );
}

fn remove_first() -> Desktop {
    let mut h = recent();
    let area = picker(&h);
    let first = row(&h, " Apricot");
    let second = row(&h, " Berry");
    let third = row(&h, " Citrus");
    assert!(first.bottom() < second.y && second.bottom() < third.y);
    assert!(
        same_row(first, row(&h, "recently used")) && same_row(third, row(&h, "other commands"))
    );
    assert!(same_row(second, row(&h, &icon("gear"))));
    h.move_to(center(first));
    h.settle();
    let close = on_row(&h, area, first, &icon("close")).unwrap();
    h.click_at(center(close));
    h.settle();
    h.move_to((1., 1.));
    h.settle();
    h
}
#[test]
fn palette_removing_the_first_recent_pick_preserves_the_other_two() {
    let h = remove_first();
    let berry = row(&h, " Berry");
    assert!(same_row(berry, row(&h, "recently used")));
    assert!(berry.bottom() < row(&h, " Citrus").y);
}
#[test]
#[ignore = "explicit difference suite"]
fn palette_removed_pick_leaves_the_visible_list() {
    let h = remove_first();
    row(&h, " Berry");
    row(&h, " Citrus");
    assert!(
        find(&h, picker(&h), " Apricot").is_none() && h.app.quick_input_items().len() == 2,
        "[RK-9504] Removing the first recent pick should leave exactly the two other picks"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn palette_removal_retains_the_active_command() {
    let mut h = remove_first();
    let selected = same_row(row(&h, " Berry"), row(&h, &icon("gear")));
    key(&mut h, Key::Enter);
    assert!(
        selected && h.app.last_command == Some(CommandId("port.b")),
        "[RK-9505] The active second command should remain selected after removing the first"
    );
}

fn quick_files() -> (Fixture, Desktop) {
    let (ws, mut h) = project(
        &[
            ("docs/guide.md", "guide"),
            ("src/main.ts", "main"),
            ("README.md", "readme"),
        ],
        Platform::MacOs,
    );
    open(&mut h, "docs/guide.md");
    open(&mut h, "src/main.ts");
    shortcut(&mut h, "cmd-p");
    assert!(h.app.quick_input_query.is_empty());
    (ws, h)
}
fn recent_filenames(h: &Desktop) -> Vec<String> {
    let group = row(h, "recently opened");
    let area = picker(h);
    // Ignore tabs and breadcrumbs drawn behind the picker.
    let mut files = labels(h, area)
        .into_iter()
        .filter(|(s, r)| {
            r.x < area.x + 55. && ["README.md", "main.ts", "guide.md"].contains(&s.as_str())
        })
        .peekable();
    assert!(same_row(group, files.peek().unwrap().1));
    files.map(|(s, _)| s).collect()
}
#[test]
fn quick_open_delayed_file_appearance_preserves_the_highlighted_command() {
    let (ws, mut h) = quick_files();
    assert_eq!(recent_filenames(&h), ["main.ts", "guide.md"]);
    input(&mut h, ">");
    key(&mut h, Key::Down);
    let selected = |h: &Desktop| {
        let gear = row(h, &icon("gear"));
        let item = h.app.quick_input_items()[1].label.clone();
        assert!(same_row(gear, row(h, &item)));
        assert_eq!(h.app.quick_input_selected, 1);
        assert_eq!(h.app.quick_input_query, ">");
        item
    };
    let before = selected(&h);
    fs::write(ws.0.join("project/late.ts"), "late").unwrap();
    wait_for(&mut h, |a| {
        a.workspace_index.as_ref().unwrap().file_count() == 4
    });
    assert_eq!(selected(&h), before);
    key(&mut h, Key::Escape);
    shortcut(&mut h, "cmd-p");
    assert!(find(&h, picker(&h), "late.ts").is_none());
    input(&mut h, "late.ts");
    row(&h, "late.ts");
}
fn reorder() -> (Fixture, Desktop) {
    let (ws, mut h) = quick_files();
    key(&mut h, Key::Down);
    assert_eq!(recent_filenames(&h), ["main.ts", "guide.md"]);
    let side = row(&h, &icon("split-horizontal"));
    assert!(on_row(&h, picker(&h), side, "guide.md").is_some());
    h.app.nav_history.record_opened_file(Path::new("README.md"));
    refresh(&mut h);
    assert!(h.app.quick_input_query.is_empty());
    (ws, h)
}
#[test]
fn quick_open_reorders_recent_rows_without_retyping() {
    let (_ws, h) = reorder();
    assert_eq!(recent_filenames(&h), ["README.md", "main.ts", "guide.md"]);
}
#[test]
#[ignore = "explicit difference suite"]
fn quick_open_preserves_the_selected_file_when_its_row_moves() {
    let (_ws, mut h) = reorder();
    assert_eq!(recent_filenames(&h), ["README.md", "main.ts", "guide.md"]);
    let side = row(&h, &icon("split-horizontal"));
    let selected = on_row(&h, picker(&h), side, "guide.md").is_some();
    key(&mut h, Key::Enter);
    assert!(
        selected && active_title(&h) == "guide.md",
        "[RK-9506] Guide should stay selected and open on Enter after its row moves from second to third"
    );
}

#[test]
fn quick_open_description_uses_the_unrounded_highlighted_name_width() {
    let (_ws, mut h) = project(&[("src/util.ts", "text")], Platform::MacOs);
    shortcut(&mut h, "cmd-p");
    input(&mut h, "util");
    let prefix = row(&h, "util");
    let suffix = row(&h, ".ts");
    let detail = labels(&h, picker(&h))
        .into_iter()
        .find_map(|(s, r)| {
            (same_row(prefix, r) && s.replace('\\', "/") == "src/util.ts").then_some(r)
        })
        .unwrap();
    // GPUI's NoopTextSystem has different metrics. Shape both runs using
    // the same face as this window and check the actual 0.5em spacing.
    let mut fonts = cpui_test::fonts();
    WorkbenchApp::configure_fonts(&mut fonts);
    let metrics = cpui_render::FontSystem::new(&fonts).unwrap();
    let font = rscode_workbench::vsc_ui::active_system_font();
    let bold = font.bold();
    let first = metrics.measure(bold, "util") + bold.letter_spacing;
    let second = metrics.measure(font, ".ts") + font.letter_spacing;
    assert!((suffix.x - prefix.x - first).abs() < 0.01);
    assert!((detail.x - prefix.x - first - second - 0.5 * 12.).abs() < 0.01);
}

#[test]
fn workspace_symbols_highlight_the_matching_prefix_and_hide_unrelated_rows() {
    let (_ws, mut h) = symbols();
    assert!(h.app.preview_theme("dark-modern"));
    input(&mut h, "ru");
    let start = row(&h, "ru");
    let rest = row(&h, "n");
    assert!(same_row(start, rest) && start.x < rest.x);
    assert!(is_highlighted(&mut h, start));
    let details = labels(&h, picker(&h))
        .into_iter()
        .find_map(|(s, r)| {
            (same_row(start, r) && s.starts_with("Runner") && s.ends_with("src/main.ts"))
                .then_some(r)
        })
        .unwrap();
    assert!(!is_highlighted(&mut h, details));
    assert_eq!(h.app.quick_input_items().len(), 1);
    assert!(find(&h, picker(&h), "rename").is_none());
    key(&mut h, Key::Escape);
    run(&mut h, "workbench.action.showAllSymbols");
    input(&mut h, "r zzz");
    assert_eq!(h.app.quick_input_query, "#r zzz");
    assert!(h.app.quick_input_items().is_empty());
    assert!(find(&h, picker(&h), "Ln").is_none());
}
#[test]
#[ignore = "explicit difference suite"]
fn workspace_symbol_empty_query_lists_by_name() {
    let (_ws, h) = symbols();
    let area = picker(&h);
    let run = row(&h, "run");
    let main = labels(&h, area)
        .into_iter()
        .find_map(|(s, r)| (s == "Main" && r.x == run.x).then_some(r))
        .unwrap();
    let rename = row(&h, "rename");
    for title in [main, rename] {
        assert!(on_row(&h, area, title, "src/main.ts").is_some());
    }
    assert!(
        main.y < rename.y && rename.y < run.y,
        "[RK-9507] Empty workspace symbol search should list Main, rename, run in name order"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn workspace_symbol_description_uses_the_container_bullet_and_path() {
    let (_ws, h) = symbols();
    let title = row(&h, "run");
    assert!(
        on_row(&h, picker(&h), title, "Runner • src/main.ts").is_some(),
        "[RK-9508] The run symbol should show Runner • src/main.ts beside its name"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn workspace_symbol_two_words_match_name_and_container() {
    let (_ws, mut h) = symbols();
    assert!(h.app.preview_theme("dark-modern"));
    row(&h, "run");
    input(&mut h, "r runner");
    assert_eq!(h.app.quick_input_query, "#r runner");
    let area = picker(&h);
    assert!(
        find(&h, area, "r").is_some() && h.app.quick_input_items().len() == 1,
        "[RK-9509] Searching r runner should keep the run symbol from Runner"
    );
    let first = row(&h, "r");
    let container = on_row(&h, area, first, "Runner").unwrap();
    assert!(same_row(first, row(&h, "un")));
    assert!(is_highlighted(&mut h, first) && is_highlighted(&mut h, container));
}

fn active_title(h: &Desktop) -> &str {
    &h.app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap()
        .title
}
fn assert_location(h: &Desktop, offset: usize) {
    assert!(h.app.quick_input_rect().is_none());
    assert_eq!(selection(h), (offset, offset));
    let tab = h
        .app
        .editor_groups
        .active_group()
        .unwrap()
        .active_tab_ref()
        .unwrap();
    assert_eq!(tab.title, "a.txt");
    assert!(!tab.is_preview);
    label(h, h.app.last_layout.editor_rect, "a.txt");
    support::caret(h);
}
fn side_location(h: &mut Desktop, offset: usize) {
    let ids = h.app.editor_groups.leaf_ids();
    assert_eq!(ids.len(), 2);
    assert_eq!(h.app.editor_groups.active_group_id, ids[1]);
    assert_location(h, offset);
    let left = label(h, h.app.last_layout.editor_rect, "a.txt");
    h.click_at(center(left));
    h.settle();
    assert_eq!(h.app.editor_groups.active_group_id, ids[0]);
    assert_location(h, 0);
}
fn target_offset() -> usize {
    TEXT.find('}').unwrap() + 1
}
#[test]
fn goto_line_secondary_modifier_and_unpinned_preview_stay_in_the_group() {
    for (platform, modifier, pinned) in [
        (Platform::WindowsLinux, "cmd-enter", true),
        (Platform::WindowsLinux, "ctrl-enter", false),
        (Platform::MacOs, "ctrl-enter", true),
    ] {
        let (_ws, h) = line(platform, modifier, pinned);
        assert_eq!(h.app.editor_groups.leaf_count(), 1);
        assert_location(&h, target_offset());
    }
}
#[test]
#[ignore = "explicit difference suite"]
fn goto_line_pinned_ctrl_on_windows_opens_to_the_side() {
    let (_ws, mut h) = line(Platform::WindowsLinux, "ctrl-enter", true);
    assert!(
        h.app.editor_groups.leaf_count() == 2,
        "[RK-9510] With pinned Quick Open, Ctrl+Enter should open the position in a side editor on Windows"
    );
    side_location(&mut h, target_offset());
}
#[test]
#[ignore = "explicit difference suite"]
fn goto_line_pinned_command_on_mac_opens_to_the_side() {
    let (_ws, mut h) = line(Platform::MacOs, "cmd-enter", true);
    assert!(
        h.app.editor_groups.leaf_count() == 2,
        "[RK-9511] With pinned Quick Open, Cmd+Enter should open the position in a side editor on macOS"
    );
    side_location(&mut h, target_offset());
}
#[test]
#[ignore = "explicit difference suite"]
fn goto_line_alt_enter_keeps_the_source_cursor_in_place() {
    let (_ws, mut h) = line(Platform::MacOs, "alt-enter", true);
    assert!(
        h.app.editor_groups.leaf_count() == 2,
        "[RK-9512] Alt+Enter on 3:2 should open the location in the second group"
    );
    side_location(&mut h, target_offset());
}
#[test]
#[ignore = "explicit difference suite"]
fn goto_symbol_side_button_targets_the_existing_group() {
    let (_ws, mut h) = outline();
    let title = row(&h, "other");
    assert!(same_row(title, row(&h, "Ln 4")));
    h.move_to(center(title));
    h.settle();
    let side = on_row(&h, picker(&h), title, &icon("split-horizontal"));
    assert!(
        side.is_some(),
        "[RK-9513] The other symbol row should show its Open to the Side button"
    );
    let button = center(side.unwrap());
    h.move_to(button);
    h.advance(std::time::Duration::from_millis(1600));
    refresh(&mut h);
    label(&h, h.app.last_layout.bounds, "Open to the Side");
    h.click_at(button);
    h.settle();
    side_location(&mut h, TEXT.find("other").unwrap());
}

// Queue the close and the stale row event before one layout. Reopening
// with Right verifies that focus stayed on the parent submenu item.
fn stale_row(click: bool) {
    use rscode_workbench::{ShellMode, vsc_ui::floating_menu::active_submenu_rect};
    let mut h = sample();
    let bar = h.app.last_layout.activity_bar_rect.unwrap();
    h.click_at((bar.x + bar.w / 2., bar.bottom() - 22.));
    h.settle();
    let root = active_menu_rect().unwrap();
    h.move_to(center(label(&h, root, "Layout Density")));
    h.advance(std::time::Duration::from_millis(251));
    h.frame();
    let child = active_submenu_rect().unwrap();
    let pos = center(label(&h, child, "Compact"));
    if click {
        h.press_at(pos);
        assert_eq!(active_submenu_rect(), Some(child));
    }
    h.ctx.input.push_shortcut(Shortcut::new(Key::Left));
    if click {
        h.release_at(pos);
    } else {
        h.move_to(pos);
    }
    h.settle();
    assert_eq!(active_menu_rect(), Some(root));
    assert!(active_submenu_rect().is_none());
    assert_eq!(h.app.shell_metrics().mode, ShellMode::ModernDefault);
    key(&mut h, Key::Right);
    assert_eq!(active_submenu_rect(), Some(child));
    label(&h, child, "Compact");
}
#[test]
fn context_closed_submenu_ignores_the_previous_row_hover() {
    stale_row(false);
}
#[test]
fn context_closed_submenu_ignores_the_previous_row_release() {
    stale_row(true);
}

fn toolbar_item(h: &Desktop, button: &str) -> Option<Rect> {
    let area = h.app.last_layout.side_bar_rect.unwrap();
    let title = label(h, area, "Changes");
    on_row(h, area, title, &icon(button))
}
fn toolbar_choice(h: &mut Desktop, button: &str, choice: &str) {
    h.secondary_click_at(center(toolbar_item(h, button).unwrap()));
    h.settle();
    let menu = active_menu_rect().unwrap();
    let item = label(h, menu, choice);
    h.click_at(center(item));
    h.settle();
    assert!(active_menu_rect().is_none());
}
fn hide_refresh(h: &mut Desktop) {
    toolbar_choice(h, "refresh", "Hide 'Refresh'");
    assert!(toolbar_item(h, "refresh").is_none() && toolbar_item(h, "check").is_some());
}
#[test]
#[ignore = "explicit difference suite"]
fn scm_toolbar_new_window_picks_up_the_hidden_action() {
    let ws = fixture();
    let mut first = scm(&ws);
    hide_refresh(&mut first);
    let second = scm(&ws);
    assert!(
        toolbar_item(&second, "check").is_some() && toolbar_item(&second, "refresh").is_none(),
        "[RK-9514] A second workbench with the same profile should start with Refresh hidden and Commit visible"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn scm_toolbar_hiding_another_action_updates_the_other_window() {
    let ws = fixture();
    let mut first = scm(&ws);
    let mut second = scm(&ws);
    hide_refresh(&mut first);
    refresh(&mut second);
    // Establish the same starting visibility even on builds where cross-window sync is absent.
    if toolbar_item(&second, "refresh").is_some() {
        hide_refresh(&mut second);
    }
    assert!(toolbar_item(&second, "check").is_some());
    toolbar_choice(&mut first, "check", "Hide 'Commit'");
    assert!(toolbar_item(&first, "check").is_none());
    refresh(&mut second);
    assert!(
        toolbar_item(&second, "refresh").is_none() && toolbar_item(&second, "check").is_none(),
        "[RK-9515] Hiding Commit in the first window should hide both SCM actions in the second window"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn scm_toolbar_reset_updates_the_other_window() {
    let ws = fixture();
    let mut first = scm(&ws);
    let mut second = scm(&ws);
    hide_refresh(&mut first);
    refresh(&mut second);
    // Establish the same starting visibility even on builds where cross-window sync is absent.
    if toolbar_item(&second, "refresh").is_some() {
        hide_refresh(&mut second);
    }
    assert!(toolbar_item(&second, "check").is_some());
    toolbar_choice(&mut first, "check", "Reset Menu");
    assert!(toolbar_item(&first, "refresh").is_some());
    refresh(&mut second);
    assert!(
        toolbar_item(&second, "refresh").is_some() && toolbar_item(&second, "check").is_some(),
        "[RK-9516] Reset Menu in the first window should restore the hidden action in the second"
    );
}

fn extension_title(key: &str) -> Vec<String> {
    let (_ws, h) = extension("title", json!({"configurationDefaults":{(key):"MyTitle"}}));
    assert_eq!(active_title(&h), "a.txt");
    let title = names(&h, h.app.last_command_center_rect.unwrap());
    assert!(!title.is_empty());
    title
}
#[test]
#[ignore = "explicit difference suite"]
fn command_center_renders_an_extension_default_title() {
    assert!(
        extension_title("window.title")
            .iter()
            .any(|s| s == "MyTitle"),
        "[RK-9517] Command Center should display the installed extension's MyTitle default"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn command_center_separator_default_alone_leaves_search() {
    assert!(
        extension_title("window.titleSeparator")
            .iter()
            .any(|s| s == "Search"),
        "[RK-9518] With a single file and only a default title separator the command center should show Search"
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn editor_floating_content_toolbar_filters_contributions_by_extension() {
    let (_ws, h) = extension(
        "content",
        json!({
        "commands":[{"command":"content.txt","title":"Text Action"},{"command":"content.md","title":"Markdown Action"}],
        "menus":{"editor/content":[{"command":"content.txt","when":"resourceExtname == .txt"},{"command":"content.md","when":"resourceExtname == .md"}]}
        }),
    );
    assert_eq!(active_title(&h), "a.txt");
    let area = h.app.last_layout.editor_rect;
    label(&h, area, "a.txt");
    assert!(
        find(&h, area, "Text Action").is_some() && find(&h, area, "Markdown Action").is_none(),
        "[RK-9519] A txt editor should show only the matching Text Action from editor/content"
    );
}
