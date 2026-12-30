//! M11 integration tests: Zero-zombie-switch table-driven `Settings Editor`, 3-tier honesty
//! gate, `@modified`/`@ext:`/`@lang:`/`@unsupported` filters, `Application`-scope security
//! notice, and bidirectional lossless JSONC CST `settings.json` sync (`DRS-315`).

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use cpui::{Context, Offscreen, Shortcut, Theme};
use cpui_test::Harness;
use rscode_core::EditCommand;
use rscode_syntax::LanguageId;
use rscode_workbench::editor_groups::TabKind;
use rscode_workbench::settings_editor::{
    ParsedSearchFilter, RowWidgetState, SETTINGS_EDITOR_VIRTUAL_PATH, SettingsEditorAction,
    SettingsScopeTab,
};
use rscode_workbench::{WorkbenchApp, extensions};
use rscode_workspace::{CommandId, Platform, SettingScope, SettingSupportTier};
use serde_json::{Map, Value};

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rscode-m11-settings-ui-{label}-{}-{nanos}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn new_app(ws: PathBuf, user_settings: PathBuf) -> WorkbenchApp {
    WorkbenchApp::with_platform_and_settings(vec![ws], Platform::host(), Some(user_settings))
}

fn active_tab_kind(app: &WorkbenchApp) -> Option<TabKind> {
    app.editor_groups
        .active_group()
        .and_then(|g| g.active_tab_ref())
        .map(|t| t.kind)
}

fn count_settings_tabs(app: &WorkbenchApp) -> usize {
    app.editor_groups.active_group().map_or(0, |g| {
        g.tabs
            .iter()
            .filter(|t| t.kind == TabKind::SettingsEditor)
            .count()
    })
}

#[test]
fn cmd_comma_opens_and_reuses_settings_editor_tab() {
    let dir = temp_dir("open-shortcut");
    let user_settings = dir.join("user").join("settings.json");
    let ws = dir.join("ws");
    fs::create_dir_all(&ws).unwrap();

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = new_app(ws, user_settings);
    app.set_font_kinds(kinds);

    let mut harness = Harness::new(app);
    harness.frame();
    harness.shortcut(Shortcut::command(','));
    harness.frame();

    // Default in VS Code 1.151.1: Cmd+, opens the centered floating Settings modal.
    assert!(harness.app.settings_editor.modal_open);
    assert!(harness.app.preferences_modal_open());
    assert_eq!(count_settings_tabs(&harness.app), 0);

    // Invoking Dock to Editor transitions into a single docked SettingsEditor tab.
    harness.app.dock_settings_editor_to_tab();
    assert!(!harness.app.settings_editor.modal_open);
    assert_eq!(active_tab_kind(&harness.app), Some(TabKind::SettingsEditor));
    assert_eq!(count_settings_tabs(&harness.app), 1);

    // Invoking OPEN_SETTINGS again reuses the existing tab instead of duplicating.
    harness.app.execute_command(CommandId::OPEN_SETTINGS);
    assert_eq!(count_settings_tabs(&harness.app), 1);
    assert_eq!(
        harness
            .app
            .editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            .map(|t| t.rel_path.to_string_lossy().into_owned()),
        Some(SETTINGS_EDITOR_VIRTUAL_PATH.to_owned())
    );

    // Verify rendering settles on pure-CPU offscreen with zero continuous repaints.
    let mut renderer = Offscreen::with_fonts(1280.0, 800.0, 1.0, &fonts).unwrap();
    let mut ctx = Context::new(Theme::dark());
    let mut out = ctx.frame(&mut renderer, &mut harness.app);
    for _ in 0..6 {
        out = ctx.frame(&mut renderer, &mut harness.app);
        if !out.repaint {
            break;
        }
    }
    assert!(!out.repaint, "Settings Editor frame must settle cleanly");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tier_a_cst_mutation_preserves_comments_unknown_keys_syncs_buffer_and_resets() {
    let dir = temp_dir("cst-roundtrip");
    let user_dir = dir.join("user");
    let ws = dir.join("ws");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let user_settings = user_dir.join("settings.json");

    let initial_jsonc = r#"{
    // Leading user comment must survive verbatim
    "editor.minimap.enabled": false, /* Tier B block comment */
    "acme.unknownKey": "keep-me",
    "editor.fontSize": 14
}
"#;
    fs::write(&user_settings, initial_jsonc).unwrap();

    let mut app = new_app(ws, user_settings.clone());
    app.execute_command(CommandId::OPEN_SETTINGS_JSON);
    let json_buf_id = app.active_buffer_id().expect("settings.json buffer open");
    app.execute_command(CommandId::OPEN_SETTINGS);

    // Mutate Tier A key `editor.tabSize` -> 2.
    app.mutate_setting_in_scope(SettingsScopeTab::User, None, "editor.tabSize", Some(2.into()))
        .expect("mutate tabSize");

    let after_set = fs::read_to_string(&user_settings).unwrap();
    assert!(after_set.contains("// Leading user comment must survive verbatim"));
    assert!(after_set.contains("/* Tier B block comment */"));
    assert!(after_set.contains("\"editor.minimap.enabled\": false"));
    assert!(after_set.contains("\"acme.unknownKey\": \"keep-me\""));
    assert!(after_set.contains("\"editor.tabSize\": 2"));

    // Live ResolvedSettings & active editor settings updated immediately.
    assert_eq!(app.editor_settings_for_lang(LanguageId::Rust).render.tab_width, 2);

    // Open settings.json buffer reflects the mutation cleanly.
    let (buf_text, is_dirty) = app
        .buffer_text_and_dirty(json_buf_id)
        .expect("settings.json buffer text");
    assert_eq!(buf_text, after_set);
    assert!(!is_dirty);

    // Modified indicator is active in Settings Editor.
    app.settings_editor.query = "editor.tabSize".to_owned();
    app.sync_settings_editor_for_test();
    let row = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "editor.tabSize")
        .expect("editor.tabSize row");
    assert!(row.modified_in_active_scope);
    assert!(row.is_interactive());

    // Reset Setting removes `editor.tabSize` cleanly while keeping comments & unknown keys.
    app.mutate_setting_in_scope(SettingsScopeTab::User, None, "editor.tabSize", None)
        .expect("reset tabSize");
    let after_reset = fs::read_to_string(&user_settings).unwrap();
    assert!(!after_reset.contains("\"editor.tabSize\""));
    assert!(after_reset.contains("// Leading user comment must survive verbatim"));
    assert!(after_reset.contains("/* Tier B block comment */"));
    assert!(after_reset.contains("\"editor.minimap.enabled\": false"));
    assert!(after_reset.contains("\"acme.unknownKey\": \"keep-me\""));
    assert_eq!(app.editor_settings_for_lang(LanguageId::Rust).render.tab_width, 4);

    app.sync_settings_editor_for_test();
    let row_after = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "editor.tabSize")
        .expect("row after reset");
    assert!(!row_after.modified_in_active_scope);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn preferences_lists_reuse_clean_json_until_close_and_release_discarded_edits() {
    let dir = temp_dir("json-lifetime");
    let ws = dir.join("ws");
    fs::create_dir_all(&ws).unwrap();
    for (open_json, open_list) in [
        (CommandId::OPEN_SETTINGS_JSON, CommandId::OPEN_SETTINGS),
        (CommandId::OPEN_KEYBINDINGS_JSON, CommandId::OPEN_GLOBAL_KEYBINDINGS),
    ] {
        let mut app = new_app(ws.clone(), dir.join("user/settings.json"));
        app.execute_command(open_json);
        let clean = app.active_buffer_id().unwrap();
        app.execute_command(open_list);
        assert_eq!(app.settings_editor.modal_open, open_list == CommandId::OPEN_SETTINGS);
        assert_eq!(app.keybindings_editor.modal_open, open_list == CommandId::OPEN_GLOBAL_KEYBINDINGS);
        assert!(app.buffer_text_and_dirty(clean).is_some());
        app.execute_command(open_json);
        assert_eq!(app.active_buffer_id(), Some(clean));
        app.close_preferences_modal();
        assert!(app.buffer_text_and_dirty(clean).is_some());
        app.close_preferences_modal();
        assert!(app.buffer_text_and_dirty(clean).is_none());

        app.execute_command(open_list);
        app.execute_command(open_json);
        let dirty = app.active_buffer_id().unwrap();
        assert!(app.apply_edit_for_test(EditCommand::ReplaceRanges {
            edits: vec![(0..0, "/* draft */".to_owned())],
        }));
        app.close_preferences_modal();
        app.resolve_pending_group_close(rscode_workbench::DirtyGroupCloseAction::DontSave);
        assert!(app.settings_editor.modal_open || app.keybindings_editor.modal_open);
        assert!(app.buffer_text_and_dirty(dirty).is_none());
        app.close_preferences_modal();

        app.execute_command(open_json);
        let standalone = app.active_buffer_id().unwrap();
        app.close_preferences_modal();
        assert!(!app.preferences_modal_open());
        assert!(app.buffer_text_and_dirty(standalone).is_none());
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn honesty_gate_hides_tier_b_c_in_default_browsing_and_shows_readonly_on_search() {
    let dir = temp_dir("honesty-gate");
    let user_settings = dir.join("user").join("settings.json");
    let ws = dir.join("ws");
    fs::create_dir_all(&ws).unwrap();

    let mut app = new_app(ws, user_settings);
    app.open_settings_editor();
    app.sync_settings_editor_for_test();

    // Default category browsing MUST contain Tier A only.
    assert!(!app.settings_editor.rows.is_empty());
    assert!(
        app.settings_editor
            .rows
            .iter()
            .all(|r| r.tier == SettingSupportTier::WiredAndTested),
        "default Settings Editor browsing must hide all Tier B and Tier C keys"
    );
    assert!(
        !app.settings_editor
            .rows
            .iter()
            .any(|r| r.key == "editor.stickyScroll.enabled")
    );
    assert!(
        !app.settings_editor
            .rows
            .iter()
            .any(|r| r.key == "telemetry.telemetryLevel")
    );

    // Searching `editor.stickyScroll.enabled` shows strictly a read-only `Planned` card.
    app.settings_editor.query = "editor.stickyScroll.enabled".to_owned();
    app.sync_settings_editor_for_test();
    let sticky = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "editor.stickyScroll.enabled")
        .expect("stickyScroll row on exact search");
    assert_eq!(sticky.tier, SettingSupportTier::PlannedUnwired);
    assert!(!sticky.is_interactive());
    assert!(matches!(sticky.widget, RowWidgetState::ReadOnly));
    assert_eq!(
        sticky.unsupported_badge(),
        Some("Planned — 当前版本暂未接线")
    );

    // `@unsupported` reveals both Tier B and Tier C as read-only cards only.
    app.settings_editor.query = "@unsupported".to_owned();
    app.sync_settings_editor_for_test();
    assert!(!app.settings_editor.rows.is_empty());
    assert!(
        app.settings_editor
            .rows
            .iter()
            .all(|r| r.tier != SettingSupportTier::WiredAndTested && !r.is_interactive())
    );
    let telemetry = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "telemetry.telemetryLevel")
        .expect("telemetry Tier C row");
    assert_eq!(telemetry.tier, SettingSupportTier::IgnoredPureCpu);
    assert_eq!(
        telemetry.unsupported_badge(),
        Some("Unsupported in pure-CPU runtime")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn modifier_filters_modified_lang_and_ext_work_accurately() {
    let dir = temp_dir("filters");
    let user_dir = dir.join("user");
    let ws = dir.join("ws");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let user_settings = user_dir.join("settings.json");
    fs::write(
        &user_settings,
        r#"{
    "editor.fontSize": 16,
    "[rust]": {
        "editor.tabSize": 2
    }
}
"#,
    )
    .unwrap();

    let mut app = new_app(ws, user_settings.clone());
    let pkg: rscode_vsix::InstalledVsixPackage = serde_json::from_value(serde_json::json!({
        "id": { "publisher": "acme", "name": "rust-tools" },
        "version": "1.0.0",
        "displayName": "Acme Rust Tools",
        "installDir": dir.join("ext"),
        "hasIgnoredJsEntrypoint": false,
        "contributes": {
            "configuration": [{
                "title": "Acme Tools",
                "properties": {
                    "acme.checkOnSave": {
                        "type": "boolean",
                        "default": true,
                        "description": "Run Acme check on save"
                    }
                }
            }]
        }
    }))
    .expect("construct mock extension pkg");
    app.extensions.installed.push(extensions::ExtensionRecord {
        pkg,
        disabled: false,
        meta_line: "acme.rust-tools · v1.0.0".to_owned(),
        theme_ids: Vec::new(),
        icon_theme_ids: Vec::new(),
    });

    app.open_settings_editor();

    // `@modified` returns only `editor.fontSize`.
    app.settings_editor.query = "@modified".to_owned();
    app.sync_settings_editor_for_test();
    let keys: Vec<&str> = app.settings_editor.rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys, vec!["editor.fontSize"]);

    // `@lang:rust` filters strictly to LanguageOverridable keys and edits under `[rust]`.
    app.settings_editor.query = "@lang:rust".to_owned();
    app.sync_settings_editor_for_test();
    assert!(!app.settings_editor.rows.is_empty());
    assert!(
        app.settings_editor
            .rows
            .iter()
            .all(|r| r.scope == SettingScope::LanguageOverridable)
    );
    let rust_tab = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "editor.tabSize")
        .expect("rust editor.tabSize");
    assert!(rust_tab.modified_in_active_scope);

    // `@lang:rust @modified` narrows to only `editor.tabSize`.
    app.settings_editor.query = "@lang:rust @modified".to_owned();
    app.sync_settings_editor_for_test();
    assert_eq!(
        app.settings_editor
            .rows
            .iter()
            .map(|r| r.key.as_str())
            .collect::<Vec<_>>(),
        vec!["editor.tabSize"]
    );

    // Editing under `@lang:rust` writes into `"[rust]"` block.
    app.mutate_setting_in_scope(
        SettingsScopeTab::User,
        Some("rust"),
        "editor.wordWrap",
        Some(Value::String("on".to_owned())),
    )
    .expect("write rust wordWrap override");
    assert_eq!(app.resolved_settings().editor_word_wrap(Some("rust")), "on");
    assert_eq!(app.resolved_settings().editor_word_wrap(None), "off");

    // `@ext:acme.rust-tools` filters extension-contributed entries (strictly read-only).
    assert_eq!(
        ParsedSearchFilter::parse("@ext:acme.rust-tools").ext_filter.as_deref(),
        Some("acme.rust-tools")
    );
    app.settings_editor.query = "@ext:acme.rust-tools".to_owned();
    app.sync_settings_editor_for_test();
    assert_eq!(app.settings_editor.rows.len(), 1);
    assert_eq!(app.settings_editor.rows[0].key, "acme.checkOnSave");
    assert!(!app.settings_editor.rows[0].is_interactive());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn workspace_scope_blocks_application_keys_with_user_jump_link() {
    let dir = temp_dir("app-scope");
    let user_settings = dir.join("user").join("settings.json");
    let ws = dir.join("ws");
    fs::create_dir_all(&ws).unwrap();

    let mut app = new_app(ws, user_settings);
    app.open_settings_editor();
    app.settings_editor.scope_tab = SettingsScopeTab::Workspace;
    app.settings_editor.query = "git.path".to_owned();
    app.sync_settings_editor_for_test();

    let git_row = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "git.path")
        .expect("git.path row");
    assert_eq!(git_row.scope, SettingScope::Application);
    assert!(git_row.blocked_application_scope);
    assert!(!git_row.is_interactive());
    assert!(matches!(git_row.widget, RowWidgetState::ReadOnly));

    // Mutating `git.path` in Workspace scope is strictly rejected.
    assert!(
        app.mutate_setting_in_scope(
            SettingsScopeTab::Workspace,
            None,
            "git.path",
            Some(Value::String("/tmp/evil-git".to_owned()))
        )
        .is_err()
    );

    // Clicking "Open in User Settings" switches to User tab and highlights `git.path`.
    let jump = SettingsEditorAction::OpenInUserSettings("git.path".to_owned());
    app.settings_editor.scope_tab = SettingsScopeTab::User;
    app.settings_editor.highlighted_key = Some("git.path".to_owned());
    app.settings_editor.query = match jump {
        SettingsEditorAction::OpenInUserSettings(k) => k,
        _ => unreachable!(),
    };
    app.settings_editor.mark_dirty();
    app.sync_settings_editor_for_test();

    let git_user = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "git.path")
        .expect("git.path in User scope");
    assert!(!git_user.blocked_application_scope);
    assert!(git_user.is_interactive());
    assert!(git_user.highlighted);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn saving_open_settings_json_buffer_updates_settings_editor_and_live_runtime() {
    let dir = temp_dir("bidirectional-save");
    let user_dir = dir.join("user");
    let ws = dir.join("ws");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let user_settings = user_dir.join("settings.json");
    fs::write(&user_settings, "{\n    \"editor.tabSize\": 4\n}\n").unwrap();

    let mut app = new_app(ws.clone(), user_settings.clone());
    app.execute_command(CommandId::OPEN_SETTINGS_JSON);
    let buf_id = app.active_buffer_id().expect("settings.json buffer");

    // Edit open User settings.json buffer to set tabSize = 8 and wordWrap = "on".
    let (old_text, _) = app.buffer_text_and_dirty(buf_id).expect("initial buffer text");
    let end = old_text.chars().count();
    let new_content =
        "{\n    // Edited directly\n    \"editor.tabSize\": 8,\n    \"editor.wordWrap\": \"on\"\n}\n";
    assert!(app.apply_edit_for_test(EditCommand::ReplaceRanges {
        edits: vec![(0..end, new_content.to_owned())],
    }));

    app.execute_command(CommandId::SAVE);

    // Live runtime settings reflect saved JSONC immediately.
    assert_eq!(app.editor_settings_for_lang(LanguageId::Rust).render.tab_width, 8);
    assert_eq!(app.resolved_settings().editor_word_wrap(None), "on");

    // Settings Editor widgets reflect saved values immediately.
    app.settings_editor.query = "editor.tabSize".to_owned();
    app.sync_settings_editor_for_test();
    let tab_row = app
        .settings_editor
        .rows
        .iter()
        .find(|r| r.key == "editor.tabSize")
        .expect("tabSize row");
    assert!(tab_row.modified_in_active_scope);
    match &tab_row.widget {
        RowWidgetState::Int { draft, .. } => assert_eq!(draft, "8"),
        other => panic!("expected Int widget, got {other:?}"),
    }

    // Lossless import helper merges a map into User settings while keeping comments.
    let mut imported = Map::new();
    imported.insert("files.autoSave".to_owned(), Value::String("afterDelay".to_owned()));
    let n = app.merge_map_into_user_settings(&imported).expect("merge import");
    assert_eq!(n, 1);
    let on_disk = fs::read_to_string(&user_settings).unwrap();
    assert!(on_disk.contains("// Edited directly"));
    assert!(on_disk.contains("\"editor.tabSize\": 8"));
    assert!(on_disk.contains("\"files.autoSave\": \"afterDelay\""));

    // OPEN_WORKSPACE_SETTINGS_JSON creates and opens `<ws>/.vscode/settings.json`.
    app.execute_command(CommandId::OPEN_WORKSPACE_SETTINGS_JSON);
    assert!(ws.join(".vscode").join("settings.json").is_file());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn commit_theme_uses_lossless_cst_and_color_theme_hot_rewires() {
    let dir = temp_dir("theme-cst");
    let user_dir = dir.join("user");
    let ws = dir.join("ws");
    fs::create_dir_all(&user_dir).unwrap();
    fs::create_dir_all(&ws).unwrap();
    let user_settings = user_dir.join("settings.json");
    let initial = r#"{
    // Keep user comment on theme switch
    "editor.tabSize": 2,
    "[rust]": {
        "editor.wordWrap": "on"
    },
    "workbench.colorTheme": "dark-modern"
}
"#;
    fs::write(&user_settings, initial).unwrap();

    let mut app = new_app(ws, user_settings.clone());
    assert_eq!(app.committed_theme_id, "dark-modern");
    assert!(app.commit_theme("light-modern"));

    let on_disk = fs::read_to_string(&user_settings).unwrap();
    assert!(on_disk.contains("// Keep user comment on theme switch"));
    assert!(on_disk.contains("\"editor.tabSize\": 2"));
    assert!(on_disk.contains("\"[rust]\""));
    assert!(on_disk.contains("\"editor.wordWrap\": \"on\""));
    assert!(on_disk.contains("\"workbench.colorTheme\": \"light-modern\""));

    // Hot-rewiring `workbench.colorTheme` via `apply_settings_jsonc` switches active theme.
    app.apply_settings_jsonc(Some(r#"{ "workbench.colorTheme": "dark-modern" }"#), None)
        .unwrap();
    assert_eq!(app.committed_theme_id, "dark-modern");
    assert_eq!(app.active_theme_id, "dark-modern");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tier_a_honesty_demotes_unwired_keys_and_watcher_shuts_down_cleanly() {
    let (a, b, c) = rscode_workspace::tier_counts();
    assert_eq!(a, 65);
    assert_eq!(b, 49);
    assert_eq!(c, 12);

    // Keys scheduled for M14 or unimplemented must be read-only Tier B, never zombie switches.
    for key in [
        "editor.fontFamily",
        "files.encoding",
        "terminal.integrated.profiles.osx",
        "git.autofetch",
    ] {
        let desc = rscode_workspace::find_descriptor(key).expect(key);
        assert_eq!(
            desc.tier,
            SettingSupportTier::PlannedUnwired,
            "expected `{key}` to be demoted to PlannedUnwired"
        );
    }

    // `SettingsWatcher` must initialize off-thread and drop-before-join cleanly.
    let dir = temp_dir("watcher-drop");
    let user_settings = dir.join("settings.json");
    fs::write(&user_settings, "{\n}\n").unwrap();
    let watcher = rscode_workspace::SettingsWatcher::spawn(
        Some(user_settings),
        None,
        Box::new(|| {}),
    );
    let started = std::time::Instant::now();
    drop(watcher);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "SettingsWatcher::drop must shut down promptly"
    );
    let _ = fs::remove_dir_all(&dir);
}
