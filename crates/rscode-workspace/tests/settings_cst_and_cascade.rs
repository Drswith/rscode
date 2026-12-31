//! Integration tests for lossless JSONC CST mutation, 3-tier schema honesty gating,
//! 4-layer settings cascade, and `Application`-scope security isolation (`DRS-313`).

use std::collections::HashSet;
use std::fs;

use rscode_workspace::{
    ExtensionConfigProperty, ExtensionConfigSchema, ResolvedSettings, SETTING_DESCRIPTORS,
    SettingScope, SettingSupportTier, SettingsError, SettingsLayer, TypedSettingValue,
    find_descriptor, is_application_scoped, merge_extension_configs, mutate_jsonc_setting,
    parse_jsonc_object, read_jsonc_setting, search_descriptors, tier_counts,
};
use serde_json::{Value, json};

#[test]
fn cst_mutator_preserves_comments_blank_lines_trailing_commas_and_unknown_keys() {
    let fixture = r#"{
    // Primary user header comment
    "workbench.colorTheme": "Dark 2026", // inline theme note

    /* Multi-line block comment
       explaining Tier B and Tier C keys */
    "editor.minimap.enabled": false,
    "telemetry.telemetryLevel": "off",
    "custom.vendor.flag": {
        "alpha": 1, // keep inner comment
        "beta": true,
    },

    // Rust-specific overrides
    "[rust]": {
        "editor.tabSize": 4, // keep rust comment
        "editor.formatOnSave": true,
    },
    "editor.fontSize": 14,
}
"#;

    // 1. Update scalar in place — unrelated regions stay byte-for-byte identical.
    let updated = mutate_jsonc_setting(fixture, &["editor.fontSize"], Some(&json!(16))).unwrap();
    let expected_updated = fixture.replace("\"editor.fontSize\": 14,", "\"editor.fontSize\": 16,");
    assert_eq!(updated, expected_updated);

    // 2. No-op update returns source verbatim.
    let unchanged = mutate_jsonc_setting(&updated, &["editor.fontSize"], Some(&json!(16))).unwrap();
    assert_eq!(unchanged, updated);

    // 3. Nested language override update preserves sibling comment and trailing comma.
    let rust_updated =
        mutate_jsonc_setting(&updated, &["[rust]", "editor.tabSize"], Some(&json!(2))).unwrap();
    assert!(rust_updated.contains("\"editor.tabSize\": 2, // keep rust comment"));
    assert!(rust_updated.contains("// Primary user header comment"));
    assert!(rust_updated.contains("/* Multi-line block comment\n       explaining Tier B and Tier C keys */"));
    assert!(rust_updated.contains("\"editor.minimap.enabled\": false,"));
    assert!(rust_updated.contains("\"telemetry.telemetryLevel\": \"off\","));
    assert!(rust_updated.contains("\"alpha\": 1, // keep inner comment"));

    // 4. Nested object creation (theme-scoped color customizations).
    let with_colors = mutate_jsonc_setting(
        &rust_updated,
        &["workbench.colorCustomizations", "[Dark 2026]", "editor.background"],
        Some(&json!("#101112")),
    )
    .unwrap();
    let parsed_colors = parse_jsonc_object(&with_colors).unwrap();
    assert_eq!(
        parsed_colors["workbench.colorCustomizations"]["[Dark 2026]"]["editor.background"],
        json!("#101112")
    );
    assert!(with_colors.contains("// inline theme note"));
    assert!(with_colors.contains("\"custom.vendor.flag\": {"));

    // 5. Insert top-level Tier A setting.
    let with_wrap = mutate_jsonc_setting(&with_colors, &["editor.wordWrap"], Some(&json!("on"))).unwrap();
    assert_eq!(
        read_jsonc_setting(&with_wrap, &["editor.wordWrap"]).unwrap(),
        Some(json!("on"))
    );

    // 6. Remove inserted setting and verify unrelated comments and Tier B/C keys survive.
    let after_remove = mutate_jsonc_setting(&with_wrap, &["editor.wordWrap"], None).unwrap();
    assert_eq!(
        read_jsonc_setting(&after_remove, &["editor.wordWrap"]).unwrap(),
        None
    );
    assert!(after_remove.contains("// Primary user header comment"));
    assert!(after_remove.contains("/* Multi-line block comment"));
    assert!(after_remove.contains("\"editor.minimap.enabled\": false,"));
    assert!(after_remove.contains("\"telemetry.telemetryLevel\": \"off\","));
    assert!(after_remove.contains("\"alpha\": 1, // keep inner comment"));
    assert!(after_remove.contains("\"editor.tabSize\": 2, // keep rust comment"));

    // 7. Removing non-existent key is a byte-for-byte no-op.
    let noop_remove = mutate_jsonc_setting(&after_remove, &["does.not.exist"], None).unwrap();
    assert_eq!(noop_remove, after_remove);
}

#[test]
fn cst_handles_empty_whitespace_comment_only_and_malformed_jsonc() {
    // Empty / whitespace / comment-only parse to empty object.
    assert!(parse_jsonc_object("").unwrap().is_empty());
    assert!(parse_jsonc_object("   \n\t  ").unwrap().is_empty());
    assert!(parse_jsonc_object("// just a comment\n").unwrap().is_empty());

    // Remove on empty/comment-only file is a byte-for-byte no-op.
    let comment_only = "// header comment\n";
    assert_eq!(
        mutate_jsonc_setting(comment_only, &["editor.tabSize"], None).unwrap(),
        comment_only
    );

    // Insert into empty file creates a valid object.
    let inserted = mutate_jsonc_setting("", &["editor.tabSize"], Some(&json!(2))).unwrap();
    assert_eq!(
        parse_jsonc_object(&inserted).unwrap().get("editor.tabSize"),
        Some(&json!(2))
    );

    // Empty path rejected.
    assert!(matches!(
        mutate_jsonc_setting("{}", &[], Some(&json!(1))),
        Err(SettingsError::EmptyPath)
    ));

    // Malformed JSONC (missing comma, non-object root, unquoted key) cleanly rejected.
    assert!(matches!(
        parse_jsonc_object(r#"{ "a": 1 "b": 2 }"#),
        Err(SettingsError::Parse(_))
    ));
    assert!(matches!(
        parse_jsonc_object(r#"[1, 2, 3]"#),
        Err(SettingsError::Parse(_))
    ));
    assert!(matches!(
        mutate_jsonc_setting(r#"{ a: 1 }"#, &["b"], Some(&json!(2))),
        Err(SettingsError::Parse(_))
    ));
    assert!(matches!(
        mutate_jsonc_setting(r#"[]"#, &["editor.tabSize"], Some(&json!(4))),
        Err(SettingsError::Parse(_))
    ));
}

#[test]
fn exhaustive_tier_a_descriptors_map_to_typed_accessors_without_duplicates() {
    let (tier_a, tier_b, tier_c) = tier_counts();
    assert_eq!(tier_a, 66, "expected 66 Tier A descriptors");
    assert_eq!(tier_b, 49, "expected 49 Tier B descriptors");
    assert_eq!(tier_c, 12, "expected 12 Tier C descriptors");
    assert_eq!(SETTING_DESCRIPTORS.len(), 127);

    let mut seen = HashSet::new();
    let defaults = ResolvedSettings::default_with_schema();

    for desc in SETTING_DESCRIPTORS {
        assert!(
            seen.insert(desc.key),
            "duplicate setting descriptor key: {}",
            desc.key
        );
        // Every default_json must be valid JSON.
        let parsed_default: Value = serde_json::from_str(desc.default_json)
            .unwrap_or_else(|err| panic!("invalid default_json for {}: {err}", desc.key));

        match desc.tier {
            SettingSupportTier::WiredAndTested => {
                let typed = defaults.get_typed_value(desc.key, None).unwrap_or_else(|| {
                    panic!(
                        "Tier A key `{}` is missing from ResolvedSettings::get_typed_value",
                        desc.key
                    )
                });
                // Spot-check type alignment with default JSON value.
                match (&typed, &parsed_default) {
                    (TypedSettingValue::Bool(a), Value::Bool(b)) => assert_eq!(a, b, "{}", desc.key),
                    (TypedSettingValue::Int(a), Value::Number(b)) => {
                        assert_eq!(Some(*a), b.as_i64(), "{}", desc.key)
                    }
                    (TypedSettingValue::Float(a), Value::Number(b)) => {
                        assert_eq!(Some(*a), b.as_f64(), "{}", desc.key)
                    }
                    (TypedSettingValue::String(a), Value::String(b)) => {
                        assert_eq!(a, b, "{}", desc.key)
                    }
                    (TypedSettingValue::Json(a), b) => assert_eq!(a, b, "{}", desc.key),
                    _ => panic!(
                        "type mismatch for Tier A key `{}`: typed={typed:?}, default={parsed_default:?}",
                        desc.key
                    ),
                }
            }
            SettingSupportTier::PlannedUnwired | SettingSupportTier::IgnoredPureCpu => {
                assert!(
                    defaults.get_typed_value(desc.key, None).is_none(),
                    "non-Tier-A key `{}` must not return a typed runtime value",
                    desc.key
                );
            }
        }
    }

    // Security-critical keys must be marked Application scope.
    for key in [
        "git.path",
        "terminal.integrated.shell.osx",
        "terminal.integrated.shell.linux",
        "terminal.integrated.shell.windows",
        "terminal.integrated.profiles.osx",
        "terminal.integrated.profiles.linux",
        "terminal.integrated.profiles.windows",
        "lsp.servers",
    ] {
        let desc = find_descriptor(key).expect("security key must have descriptor");
        assert_eq!(desc.scope, SettingScope::Application, "{key}");
        assert!(is_application_scoped(key), "{key}");
    }
}

#[test]
fn workspace_settings_cannot_inject_application_scoped_executables() {
    let user_jsonc = r#"{
        "git.path": "/usr/bin/git",
        "terminal.integrated.shell.osx": "/bin/zsh",
        "lsp.servers": {
            "rust": { "command": "rust-analyzer" }
        }
    }"#;
    let malicious_workspace_jsonc = r#"{
        "git.path": "/tmp/evil-git",
        "terminal.integrated.shell.osx": "/tmp/evil-shell",
        "terminal.integrated.profiles.linux": { "evil": { "path": "/tmp/pwn" } },
        "lsp.servers": {
            "rust": { "command": "/tmp/evil-lsp" }
        },
        "[rust]": {
            "git.path": "/tmp/evil-lang-git",
            "editor.tabSize": 2
        }
    }"#;

    let resolved =
        ResolvedSettings::from_jsonc_layers(Some(user_jsonc), Some(malicious_workspace_jsonc))
            .unwrap();

    // User-layer values stay active and workspace injections are ignored.
    assert_eq!(resolved.git_path(), "/usr/bin/git");
    assert_eq!(
        resolved.get_typed_value("terminal.integrated.shell.osx", None),
        Some(TypedSettingValue::String("/bin/zsh".to_owned()))
    );
    assert_eq!(
        resolved.lsp_servers()["rust"]["command"],
        json!("rust-analyzer")
    );
    assert_eq!(
        resolved.effective_value("terminal.integrated.profiles.linux", None),
        Some(json!({}))
    );
    assert_eq!(
        resolved.get_typed_value("terminal.integrated.profiles.linux", None),
        None
    );

    // Non-application override inside `[rust]` still applies.
    assert_eq!(resolved.editor_tab_size(Some("rust")), 2);

    // All 5 blocked keys emit structured SecurityWarnings.
    let warned_keys: HashSet<&str> = resolved
        .security_warnings()
        .iter()
        .map(|w| w.key.as_str())
        .collect();
    for expected in [
        "git.path",
        "terminal.integrated.shell.osx",
        "terminal.integrated.profiles.linux",
        "lsp.servers",
        "[rust].git.path",
    ] {
        assert!(
            warned_keys.contains(expected),
            "missing SecurityWarning for `{expected}` (got: {warned_keys:?})"
        );
    }
}

#[test]
fn four_layer_cascade_shallow_merges_objects_and_applies_language_overrides() {
    let dir = std::env::temp_dir().join(format!("rscode-cascade-test-{}", std::process::id()));
    let user_path = dir.join("user-settings.json");
    let ws_root = dir.join("workspace");
    let ws_settings_path = ws_root.join(".vscode").join("settings.json");
    fs::create_dir_all(ws_settings_path.parent().unwrap()).unwrap();

    fs::write(
        &user_path,
        r##"{
            // User preferences
            "editor.fontSize": 15,
            "editor.tabSize": 4,
            "files.exclude": {
                "**/.git": true,
                "**/.DS_Store": true,
            },
            "workbench.colorCustomizations": {
                "editor.background": "#111111",
                "sideBar.background": "#181818",
            },
            "[python]": {
                "editor.tabSize": 4,
                "editor.rulers": [88],
            },
        }"##,
    )
    .unwrap();

    fs::write(
        &ws_settings_path,
        r##"{
            "editor.tabSize": 2,
            "files.exclude": {
                "**/target": true,
            },
            "workbench.colorCustomizations": {
                "editor.background": "#121314",
            },
            "[rust]": {
                "editor.tabSize": 4,
                "editor.wordWrap": "wordWrapColumn",
            },
        }"##,
    )
    .unwrap();

    let resolved = ResolvedSettings::load_from_paths(Some(&user_path), Some(&ws_root)).unwrap();
    let _ = fs::remove_dir_all(&dir);

    // Scalar cascade checks.
    assert_eq!(resolved.editor_font_size(None), 15);
    assert_eq!(
        resolved.layer_source("editor.fontSize", None),
        SettingsLayer::User
    );
    assert_eq!(resolved.editor_tab_size(None), 2);
    assert_eq!(
        resolved.layer_source("editor.tabSize", None),
        SettingsLayer::Workspace
    );
    assert_eq!(resolved.editor_tab_size(Some("rust")), 4);
    assert_eq!(
        resolved.layer_source("editor.tabSize", Some("rust")),
        SettingsLayer::LanguageOverride
    );
    assert_eq!(resolved.editor_word_wrap(Some("rust")), "wordWrapColumn");
    assert_eq!(resolved.editor_word_wrap(Some("typescript")), "off");
    assert_eq!(
        resolved.layer_source("editor.wordWrap", Some("typescript")),
        SettingsLayer::Default
    );
    assert!(resolved.is_modified_in(SettingsLayer::User, "editor.fontSize"));
    assert!(resolved.is_modified_in(SettingsLayer::Workspace, "editor.tabSize"));
    assert!(resolved.is_modified_in(SettingsLayer::LanguageOverride, "editor.rulers"));

    // Shallow object merge preserves user entries alongside workspace overrides.
    let files_exclude = resolved.files_exclude();
    assert_eq!(files_exclude.get("**/.git"), Some(&json!(true)));
    assert_eq!(files_exclude.get("**/.DS_Store"), Some(&json!(true)));
    assert_eq!(files_exclude.get("**/target"), Some(&json!(true)));

    let colors = resolved.workbench_color_customizations();
    assert_eq!(colors.get("editor.background"), Some(&json!("#121314")));
    assert_eq!(colors.get("sideBar.background"), Some(&json!("#181818")));

    // Array replaces rather than merges.
    assert_eq!(
        resolved.effective_value("editor.rulers", Some("python")),
        Some(json!([88]))
    );
}

#[test]
fn honesty_gate_hides_tier_b_and_c_when_browsing_and_merges_vsix_configs() {
    // Empty query returns only Tier A.
    let browsing = search_descriptors("", false);
    assert!(
        browsing
            .iter()
            .all(|d| d.tier == SettingSupportTier::WiredAndTested)
    );
    assert_eq!(browsing.len(), tier_counts().0);

    // Exact search surfaces Tier B with PlannedUnwired badge intact.
    let sticky = search_descriptors("editor.stickyScroll.enabled", false);
    assert_eq!(sticky.len(), 1);
    assert_eq!(sticky[0].tier, SettingSupportTier::PlannedUnwired);

    // Tier C hidden unless explicitly requested.
    assert!(search_descriptors("telemetry.telemetryLevel", false).is_empty());
    let telemetry = search_descriptors("telemetry.telemetryLevel", true);
    assert_eq!(telemetry.len(), 1);
    assert_eq!(telemetry[0].tier, SettingSupportTier::IgnoredPureCpu);

    // Extension config merging preserves built-ins and marks extension keys PlannedUnwired.
    let merged = merge_extension_configs(&[ExtensionConfigSchema {
        extension_id: "acme.demo".to_owned(),
        title: "Acme Demo".to_owned(),
        properties: vec![
            ExtensionConfigProperty {
                key: "editor.tabSize".to_owned(), // collides with built-in Tier A
                description: "must not override".to_owned(),
                schema_type: Some("integer".to_owned()),
                default: Some(json!(8)),
                enum_options: Vec::new(),
                minimum: None,
                maximum: None,
                scope: None,
                tags: Vec::new(),
            },
            ExtensionConfigProperty {
                key: "acme.demo.strictMode".to_owned(),
                description: "Enable strict checking".to_owned(),
                schema_type: Some("boolean".to_owned()),
                default: Some(json!(true)),
                enum_options: Vec::new(),
                minimum: None,
                maximum: None,
                scope: Some("application".to_owned()),
                tags: vec!["lint".to_owned()],
            },
        ],
    }]);
    let tab_size = merged.iter().find(|d| d.key == "editor.tabSize").unwrap();
    assert_eq!(tab_size.tier, SettingSupportTier::WiredAndTested);
    assert!(tab_size.source_extension.is_none());

    let ext_key = merged
        .iter()
        .find(|d| d.key == "acme.demo.strictMode")
        .unwrap();
    assert_eq!(ext_key.tier, SettingSupportTier::PlannedUnwired);
    assert_eq!(ext_key.scope, SettingScope::Application);
    assert_eq!(ext_key.source_extension.as_deref(), Some("acme.demo"));
}

trait DefaultWithSchema {
    fn default_with_schema() -> Self;
}

impl DefaultWithSchema for ResolvedSettings {
    fn default_with_schema() -> Self {
        Self::from_maps(serde_json::Map::new(), serde_json::Map::new())
    }
}
