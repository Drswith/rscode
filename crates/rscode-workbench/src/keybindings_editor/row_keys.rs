//! Table-only shortcuts from preferences.contribution.ts:1093–1127,1202.
use cpui::{Key, Ui};
use rscode_workspace::{
    KeyChord, KeyMods, KeyStroke, KeyToken, KeychordMachine, Platform, WhenContext,
};

use super::{KeybindingRow, KeybindingsEditorAction as Action, KeybindingsEditorState};
use crate::{WorkbenchApp, focus_zone, to_cpui_shortcut};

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
fn conditional_duplicates_only_allow_adding_with_the_selected_condition() {
    use rscode_workspace::{CommandId, KeybindingMutation};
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
    assert!(!RowKey::Remove.enabled(row));
    assert!(!RowKey::When.enabled(row));
    assert!(RowKey::Add.enabled(row));
    let mutation = KeybindingMutation::Unbind {
        key: row.key_spec.clone(),
        command: row.command.0.to_owned(),
        when: None,
        unbind_lower_layer: false,
    };
    assert!(super::io::mutate_editor_binding(src, mutation, Platform::MacOs).is_err());
    app.apply_keybindings_editor_action(Action::StartRecord(CommandId::SAVE, None));
    assert_eq!(
        app.keybindings_editor.recording.as_ref().unwrap().raw_when,
        "editorFocus"
    );
}
