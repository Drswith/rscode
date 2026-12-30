//! Canonical VS Code keymap, `when`-context evaluator, two-key chord state machine,
//! lossless JSONC CST `keybindings.json` mutator, and off-thread hot-reload watcher.

pub mod jsonc;
mod machine;
mod types;
pub mod watcher;
mod when;

pub use jsonc::{
    KeybindingMutation, KeybindingOverride, default_user_keybindings_path,
    mutate_keybindings_jsonc, parse_keybindings_jsonc, read_vscode_user_keybindings,
    vscode_user_keybindings_path,
};
pub use machine::KeychordMachine;
pub use types::{
    ChordOutcome, ExtensionKeybindingSpec, KeyChord, KeyMods, KeyStroke, KeyToken, KeybindingRule,
    KeybindingSource, KeymapError, Platform,
};
pub use watcher::{KeybindingsWatchEvent, KeybindingsWatcher};
pub use when::{WhenContext, WhenExpr};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{CommandId, CommandRegistry};

    fn assert_all_16_core_vscode_shortcuts(platform: Platform, primary: &str) {
        let mut km = KeychordMachine::vscode_defaults(platform);
        let editor_ctx = WhenContext::EDITOR_FOCUS | WhenContext::SIDEBAR_VISIBLE;

        let cases: &[(&str, CommandId)] = &[
            (&format!("{primary}+shift+p"), CommandId::SHOW_COMMANDS),
            ("f1", CommandId::SHOW_COMMANDS),
            (&format!("{primary}+p"), CommandId::QUICK_OPEN),
            (&format!("{primary}+b"), CommandId::TOGGLE_SIDEBAR),
            (&format!("{primary}+j"), CommandId::TOGGLE_PANEL),
            ("ctrl+`", CommandId::TOGGLE_TERMINAL),
            (&format!("{primary}+shift+e"), CommandId::VIEW_EXPLORER),
            (&format!("{primary}+shift+f"), CommandId::VIEW_SEARCH),
            ("ctrl+shift+g", CommandId::VIEW_SCM),
            (&format!("{primary}+shift+x"), CommandId::VIEW_EXTENSIONS),
            (&format!("{primary}+\\"), CommandId::SPLIT_EDITOR),
            (&format!("{primary}+w"), CommandId::CLOSE_ACTIVE_EDITOR),
            (&format!("{primary}+d"), CommandId::ADD_NEXT_FIND_MATCH),
            ("alt+up", CommandId::MOVE_LINES_UP),
            ("alt+down", CommandId::MOVE_LINES_DOWN),
            (&format!("{primary}+/"), CommandId::COMMENT_LINE),
            ("ctrl+g", CommandId::GOTO_LINE),
            (&format!("{primary}+,"), CommandId::OPEN_SETTINGS),
            (&format!("{primary}+s"), CommandId::SAVE),
        ];

        assert_eq!(
            km.chord_for(CommandId::SHOW_COMMANDS, editor_ctx),
            Some(KeyChord::parse_for_platform(&format!("{primary}+shift+p"), platform).unwrap())
        );
        for &(stroke_str, expected_cmd) in cases {
            let stroke = KeyStroke::parse_for_platform(stroke_str, platform).unwrap();
            assert_eq!(
                km.dispatch(stroke, editor_ctx),
                ChordOutcome::Matched(expected_cmd),
                "platform {platform:?} failed on {stroke_str}"
            );
        }

        let k_prefix = KeyStroke::parse_for_platform(&format!("{primary}+k"), platform).unwrap();
        let z_key = KeyStroke::parse_for_platform("z", platform).unwrap();
        assert!(matches!(
            km.dispatch(k_prefix, editor_ctx),
            ChordOutcome::PendingSecondKey { .. }
        ));
        assert_eq!(
            km.dispatch(z_key, editor_ctx),
            ChordOutcome::Matched(CommandId::TOGGLE_ZEN_MODE)
        );

        let t_second = KeyStroke::parse_for_platform(&format!("{primary}+t"), platform).unwrap();
        assert!(matches!(
            km.dispatch(k_prefix, editor_ctx),
            ChordOutcome::PendingSecondKey { .. }
        ));
        assert_eq!(
            km.dispatch(t_second, editor_ctx),
            ChordOutcome::Matched(CommandId::SELECT_THEME)
        );

        let esc = KeyStroke::parse_for_platform("escape", platform).unwrap();
        assert!(matches!(
            km.dispatch(k_prefix, editor_ctx),
            ChordOutcome::PendingSecondKey { .. }
        ));
        assert_eq!(km.dispatch(esc, editor_ctx), ChordOutcome::CanceledPending);
        assert_eq!(km.pending_prefix(), None);
    }

    #[test]
    fn verifies_all_16_core_shortcuts_on_macos_and_windows_linux() {
        assert_all_16_core_vscode_shortcuts(Platform::MacOs, "cmd");
        assert_all_16_core_vscode_shortcuts(Platform::WindowsLinux, "ctrl");
    }

    #[test]
    fn editor_pin_chord_respects_sticky_state_and_user_removal() {
        let reg = CommandRegistry::with_vscode_defaults();
        let mut km = KeychordMachine::vscode_defaults(Platform::MacOs);
        let prefix = KeyStroke::parse_for_platform("cmd+k", Platform::MacOs).unwrap();
        let enter = KeyStroke::parse_for_platform("enter", Platform::MacOs).unwrap();
        let shift_enter = KeyStroke::parse_for_platform("shift+enter", Platform::MacOs).unwrap();
        let chord = |km: &mut KeychordMachine, ctx, key| {
            assert!(matches!(km.dispatch(prefix, ctx), ChordOutcome::PendingSecondKey { .. }));
            km.dispatch(key, ctx)
        };
        let normal = WhenContext::empty();
        let pinned = WhenContext::ACTIVE_EDITOR_IS_PINNED;
        assert_eq!(chord(&mut km, normal, enter), ChordOutcome::Matched(CommandId::KEEP_EDITOR));
        assert_eq!(chord(&mut km, normal, shift_enter), ChordOutcome::Matched(CommandId::PIN_EDITOR));
        assert_eq!(chord(&mut km, pinned, shift_enter), ChordOutcome::Matched(CommandId::UNPIN_EDITOR));

        let user = r#"[
            { "key": "cmd+k shift+enter", "command": "-workbench.action.pinEditor" },
            { "key": "cmd+k enter", "command": "workbench.action.pinEditor" }
        ]"#;
        km.apply_keybindings_jsonc(user, &reg).unwrap();
        assert_eq!(chord(&mut km, normal, shift_enter), ChordOutcome::Unmatched);
        assert_eq!(chord(&mut km, pinned, shift_enter), ChordOutcome::Matched(CommandId::UNPIN_EDITOR));
        assert_eq!(chord(&mut km, normal, enter), ChordOutcome::Matched(CommandId::PIN_EDITOR));
    }

    #[test]
    fn rejects_jetbrains_conflicting_defaults() {
        let reg = CommandRegistry::with_vscode_defaults();
        assert_eq!(reg.resolve_id("editor.action.copyLinesDownAction"), None);
        assert_eq!(reg.resolve_id("editor.action.smartSelect.expand"), None);

        for (platform, primary) in [
            (Platform::MacOs, "cmd"),
            (Platform::WindowsLinux, "ctrl"),
        ] {
            let mut km = KeychordMachine::vscode_defaults(platform);
            let ctx = WhenContext::EDITOR_FOCUS;

            let mod_d = KeyStroke::parse_for_platform(&format!("{primary}+d"), platform).unwrap();
            assert_eq!(
                km.dispatch(mod_d, ctx),
                ChordOutcome::Matched(CommandId::ADD_NEXT_FIND_MATCH)
            );

            let mod_w = KeyStroke::parse_for_platform(&format!("{primary}+w"), platform).unwrap();
            assert_eq!(
                km.dispatch(mod_w, ctx),
                ChordOutcome::Matched(CommandId::CLOSE_ACTIVE_EDITOR)
            );
            assert_eq!(
                km.dispatch(mod_w, WhenContext::TERMINAL_FOCUS),
                ChordOutcome::Unmatched
            );
            assert_eq!(
                km.dispatch(mod_w, WhenContext::TERMINAL_FOCUS | WhenContext::TERMINAL_EDITOR_FOCUS),
                ChordOutcome::Matched(CommandId::CLOSE_ACTIVE_EDITOR)
            );

            let mod_shift_a =
                KeyStroke::parse_for_platform(&format!("{primary}+shift+a"), platform).unwrap();
            assert_eq!(km.dispatch(mod_shift_a, ctx), ChordOutcome::Unmatched);
        }
    }

    #[test]
    fn supports_vscode_keybindings_jsonc_overrides_and_unbinding() {
        let reg = CommandRegistry::with_vscode_defaults();
        let mut km = KeychordMachine::vscode_defaults(Platform::MacOs);
        let user_jsonc = r#"[
            // Unbind default Cmd+B sidebar toggle and Cmd+Shift+B build task
            {
                "key": "cmd+b",
                "command": "-workbench.action.toggleSidebarVisibility",
            },
            {
                "key": "cmd+shift+b",
                "command": "-workbench.action.tasks.build",
            },
            /* Rebind sidebar toggle to Cmd+Shift+B when editor has focus */
            {
                "key": "cmd+shift+b",
                "command": "workbench.action.toggleSidebarVisibility",
                "when": "editorTextFocus && !inQuickOpen",
            },
        ]"#;
        km.apply_keybindings_jsonc(user_jsonc, &reg).unwrap();

        let cmd_b = KeyStroke::parse_for_platform("cmd+b", Platform::MacOs).unwrap();
        let cmd_shift_b = KeyStroke::parse_for_platform("cmd+shift+b", Platform::MacOs).unwrap();

        assert_eq!(
            km.dispatch(cmd_b, WhenContext::EDITOR_FOCUS),
            ChordOutcome::Unmatched
        );
        assert_eq!(
            km.dispatch(
                cmd_shift_b,
                WhenContext::EDITOR_FOCUS | WhenContext::QUICK_INPUT_OPEN
            ),
            ChordOutcome::Unmatched
        );
        assert_eq!(
            km.dispatch(cmd_shift_b, WhenContext::EDITOR_FOCUS),
            ChordOutcome::Matched(CommandId::TOGGLE_SIDEBAR)
        );
    }

    #[test]
    fn lossless_cst_mutation_preserves_comments_and_formatting() {
        let initial = "[\n  // Keep this leading comment verbatim\n  {\n    \"key\": \"cmd+b\", /* inline note */\n    \"command\": \"workbench.action.toggleSidebarVisibility\",\n  },\n]\n";
        let after_unbind = mutate_keybindings_jsonc(
            initial,
            &KeybindingMutation::Unbind {
                key: "cmd+w".to_owned(),
                command: "workbench.action.closeActiveEditor".to_owned(),
                when: None,
                unbind_lower_layer: true,
            },
        )
        .unwrap();
        assert!(after_unbind.contains("// Keep this leading comment verbatim"));
        assert!(after_unbind.contains("/* inline note */"));
        assert!(after_unbind.contains("-workbench.action.closeActiveEditor"));

        let parsed = parse_keybindings_jsonc(&after_unbind).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1].command, "-workbench.action.closeActiveEditor");
    }

    #[test]
    fn three_layer_stack_evaluates_system_extension_user_in_order() {
        let reg = CommandRegistry::with_vscode_defaults();
        let ext = ExtensionKeybindingSpec {
            extension_id: "acme.demo".to_owned(),
            command: "workbench.action.togglePanel".to_owned(),
            key: "alt+p".to_owned(),
            mac: None,
            linux: None,
            win: None,
            when: None,
        };
        let user = r#"[
            { "key": "alt+p", "command": "-workbench.action.togglePanel" },
            { "key": "cmd+alt+j", "command": "workbench.action.togglePanel" }
        ]"#;
        let (km, warn) =
            KeychordMachine::rebuild_layered(Platform::MacOs, &[ext], Some(user), &reg);
        assert!(warn.is_none());
        let rule = km.rule_for(CommandId::TOGGLE_PANEL).unwrap();
        assert_eq!(rule.source, KeybindingSource::User);
        assert_eq!(
            rule.chord,
            KeyChord::parse_for_platform("cmd+alt+j", Platform::MacOs).unwrap()
        );
    }

    #[test]
    fn when_expr_overlap_detects_conflicts_and_disjoint_guards() {
        let a = WhenExpr::parse("editorTextFocus").unwrap();
        let b = WhenExpr::parse("editorTextFocus && !inQuickOpen").unwrap();
        let c = WhenExpr::parse("!editorTextFocus").unwrap();
        assert!(a.may_overlap(&b));
        assert!(!a.may_overlap(&c));
        assert!(WhenExpr::Always.may_overlap(&c));

        for name in [
            "editorHasSelection",
            "editorReadonly",
            "searchViewletVisible",
            "auxiliaryBarVisible",
            "terminalProcessSupported",
            "inSettingsEditor",
            "inKeybindingsEditor",
        ] {
            assert!(WhenContext::from_ident(name).is_some(), "missing {name}");
        }
    }

    #[test]
    fn verifies_m14_and_existing_command_ids_registered() {
        let reg = CommandRegistry::with_vscode_defaults();
        for raw in [
            "workbench.action.openGlobalKeybindings",
            "workbench.action.openGlobalKeybindingsFile",
            "workbench.action.importVsCodeKeybindings",
            "workbench.action.navigateBack",
            "workbench.action.navigateForward",
        ] {
            assert!(reg.resolve_id(raw).is_some(), "missing command: {raw}");
        }
        assert_eq!(CommandId::OPEN_KEYBINDINGS, CommandId::OPEN_GLOBAL_KEYBINDINGS);
    }

    #[test]
    fn keybindings_watcher_reloads_and_drops_cleanly() {
        let dir = std::env::temp_dir().join(format!(
            "rscode-kb-watch-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("keybindings.json");
        std::fs::write(&path, "[]\n").unwrap();

        let watcher = KeybindingsWatcher::spawn(path.clone(), Box::new(|| {}));
        watcher.trigger_reload();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut saw = None;
        while std::time::Instant::now() < deadline {
            if let Some(evt) = watcher.poll() {
                saw = Some(evt);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(saw, Some(KeybindingsWatchEvent::Reloaded(Some("[]\n".to_owned()))));
        drop(watcher);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
