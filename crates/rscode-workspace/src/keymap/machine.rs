//! Stateful 3-layer VS Code keymap (`System -> Extension -> User`) and two-key chord dispatcher.

use std::collections::HashMap;

use crate::commands::{CommandId, CommandRegistry};

use super::jsonc::{KeybindingOverride, parse_keybindings_jsonc};
use super::types::{
    ChordOutcome, ExtensionKeybindingSpec, KeyChord, KeyStroke, KeyToken, KeybindingRule,
    KeybindingSource, KeymapError, Platform,
};
use super::when::{WhenContext, WhenExpr};

/// Stateful VS Code keymap and two-key chord dispatcher.
#[derive(Clone, Debug)]
pub struct KeychordMachine {
    platform: Platform,
    rules: Vec<KeybindingRule>,
    removed_defaults: Vec<CommandId>,
    catalog_overrides: HashMap<CommandId, Vec<(KeyChord, KeybindingOverride)>>,
    pending_prefix: Option<KeyStroke>,
}

impl KeychordMachine {
    /// Builds the canonical VS Code default keymap for `platform` (zero JetBrains bindings).
    #[must_use]
    pub fn vscode_defaults(platform: Platform) -> Self {
        let mut machine = Self {
            platform,
            rules: Vec::new(),
            removed_defaults: Vec::new(),
            catalog_overrides: HashMap::new(),
            pending_prefix: None,
        };
        let defaults: &[(&str, CommandId, &str)] = &[
            // Workbench & Navigation
            // Reverse lookup must prefer the primary binding over F1 (commandsQuickAccess.ts).
            ("f1", CommandId::SHOW_COMMANDS, ""),
            ("mod+shift+p", CommandId::SHOW_COMMANDS, ""),
            ("mod+p", CommandId::QUICK_OPEN, ""),
            ("mod+b", CommandId::TOGGLE_SIDEBAR, ""),
            ("mod+alt+b", CommandId::TOGGLE_AUXILIARY_BAR, ""),
            ("mod+j", CommandId::TOGGLE_PANEL, ""),
            ("ctrl+`", CommandId::TOGGLE_TERMINAL, ""),
            ("mod+shift+e", CommandId::VIEW_EXPLORER, ""),
            ("mod+shift+f", CommandId::VIEW_SEARCH, ""),
            ("mod+shift+h", CommandId::REPLACE_IN_FILES, ""),
            ("ctrl+shift+`", CommandId::TERMINAL_NEW, ""),
            ("ctrl+shift+5", CommandId::TERMINAL_SPLIT, "terminalFocus"),
            ("ctrl+shift+g", CommandId::VIEW_SCM, ""),
            ("mod+shift+x", CommandId::VIEW_EXTENSIONS, ""),
            ("mod+shift+d", CommandId::VIEW_DEBUG, ""),
            ("f5", CommandId::DEBUG_START_CONTINUE, ""),
            ("f10", CommandId::DEBUG_STEP_OVER, "inDebugMode"),
            ("f11", CommandId::DEBUG_STEP_INTO, "inDebugMode"),
            ("shift+f11", CommandId::DEBUG_STEP_OUT, "inDebugMode"),
            ("shift+f5", CommandId::DEBUG_STOP, "inDebugMode"),
            ("f9", CommandId::TOGGLE_BREAKPOINT, "editorTextFocus"),
            ("mod+shift+v", CommandId::PREVIEW_MARKDOWN, ""),
            ("mod+\\", CommandId::SPLIT_EDITOR, ""),
            ("mod+w", CommandId::CLOSE_ACTIVE_EDITOR, "!terminalFocus || terminalEditorFocus"),
            ("ctrl+g", CommandId::GOTO_LINE, ""),
            ("mod+,", CommandId::OPEN_SETTINGS, ""),
            ("mod+s", CommandId::SAVE, ""),
            ("mod+f", CommandId::FIND_IN_FILE, "editorTextFocus"),
            // Editor muscle-memory differentiators (strictly VS Code, never JetBrains!)
            ("mod+z", CommandId::UNDO, "editorTextFocus"),
            ("ctrl+y", CommandId::REDO, "editorTextFocus"),
            ("mod+shift+z", CommandId::REDO, "editorTextFocus"),
            ("mod+a", CommandId::SELECT_ALL, "editorTextFocus"),
            ("mod+h", CommandId::REPLACE_IN_FILE, "editorTextFocus"),
            (
                "f3",
                CommandId::FIND_NEXT,
                "editorTextFocus || findWidgetVisible",
            ),
            (
                "shift+f3",
                CommandId::FIND_PREV,
                "editorTextFocus || findWidgetVisible",
            ),
            ("mod+d", CommandId::ADD_NEXT_FIND_MATCH, "editorTextFocus"),
            ("alt+up", CommandId::MOVE_LINES_UP, "editorTextFocus"),
            ("alt+down", CommandId::MOVE_LINES_DOWN, "editorTextFocus"),
            ("mod+/", CommandId::COMMENT_LINE, "editorTextFocus"),
            ("f12", CommandId::REVEAL_DEFINITION, "editorTextFocus"),
            ("shift+f12", CommandId::FIND_REFERENCES, "editorTextFocus"),
            ("f2", CommandId::RENAME_SYMBOL, "editorTextFocus"),
            ("ctrl+space", CommandId::TRIGGER_SUGGEST, "editorTextFocus"),
            ("shift+alt+f", CommandId::FORMAT_DOCUMENT, "editorTextFocus"),
            ("mod+.", CommandId::QUICK_FIX, "editorTextFocus"),
            ("mod+t", CommandId::GOTO_WORKSPACE_SYMBOL, ""),
            ("mod+shift+b", CommandId::RUN_BUILD_TASK, ""),
            ("mod+shift+m", CommandId::VIEW_PROBLEMS, ""),
            ("f7", CommandId::DIFF_NEXT_CHANGE, "inDiffEditor"),
            ("shift+f7", CommandId::DIFF_PREV_CHANGE, "inDiffEditor"),
            (
                "mod+enter",
                CommandId::GIT_COMMIT,
                "!editorTextFocus && !terminalFocus && !inQuickOpen",
            ),
            // Two-step chords (`Cmd/Ctrl+K ...`)
            ("mod+k mod+s", CommandId::OPEN_GLOBAL_KEYBINDINGS, ""),
            ("mod+k mod+t", CommandId::SELECT_THEME, ""),
            ("mod+k z", CommandId::TOGGLE_ZEN_MODE, ""),
            ("mod+k v", CommandId::PREVIEW_MARKDOWN_SIDE, ""),
            ("mod+k w", CommandId::CLOSE_EDITOR_GROUP, ""),
            ("mod+k mod+w", CommandId::CLOSE_ALL_EDITORS, ""),
            ("mod+k mod+shift+w", CommandId::CLOSE_ALL_GROUPS, ""),
            ("mod+k u", CommandId::CLOSE_SAVED_EDITORS, ""),
            // explorerViewlet.ts registers this focus command even while the pane is hidden.
            ("mod+k e", CommandId("workbench.files.action.focusOpenEditorsView"), ""),
            ("mod+k enter", CommandId::KEEP_EDITOR, ""),
            ("mod+k shift+enter", CommandId::PIN_EDITOR, "!activeEditorIsPinned"),
            ("mod+k shift+enter", CommandId::UNPIN_EDITOR, "activeEditorIsPinned"),
            ("mod+k mod+i", CommandId::SHOW_HOVER, "editorTextFocus"),
        ];

        for &(chord_str, command, when_str) in defaults {
            machine.push_system_rule(chord_str, command, when_str);
        }

        // output.contribution.ts reserves Ctrl+Shift+U for Linux input methods.
        let output = if platform == Platform::WindowsLinux && cfg!(target_os = "linux") {
            "ctrl+k ctrl+h"
        } else {
            "mod+shift+u"
        };
        machine.push_system_rule(output, CommandId::TOGGLE_OUTPUT, "");

        // macOS-specific bindings that would collide with Ctrl+G (GOTO_LINE) on Windows/Linux.
        if platform == Platform::MacOs {
            let macos_extras: &[(&str, CommandId, &str)] = &[
                ("f6", CommandId("workbench.action.focusNextPart"), ""),
                ("shift+f6", CommandId("workbench.action.focusPreviousPart"), ""),
                ("mod+alt+f", CommandId::REPLACE_IN_FILE, "editorTextFocus"),
                (
                    "cmd+g",
                    CommandId::FIND_NEXT,
                    "editorTextFocus || findWidgetVisible",
                ),
                (
                    "cmd+shift+g",
                    CommandId::FIND_PREV,
                    "editorTextFocus || findWidgetVisible",
                ),
                ("ctrl+-", CommandId::NAVIGATE_BACK, ""),
                ("ctrl+shift+-", CommandId::NAVIGATE_FORWARD, ""),
                ("cmd+\\", CommandId::TERMINAL_SPLIT, "terminalFocus"),
            ];
            for &(chord_str, command, when_str) in macos_extras {
                machine.push_system_rule(chord_str, command, when_str);
            }
        } else {
            let winlinux_extras: &[(&str, CommandId, &str)] = &[
                ("alt+left", CommandId::NAVIGATE_BACK, ""),
                ("alt+right", CommandId::NAVIGATE_FORWARD, ""),
            ];
            for &(chord_str, command, when_str) in winlinux_extras {
                machine.push_system_rule(chord_str, command, when_str);
            }
        }
        machine
    }

    fn push_system_rule(&mut self, chord_str: &str, command: CommandId, when_str: &str) {
        let chord = KeyChord::parse_for_platform(chord_str, self.platform)
            .expect("built-in VS Code default chord must parse");
        let when = WhenExpr::parse(when_str).expect("built-in when clause must parse");
        self.rules.push(KeybindingRule {
            chord,
            command,
            when,
            raw_when: when_str.to_owned(),
            source: KeybindingSource::System,
            extension_id: None,
        });
    }

    /// Rebuilds the complete 3-layer keymap strictly in precedence order:
    /// `System defaults -> .vsix contributes.keybindings -> User keybindings.json`.
    ///
    /// Invalid or unrecognized extension/user entries are skipped gracefully and summarized in the
    /// returned warning string so broken third-party rules never disable built-in navigation.
    #[must_use]
    pub fn rebuild_layered(
        platform: Platform,
        ext_keybindings: &[ExtensionKeybindingSpec],
        user_jsonc: Option<&str>,
        registry: &CommandRegistry,
    ) -> (Self, Option<String>) {
        Self::rebuild_with_catalog(platform, ext_keybindings, user_jsonc, registry, |_| None)
    }

    /// Keep recognized, unregistered commands editable without dispatching their shortcuts.
    #[must_use]
    pub fn rebuild_with_catalog(
        platform: Platform,
        ext_keybindings: &[ExtensionKeybindingSpec],
        user_jsonc: Option<&str>,
        registry: &CommandRegistry,
        catalog_id: impl Fn(&str) -> Option<CommandId>,
    ) -> (Self, Option<String>) {
        let mut machine = Self::vscode_defaults(platform);
        let mut warnings = Vec::new();

        // Layer 2: Extension contributions (`.vsix contributes.keybindings`).
        for spec in ext_keybindings {
            let key_raw = spec.key_for_platform(platform);
            let Ok(chord) = KeyChord::parse_for_platform(key_raw, platform) else {
                continue;
            };
            if let Some(removed_raw) = spec.command.strip_prefix('-') {
                if let Some(target_cmd) = registry.resolve_id(removed_raw) {
                    machine.unbind(target_cmd, chord, spec.when.as_deref().unwrap_or(""));
                }
                continue;
            }
            let Some(cmd) = registry.resolve_id(&spec.command) else {
                continue;
            };
            let raw_when = spec.when.as_deref().unwrap_or("").trim();
            let when = match WhenExpr::parse(raw_when) {
                Ok(w) => w,
                Err(_) => continue,
            };
            machine.rules.push(KeybindingRule {
                chord,
                command: cmd,
                when,
                raw_when: raw_when.to_owned(),
                source: KeybindingSource::Extension,
                extension_id: Some(spec.extension_id.clone()),
            });
        }

        // Layer 3: User `keybindings.json` (`"-command"` unbinding + later-rule precedence).
        if let Some(raw_doc) = user_jsonc
            && !raw_doc.trim().is_empty()
        {
            match parse_keybindings_jsonc(raw_doc) {
                Ok(entries) => {
                    for entry in entries {
                        let chord = match KeyChord::parse_for_platform(&entry.key, platform) {
                            Ok(c) => c,
                            Err(err) => {
                                warnings.push(err.to_string());
                                continue;
                            }
                        };
                        let removed = entry.command.strip_prefix('-');
                        let id = removed.unwrap_or(&entry.command);
                        let Some(cmd) = registry.resolve_id(id) else {
                            if let Some(command) = catalog_id(id) {
                                machine.catalog_overrides.entry(command).or_default().push((chord, entry));
                            } else {
                                warnings.push(format!("unknown command: {id}"));
                            }
                            continue;
                        };
                        let raw_when = entry.when.as_deref().unwrap_or("").trim();
                        if removed.is_some() {
                            machine.unbind(cmd, chord, raw_when);
                        } else {
                            let when = match WhenExpr::parse(raw_when) {
                                Ok(w) => w,
                                Err(err) => {
                                    warnings.push(err.to_string());
                                    continue;
                                }
                            };
                            machine.rules.push(KeybindingRule {
                                chord,
                                command: cmd,
                                when,
                                raw_when: raw_when.to_owned(),
                                source: KeybindingSource::User,
                                extension_id: None,
                            });
                        }
                    }
                }
                Err(err) => warnings.push(err.to_string()),
            }
        }

        let warning = (!warnings.is_empty()).then(|| warnings.join("; "));
        (machine, warning)
    }

    /// User rows and removals for a command present only in the shortcuts catalog.
    #[must_use]
    pub fn catalog_overrides(&self, command: CommandId) -> &[(KeyChord, KeybindingOverride)] {
        self.catalog_overrides.get(&command).map_or(&[], Vec::as_slice)
    }

    fn unbind(&mut self, command: CommandId, chord: KeyChord, when: &str) {
        let mut suppressed = false;
        self.rules.retain(|rule| {
            let remove = rule.source != KeybindingSource::User
                && rule.command == command
                && rule.chord == chord
                && WhenExpr::removal_matches(&rule.raw_when, when);
            suppressed |= remove;
            !remove
        });
        if suppressed && !self.removed_defaults.contains(&command) {
            self.removed_defaults.push(command);
        }
    }

    /// Unbound commands with a removed default can still be reset in Keyboard Shortcuts.
    #[must_use]
    pub fn has_removed_default(&self, command: CommandId) -> bool {
        self.removed_defaults.contains(&command)
            || self.catalog_overrides(command).iter().any(|(_, r)| r.command.starts_with('-'))
    }

    /// Returns the target platform convention of this keymap.
    #[must_use]
    pub const fn platform(&self) -> Platform {
        self.platform
    }

    /// Returns the currently pending first chord stroke, if awaiting a second key.
    #[must_use]
    pub const fn pending_prefix(&self) -> Option<KeyStroke> {
        self.pending_prefix
    }

    /// Resets any pending two-key chord state.
    pub fn clear_pending(&mut self) {
        self.pending_prefix = None;
    }

    /// Returns all active rules in precedence order (later rules override earlier rules).
    #[must_use]
    pub fn rules(&self) -> &[KeybindingRule] {
        &self.rules
    }

    /// Returns the highest-precedence rule bound to `command`.
    #[must_use]
    pub fn rule_for(&self, command: CommandId) -> Option<&KeybindingRule> {
        self.rules.iter().rev().find(|r| r.command == command)
    }

    /// Returns the highest-precedence shortcut display text bound to `command`.
    #[must_use]
    pub fn display_binding_for(&self, command: CommandId) -> Option<String> {
        self.rule_for(command).map(|r| r.chord.display_vscode())
    }

    /// Returns the highest-precedence [`KeyChord`] bound to `command` whose `when` clause matches
    /// `when_ctx`.
    #[must_use]
    pub fn chord_for(&self, command: CommandId, when_ctx: WhenContext) -> Option<KeyChord> {
        self.rules
            .iter()
            .rev()
            .find(|r| r.command == command && r.when.matches(when_ctx))
            .map(|r| r.chord)
    }

    /// Returns the highest-precedence shortcut display label bound to `command` under `when_ctx`
    /// (falling back to the latest global rule when no context-specific rule matches).
    #[must_use]
    pub fn shortcut_label_for(
        &self,
        command: CommandId,
        when_ctx: WhenContext,
        platform: Platform,
    ) -> Option<String> {
        let chord = self
            .chord_for(command, when_ctx)
            .or_else(|| self.rule_for(command).map(|r| r.chord))?;
        Some(chord.display_for_platform(platform))
    }

    /// Returns all active rules whose chord equals `chord` and whose `when` clause overlaps `when`,
    /// excluding `exclude_command` when provided.
    #[must_use]
    pub fn find_conflicts(
        &self,
        chord: KeyChord,
        when: &WhenExpr,
        exclude_command: Option<CommandId>,
    ) -> Vec<KeybindingRule> {
        self.rules
            .iter()
            .rev()
            .filter(|r| {
                r.chord == chord
                    && exclude_command.is_none_or(|ex| r.command != ex)
                    && r.when.may_overlap(when)
            })
            .cloned()
            .collect()
    }

    /// Returns every distinct `KeyStroke` that can start or complete a rule in this keymap.
    #[must_use]
    pub fn candidate_strokes(&self) -> Vec<KeyStroke> {
        let mut out = Vec::new();
        for rule in &self.rules {
            match rule.chord {
                KeyChord::Single(s) => {
                    if !out.contains(&s) {
                        out.push(s);
                    }
                }
                KeyChord::TwoStep(a, b) => {
                    if !out.contains(&a) {
                        out.push(a);
                    }
                    if !out.contains(&b) {
                        out.push(b);
                    }
                }
            }
        }
        out
    }

    /// Applies user overrides from a VS Code-compatible `keybindings.json` (JSONC) document.
    ///
    /// Negative commands remove only matching default rules. User rules keep their precedence.
    pub fn apply_keybindings_jsonc(
        &mut self,
        jsonc: &str,
        registry: &CommandRegistry,
    ) -> Result<(), KeymapError> {
        let entries = parse_keybindings_jsonc(jsonc)?;
        for entry in entries {
            let chord = KeyChord::parse_for_platform(&entry.key, self.platform)?;
            if let Some(removed_raw) = entry.command.strip_prefix('-') {
                let target_cmd = registry
                    .resolve_id(removed_raw)
                    .ok_or_else(|| KeymapError::UnknownCommand(removed_raw.to_owned()))?;
                self.unbind(target_cmd, chord, entry.when.as_deref().unwrap_or(""));
            } else {
                let cmd = registry
                    .resolve_id(&entry.command)
                    .ok_or(KeymapError::UnknownCommand(entry.command))?;
                let raw_when = entry.when.as_deref().unwrap_or("").trim();
                let when = WhenExpr::parse(raw_when)?;
                self.rules.push(KeybindingRule {
                    chord,
                    command: cmd,
                    when,
                    raw_when: raw_when.to_owned(),
                    source: KeybindingSource::User,
                    extension_id: None,
                });
            }
        }
        Ok(())
    }

    /// Feeds a single key stroke under active `ctx`, advancing two-key chord state if applicable.
    pub fn dispatch(&mut self, stroke: KeyStroke, ctx: WhenContext) -> ChordOutcome {
        if let Some(prefix) = self.pending_prefix.take() {
            if stroke.mods.is_empty() && stroke.key == KeyToken::Escape {
                return ChordOutcome::CanceledPending;
            }
            if let Some(rule) = self.rules.iter().rev().find(|rule| {
                rule.chord == KeyChord::TwoStep(prefix, stroke) && rule.when.matches(ctx)
            }) {
                return ChordOutcome::Matched(rule.command);
            }
            return ChordOutcome::Unmatched;
        }

        for rule in self.rules.iter().rev() {
            if !rule.when.matches(ctx) {
                continue;
            }
            match rule.chord {
                KeyChord::Single(s) if s == stroke => {
                    return ChordOutcome::Matched(rule.command);
                }
                KeyChord::TwoStep(first, _) if first == stroke => {
                    self.pending_prefix = Some(stroke);
                    return ChordOutcome::PendingSecondKey {
                        prefix_display: stroke.display_vscode(),
                    };
                }
                _ => {}
            }
        }

        ChordOutcome::Unmatched
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditional_removal_filters_matching_defaults_only_in_both_loading_paths() {
        let registry = CommandRegistry::with_vscode_defaults();
        let binding = |when: &str| ExtensionKeybindingSpec {
            extension_id: "example.test".into(),
            command: CommandId::TOGGLE_PANEL.0.into(),
            key: "cmd+j".into(),
            mac: None, linux: None, win: None,
            when: Some(when.into()),
        };
        let extensions = [binding("editorTextFocus && !inQuickOpen"), binding("inQuickOpen")];
        let user = r#"[
            {"key":"cmd+j","command":"workbench.action.togglePanel","when":"editorTextFocus"},
            {"key":"cmd+j","command":"-workbench.action.togglePanel","when":"editorTextFocus"}
        ]"#;
        for direct in [true, false] {
            let (mut map, warning) = KeychordMachine::rebuild_layered(
                Platform::MacOs, &extensions, (!direct).then_some(user), &registry,
            );
            assert!(warning.is_none());
            if direct {
                map.apply_keybindings_jsonc(user, &registry).unwrap();
            }
            let remaining: Vec<_> = map.rules().iter()
                .filter(|r| r.command == CommandId::TOGGLE_PANEL)
                .map(|r| (r.source, r.raw_when.as_str())).collect();
            assert_eq!(remaining, [
                (KeybindingSource::System, ""),
                (KeybindingSource::Extension, "inQuickOpen"),
                (KeybindingSource::User, "editorTextFocus"),
            ]);
            assert!(map.has_removed_default(CommandId::TOGGLE_PANEL));
        }
    }

    #[test]
    fn negative_rule_without_a_condition_keeps_user_bindings_and_unknowns_do_not_widen() {
        let registry = CommandRegistry::with_vscode_defaults();
        let mut map = KeychordMachine::vscode_defaults(Platform::MacOs);
        map.apply_keybindings_jsonc(r#"[
            {"key":"cmd+j","command":"workbench.action.togglePanel","when":"editorTextFocus"},
            {"key":"cmd+j","command":"-workbench.action.togglePanel"}
        ]"#, &registry).unwrap();
        let key = KeyStroke::parse_for_platform("cmd+j", Platform::MacOs).unwrap();
        assert_eq!(map.dispatch(key, WhenContext::empty()), ChordOutcome::Unmatched);
        assert_eq!(map.dispatch(key, WhenContext::EDITOR_FOCUS), ChordOutcome::Matched(CommandId::TOGGLE_PANEL));
        assert!(!WhenExpr::removal_matches("", "unsupported.condition"));
        assert!(!WhenExpr::removal_matches("foo == 2", "foo == 1"));
        assert!(WhenExpr::removal_matches("foo == 1", "foo == 1"));
    }
}
