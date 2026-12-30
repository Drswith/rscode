//! Table-only shortcuts from preferences.contribution.ts:1093–1127,1202.
use cpui::{Key, Ui};
use rscode_workspace::{
    CommandId, KeyChord, KeyMods, KeyStroke, KeyToken, KeybindingMutation, KeybindingSource,
    KeychordMachine, Platform, WhenContext,
};

use super::{KeybindingRow, KeybindingsEditorAction as Action, KeybindingsEditorState};
use crate::{WorkbenchApp, focus_zone, to_cpui_shortcut};

/// Stable identity of the original binding during an edit, independent of the visible row index.
#[derive(Debug, Eq, Hash, PartialEq)]
pub(super) struct RowTarget {
    command: CommandId,
    chord: KeyChord,
    source: KeybindingSource,
    original_when: String,
}

impl RowTarget {
    pub(super) fn from_row(row: &KeybindingRow) -> Option<Self> {
        Some(Self {
            command: row.command,
            chord: row.chord?,
            source: row.source,
            original_when: row.raw_when.trim().to_owned(),
        })
    }

    pub(super) fn edit(
        self,
        platform: Platform,
        replacement: Option<(KeyChord, String)>,
    ) -> KeybindingMutation {
        KeybindingMutation::EditRow {
            command: self.command.0.to_owned(),
            chord: self.chord,
            source: self.source,
            original_when: self.original_when,
            replacement,
            platform,
        }
    }
}

impl WorkbenchApp {
    /// Direct callers without a selected UI row may only target an unambiguous live rule.
    pub(super) fn binding_target(
        &mut self,
        command: CommandId,
        chord: KeyChord,
        source: Option<KeybindingSource>,
        current_when: Option<&str>,
    ) -> Option<RowTarget> {
        let matches = |cmd, key, layer, condition: &str| {
            cmd == command
                && key == Some(chord)
                && source.is_none_or(|s| s == layer)
                && current_when.is_none_or(|w| w.trim() == condition.trim())
        };
        let state = &mut self.keybindings_editor;
        if state.has_selection
            && let Some(row) = state.rows.get(state.selected_row)
            && matches(row.command, row.chord, row.source, &row.raw_when)
        {
            if !row.ambiguous {
                return RowTarget::from_row(row);
            }
        } else {
            let mut candidates = self
                .keymap
                .rules()
                .iter()
                .filter(|r| matches(r.command, Some(r.chord), r.source, &r.raw_when));
            if let Some(rule) = candidates.next()
                && candidates.next().is_none()
            {
                return Some(RowTarget {
                    command,
                    chord,
                    source: rule.source,
                    original_when: rule.raw_when.clone(),
                });
            }
        }
        state.status_banner = Some((
            true,
            "Cannot identify a unique binding. Edit keybindings.json directly.".into(),
        ));
        None
    }

    pub(super) fn take_binding_target(
        &mut self,
        cmd: CommandId,
        chord: KeyChord,
    ) -> Option<RowTarget> {
        match self.keybindings_editor.edit_target.take() {
            Some(target) => (target.command == cmd && target.chord == chord).then_some(target),
            None => self.binding_target(cmd, chord, None, None),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RowKey {
    Copy,
    Add,
    Remove,
    When,
}

impl RowKey {
    pub(super) fn chord(self, map: &KeychordMachine, ctx: WhenContext) -> Option<KeyChord> {
        let primary = KeyMods::primary(map.platform());
        let modified = |c| KeyStroke::new(primary, KeyToken::Char(c));
        let chord = match self {
            Self::Copy => KeyChord::Single(modified('c')),
            Self::Add => KeyChord::TwoStep(modified('k'), modified('a')),
            Self::When => KeyChord::TwoStep(modified('k'), modified('e')),
            Self::Remove if map.platform() == Platform::MacOs => {
                KeyChord::Single(KeyStroke::new(primary, KeyToken::Backspace))
            }
            Self::Remove => KeyChord::Single(KeyStroke::new(KeyMods::empty(), KeyToken::Delete)),
        };
        // Respect the machine's reverse-priority dispatch, including a user override
        // of the entire prefix. Only advertise chords the machine can actually start.
        let first = |chord| match chord {
            KeyChord::Single(s) | KeyChord::TwoStep(s, _) => s,
        };
        let mut owners = map
            .rules()
            .iter()
            .rev()
            .filter(|rule| first(rule.chord) == first(chord) && rule.when.matches(ctx));
        match (chord, owners.next().map(|r| r.chord)) {
            (KeyChord::Single(_), None) => Some(chord),
            (KeyChord::TwoStep(..), Some(owner @ KeyChord::TwoStep(..)))
                if owner != chord && !owners.any(|r| r.chord == chord) =>
            {
                Some(chord)
            }
            _ => None,
        }
    }

    pub(super) fn enabled(self, row: &KeybindingRow) -> bool {
        match self {
            Self::Copy => true,
            Self::Add => row.chord.is_some(),
            Self::Remove | Self::When => row.chord.is_some() && !row.ambiguous,
        }
    }

    pub(super) fn run(self, row: &KeybindingRow, ui: &mut Ui<'_>) -> Action {
        match (self, row.chord) {
            (Self::Copy, _) => {
                ui.copy_text(copied_binding(row));
                Action::None
            }
            (Self::Add, _) => Action::StartRecord(row.command, None),
            (Self::Remove, Some(chord)) => Action::RemoveBinding {
                command: row.command,
                chord,
                source: row.source,
            },
            (Self::When, Some(chord)) => Action::StartEditWhen {
                command: row.command,
                chord,
                current_when: row.raw_when.clone(),
            },
            _ => Action::None,
        }
    }
}

impl KeybindingsEditorState {
    pub(super) fn row_keys_active(&self) -> bool {
        !self.search_focused && self.row_actions_enabled()
    }

    pub(super) fn row_actions_enabled(&self) -> bool {
        !self.record_filter_active && self.recording.is_none() && self.editing_when.is_none()
    }
}

impl WorkbenchApp {
    pub(crate) fn poll_binding_row_keys(&mut self, ui: &Ui<'_>, ctx: WhenContext) -> bool {
        let state = &mut self.keybindings_editor;
        if self.settings_editor.modal_open
            || self.editor_groups.modal.is_some()
            || state.dirty
            || !state.has_selection
            || !state.row_keys_active()
            || state.focus_search_pending
            || focus_zone::current_focus_zone() != focus_zone::FocusZone::Keybindings
            || (ui.input().shortcuts.is_empty() && !ui.key_pressed(Key::Delete))
        {
            return false;
        }
        let Some(row) = state.rows.get(state.selected_row) else {
            return false;
        };
        let prefix = self.keymap.pending_prefix();
        for key in [RowKey::Copy, RowKey::Add, RowKey::Remove, RowKey::When] {
            let stroke = match key.chord(&self.keymap, ctx) {
                Some(KeyChord::Single(stroke)) if prefix.is_none() => stroke,
                Some(KeyChord::TwoStep(first, second)) if prefix == Some(first) => second,
                _ => continue,
            };
            if key.enabled(row)
                && (ui.input().shortcuts.contains(&to_cpui_shortcut(stroke))
                    || (stroke.key == KeyToken::Delete
                        && ui.input().shortcuts.is_empty()
                        && !ui.input().command
                        && !ui.input().shift
                        && ui.key_pressed(Key::Delete)))
            {
                self.keymap.clear_pending();
                self.pending_chord_banner = None;
                // Apply after recorder polling so the triggering stroke is never recorded.
                state.pending_row_key = Some(key);
                return true;
            }
        }
        false
    }
}

fn copied_binding(row: &KeybindingRow) -> String {
    #[derive(serde::Serialize)]
    struct Binding<'a> {
        key: &'a str,
        command: &'a str,
        #[serde(skip_serializing_if = "str::is_empty")]
        when: &'a str,
    }
    serde_json::to_string_pretty(&Binding {
        key: &row.key_spec,
        command: row.command.0,
        when: &row.raw_when,
    })
    .expect("string fields serialize to JSON")
}

#[test]
fn row_hints_follow_platform_and_user_overrides() {
    let mut map = KeychordMachine::vscode_defaults(Platform::WindowsLinux);
    let ctx = WhenContext::IN_KEYBINDINGS_EDITOR;
    let registry = rscode_workspace::CommandRegistry::with_vscode_defaults();
    for (key, spec) in [
        (RowKey::Copy, "ctrl+c"),
        (RowKey::Remove, "delete"),
        (RowKey::Add, "ctrl+k ctrl+a"),
        (RowKey::When, "ctrl+k ctrl+e"),
    ] {
        assert_eq!(key.chord(&map, ctx).unwrap().to_jsonc_spec(), spec);
    }
    map.apply_keybindings_jsonc(
        r#"[{"key":"ctrl+k ctrl+a","command":"workbench.action.files.save"}]"#,
        &registry,
    )
    .unwrap();
    assert!(RowKey::Add.chord(&map, ctx).is_none());
    assert!(RowKey::When.chord(&map, ctx).is_some());
    map.apply_keybindings_jsonc(
        r#"[{"key":"ctrl+k","command":"workbench.action.files.save"}]"#,
        &registry,
    )
    .unwrap();
    assert!(RowKey::When.chord(&map, ctx).is_none());
}

#[test]
fn different_conditions_on_the_same_chord_are_individually_editable() {
    let src = r#"[
        {"key":"cmd+alt+j","command":"workbench.action.files.save","when":"editorFocus"},
        {"key":"alt+cmd+j","command":"workbench.action.files.save","when":"terminalFocus"}
    ]"#;
    let mut app = WorkbenchApp::with_platform(vec![], Platform::MacOs);
    app.apply_user_keybindings_jsonc(Some(src.to_owned()));
    app.sync_keybindings_editor_for_render();
    let state = &mut app.keybindings_editor;
    state.selected_row = state
        .rows
        .iter()
        .position(|row| {
            row.command == CommandId::SAVE
                && row.raw_when == "editorFocus"
                && row.key_spec == "alt+cmd+j"
        })
        .unwrap();
    state.has_selection = true;
    let row = &state.rows[state.selected_row];
    assert!(RowKey::Remove.enabled(row));
    assert!(RowKey::When.enabled(row));
    assert!(RowKey::Add.enabled(row));
    app.apply_keybindings_editor_action(Action::StartRecord(CommandId::SAVE, None));
    assert_eq!(
        app.keybindings_editor.recording.as_ref().unwrap().raw_when,
        "editorFocus"
    );
    app.apply_user_keybindings_jsonc(Some(src.replace("terminalFocus", "editorFocus")));
    app.sync_keybindings_editor_for_render();
    let state = &app.keybindings_editor;
    let row = &state.rows[state.selected_row];
    assert_eq!(row.raw_when, "editorFocus");
    assert!(!RowKey::Remove.enabled(row));
    assert!(!RowKey::When.enabled(row));
}
