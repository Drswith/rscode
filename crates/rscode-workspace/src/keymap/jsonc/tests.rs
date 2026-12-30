use super::*;

fn edit(
    doc: &str,
    source: KeybindingSource,
    original_when: &str,
    replacement: Option<(&str, &str)>,
) -> Result<String, KeymapError> {
    let platform = Platform::MacOs;
    let chord = |key| KeyChord::parse_for_platform(key, platform).unwrap();
    mutate_keybindings_jsonc(
        doc,
        &KeybindingMutation::EditRow {
            command: "example".into(),
            chord: chord("cmd+k cmd+s"),
            source,
            original_when: original_when.into(),
            replacement: replacement.map(|(key, when)| (chord(key), when.to_owned())),
            platform,
        },
    )
}

#[test]
fn edit_user_when_preserves_alias_comments_and_sibling_conditions() {
    let doc = r#"[
  // original comment
  {"key":"MOD+K  Command+S", /* keep */ "command":"example","when":" editorTextFocus "},
  {"key":"cmd+k cmd+s","command":"example","when":"terminalFocus","args":{"count":2}},
  {"key":"cmd+k cmd+s","command":"-example","when":"editorTextFocus"},
]"#;
    let result = edit(
        doc,
        KeybindingSource::User,
        "editorTextFocus ",
        Some(("cmd+k cmd+s", " inputFocus ")),
    )
    .unwrap();
    assert_eq!(result, doc.replace(" editorTextFocus ", "inputFocus"));
    let cleared = edit(
        &result,
        KeybindingSource::User,
        "inputFocus",
        Some(("cmd+p", " ")),
    )
    .unwrap();
    let rows = parse_keybindings_jsonc(&cleared).unwrap();
    assert_eq!(rows[0].key, "cmd+p");
    assert_eq!(rows[0].when, None);
    assert!(cleared.contains("/* keep */"));
    let removed = edit(doc, KeybindingSource::User, "editorTextFocus", None).unwrap();
    assert!(removed.contains("// original comment"));
    assert!(removed.contains(r#""args":{"count":2}"#));
    assert_eq!(
        parse_keybindings_jsonc(&removed).unwrap(),
        parse_keybindings_jsonc(doc).unwrap()[1..]
    );
}

#[test]
fn edit_user_refuses_ambiguous_stale_and_unsupported_rows() {
    for doc in [
        "[]",
        r#"[{"command":"example","key":"mod+k mod+s","when":"editorTextFocus"}]"#,
        r#"[{"command":"example","key":"mod+k mod+s"},{"command":"example","key":"CMD+k cmd+s","when":" "}]"#,
        r#"[{"command":"example","key":"mod+k mod+s","args":null}]"#,
        r#"[{"command":"example","key":"mod+k mod+s","systemWide":false}]"#,
        r#"[{"command":"example","key":"mod+k mod+s","when":true}]"#,
        r#"[{"command":"example","key":"mod+k mod+s","key":"cmd+q"}]"#,
    ] {
        for replacement in [None, Some(("cmd+p", ""))] {
            assert!(
                edit(doc, KeybindingSource::User, "", replacement).is_err(),
                "{doc}"
            );
        }
    }
}

#[test]
fn edit_user_validates_destination_on_the_selected_platform() {
    let doc = r#"[
      {"key":"mod+k mod+s","command":"example"},
      {"key":"cmd+k cmd+s","command":"example"},
      {"key":"control+p","command":"example","when":"inputFocus"}
    ]"#;
    let platform = Platform::WindowsLinux;
    let chord = |key| KeyChord::parse_for_platform(key, platform).unwrap();
    let change = |when: &str| {
        mutate_keybindings_jsonc(
            doc,
            &KeybindingMutation::EditRow {
                command: "example".into(),
                chord: chord("ctrl+k ctrl+s"),
                source: KeybindingSource::User,
                original_when: String::new(),
                replacement: Some((chord("mod+p"), when.to_owned())),
                platform,
            },
        )
    };
    assert!(change(" inputFocus ").is_err());
    let rows = parse_keybindings_jsonc(&change("editorTextFocus").unwrap()).unwrap();
    assert_eq!(rows[0].key, "ctrl+p");
    assert_eq!(rows[0].when.as_deref(), Some("editorTextFocus"));
    assert_eq!(rows[1..], parse_keybindings_jsonc(doc).unwrap()[1..]);
}

#[test]
fn edit_lower_layer_keeps_user_and_adds_only_missing_rules() {
    let doc = r#"[
  // preserve the user rule
  {"key":"mod+k mod+s","command":"example","when":"editorTextFocus"},
  {"key":"cmd+k cmd+s","command":"-example","when":"terminalFocus"},
]"#;
    for source in [KeybindingSource::System, KeybindingSource::Extension] {
        let change = |text: &str| {
            edit(
                text,
                source,
                " editorTextFocus ",
                Some(("cmd+k cmd+s", "inputFocus")),
            )
            .unwrap()
        };
        let result = change(doc);
        assert!(result.contains("// preserve the user rule"));
        let rows = parse_keybindings_jsonc(&result).unwrap();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[..2], parse_keybindings_jsonc(doc).unwrap());
        assert_eq!(rows[2].command, "example");
        assert_eq!(rows[2].when.as_deref(), Some("inputFocus"));
        assert_eq!(rows[3].command, "-example");
        assert_eq!(rows[3].when.as_deref(), Some("editorTextFocus"));
        assert_eq!(change(&result), result);
        let alias = result.replace("cmd+k cmd+s", "Command+K MOD+S");
        assert_eq!(
            edit(&alias, source, "editorTextFocus", None).unwrap(),
            alias
        );
        let removed = edit(doc, source, "", None).unwrap();
        let rows = parse_keybindings_jsonc(&removed).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].command, "-example");
        assert_eq!(rows[2].when, None);
    }
}
