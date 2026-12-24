//! Record Keys mode state machine and conflict scanner for the Keyboard Shortcuts Editor
//! (`DRS-321`, `ADR-0004` Decision F).

use cpui::{Key, KeyCode, Shortcut, Ui};
use rscode_workspace::{
    CommandId, CommandRegistry, KeyChord, KeyMods, KeyStroke, KeyToken, KeybindingSource,
    KeychordMachine, Platform, WhenExpr,
};

use crate::tooltip::DisplayChord;

/// Conflict entry displayed live while recording a replacement key chord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeybindingConflict {
    /// Conflicting command identifier.
    pub command: CommandId,
    /// Formatted command title (e.g. `"View: Toggle Primary Side Bar Visibility"`).
    pub label: String,
    /// Active `when` clause on the conflicting rule (`"Always"` when empty).
    pub when_label: String,
    /// Layer source of the conflicting rule.
    pub source: KeybindingSource,
}

/// Outcome of processing one keyboard input frame while in Record Keys mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordKeyOutcome {
    /// Still waiting for strokes or confirmation.
    Pending,
    /// User pressed `Escape` to cancel recording.
    Canceled,
    /// User pressed `Enter` to commit the captured chord.
    Commit {
        /// Command being rebound.
        command: CommandId,
        /// Optional prior chord being replaced.
        previous_chord: Option<KeyChord>,
        /// Newly recorded single-step or two-step chord.
        chord: KeyChord,
        /// `when` clause preserved or edited.
        when: Option<String>,
    },
}

/// Active state for Record Keys mode inside the Keyboard Shortcuts Editor.
#[derive(Clone, Debug)]
pub struct RecordKeysState {
    /// Target command being rebound.
    pub command: CommandId,
    /// Display title of the command being rebound.
    pub command_label: String,
    /// Existing chord associated with the edited row, if any.
    pub previous_chord: Option<KeyChord>,
    /// Existing `when` expression text on the edited row.
    pub raw_when: String,
    /// Parsed `when` expression used for real-time overlap checks.
    pub parsed_when: WhenExpr,
    /// First captured stroke (`None` before any key is pressed).
    pub first_stroke: Option<KeyStroke>,
    /// Second captured stroke for two-key chords (`None` for single-step shortcuts).
    pub second_stroke: Option<KeyStroke>,
    /// Pre-formatted chord display string for rendering with `ui.kbd`.
    pub captured_display: String,
    /// Real-time list of conflicting rules with overlapping `when` contexts.
    pub conflicts: Vec<KeybindingConflict>,
}

impl RecordKeysState {
    /// Starts recording a new keybinding for `command`.
    #[must_use]
    pub fn start(
        command: CommandId,
        command_label: String,
        previous_chord: Option<KeyChord>,
        raw_when: String,
    ) -> Self {
        let parsed_when = WhenExpr::parse(&raw_when).unwrap_or(WhenExpr::Always);
        Self {
            command,
            command_label,
            previous_chord,
            raw_when,
            parsed_when,
            first_stroke: None,
            second_stroke: None,
            captured_display: String::new(),
            conflicts: Vec::new(),
        }
    }

    /// Returns the currently captured [`KeyChord`], if at least one stroke has been recorded.
    #[must_use]
    pub fn current_chord(&self) -> Option<KeyChord> {
        match (self.first_stroke, self.second_stroke) {
            (Some(a), Some(b)) => Some(KeyChord::TwoStep(a, b)),
            (Some(a), None) => Some(KeyChord::Single(a)),
            (None, _) => None,
        }
    }

    /// Appends `stroke` as the first or second key of a chord and refreshes conflict warnings.
    pub fn record_stroke(
        &mut self,
        stroke: KeyStroke,
        keymap: &KeychordMachine,
        registry: &CommandRegistry,
        platform: Platform,
    ) {
        if self.first_stroke.is_none() {
            self.first_stroke = Some(stroke);
            self.second_stroke = None;
        } else if self.second_stroke.is_none() {
            self.second_stroke = Some(stroke);
        } else {
            // Starting a third stroke restarts capture with the new first stroke.
            self.first_stroke = Some(stroke);
            self.second_stroke = None;
        }
        self.recompute_conflicts(keymap, registry, platform);
    }

    /// Clears captured strokes while remaining in Record Keys mode.
    pub fn clear(&mut self) {
        self.first_stroke = None;
        self.second_stroke = None;
        self.captured_display.clear();
        self.conflicts.clear();
    }

    /// Recomputes `captured_display` and real-time overlapping `when` conflicts.
    pub fn recompute_conflicts(
        &mut self,
        keymap: &KeychordMachine,
        registry: &CommandRegistry,
        platform: Platform,
    ) {
        let Some(chord) = self.current_chord() else {
            self.captured_display.clear();
            self.conflicts.clear();
            return;
        };
        self.captured_display = DisplayChord::new(chord, platform).to_string();
        let raw_conflicts = keymap.find_conflicts(chord, &self.parsed_when, Some(self.command));
        self.conflicts = raw_conflicts
            .into_iter()
            .map(|rule| {
                let label = registry
                    .get(rule.command)
                    .map_or_else(|| rule.command.0.to_owned(), |d| d.palette_label());
                let when_label = if rule.raw_when.trim().is_empty() {
                    "Always".to_owned()
                } else {
                    rule.raw_when
                };
                KeybindingConflict {
                    command: rule.command,
                    label,
                    when_label,
                    source: rule.source,
                }
            })
            .collect();
    }

    /// Polls `cpui` input events for this frame while Record Keys mode is active.
    pub fn poll_ui_input(
        &mut self,
        ui: &mut Ui<'_>,
        keymap: &KeychordMachine,
        registry: &CommandRegistry,
        platform: Platform,
    ) -> RecordKeyOutcome {
        if ui.take_key(Key::Escape) {
            return RecordKeyOutcome::Canceled;
        }
        if ui.take_key(Key::Enter)
            && let Some(chord) = self.current_chord()
        {
            let when = (!self.raw_when.trim().is_empty()).then(|| self.raw_when.clone());
            return RecordKeyOutcome::Commit {
                command: self.command,
                previous_chord: self.previous_chord,
                chord,
                when,
            };
        }
        if ui.input().shortcuts.is_empty() && ui.take_key(Key::Backspace) {
            if self.second_stroke.is_some() {
                self.second_stroke = None;
                self.recompute_conflicts(keymap, registry, platform);
            } else if self.first_stroke.is_some() {
                self.clear();
            }
            return RecordKeyOutcome::Pending;
        }

        if let Some(&shortcut) = ui.input().shortcuts.first()
            && let Some(stroke) = cpui_shortcut_to_key_stroke(shortcut)
        {
            self.record_stroke(stroke, keymap, registry, platform);
            return RecordKeyOutcome::Pending;
        }

        // Support bare function keys (F1..F12) and bare single-character second chord keys (e.g. `z` after `Cmd+K`).
        if let Some(stroke) = poll_bare_function_key(ui) {
            self.record_stroke(stroke, keymap, registry, platform);
            return RecordKeyOutcome::Pending;
        }
        if !ui.input().text.is_empty()
            && !ui.input().command
            && let Some(ch) = ui.input().text.chars().next()
            && !ch.is_control()
        {
            let stroke = KeyStroke::new(KeyMods::empty(), KeyToken::Char(ch.to_ascii_lowercase()));
            self.record_stroke(stroke, keymap, registry, platform);
        }

        RecordKeyOutcome::Pending
    }
}

/// Inverse of `crate::to_cpui_shortcut`, converting a `cpui::Shortcut` into a `KeyStroke`.
#[must_use]
pub fn cpui_shortcut_to_key_stroke(shortcut: Shortcut) -> Option<KeyStroke> {
    let mut mods = KeyMods::empty();
    if shortcut.mods.cmd {
        mods |= KeyMods::CMD;
    }
    if shortcut.mods.ctrl {
        mods |= KeyMods::CTRL;
    }
    if shortcut.mods.alt {
        mods |= KeyMods::ALT;
    }
    if shortcut.mods.shift {
        mods |= KeyMods::SHIFT;
    }
    let key = match shortcut.key {
        KeyCode::Char(c) => KeyToken::Char(c.to_ascii_lowercase()),
        KeyCode::Named(Key::Enter) => KeyToken::Enter,
        KeyCode::Named(Key::Escape) => KeyToken::Escape,
        KeyCode::Named(Key::Tab) => KeyToken::Tab,
        KeyCode::Named(Key::Space) => KeyToken::Space,
        KeyCode::Named(Key::Backspace) => KeyToken::Backspace,
        KeyCode::Named(Key::Delete) => KeyToken::Delete,
        KeyCode::Named(Key::Up) => KeyToken::Up,
        KeyCode::Named(Key::Down) => KeyToken::Down,
        KeyCode::Named(Key::Left) => KeyToken::Left,
        KeyCode::Named(Key::Right) => KeyToken::Right,
        KeyCode::Named(Key::Home) => KeyToken::Home,
        KeyCode::Named(Key::End) => KeyToken::End,
        KeyCode::Named(Key::PageUp) => KeyToken::PageUp,
        KeyCode::Named(Key::PageDown) => KeyToken::PageDown,
        KeyCode::Named(Key::F1) => KeyToken::F(1),
        KeyCode::Named(Key::F2) => KeyToken::F(2),
        KeyCode::Named(Key::F3) => KeyToken::F(3),
        KeyCode::Named(Key::F4) => KeyToken::F(4),
        KeyCode::Named(Key::F5) => KeyToken::F(5),
        KeyCode::Named(Key::F6) => KeyToken::F(6),
        KeyCode::Named(Key::F7) => KeyToken::F(7),
        KeyCode::Named(Key::F8) => KeyToken::F(8),
        KeyCode::Named(Key::F9) => KeyToken::F(9),
        KeyCode::Named(Key::F10) => KeyToken::F(10),
        KeyCode::Named(Key::F11) => KeyToken::F(11),
        KeyCode::Named(Key::F12) => KeyToken::F(12),
        _ => return None,
    };
    Some(KeyStroke::new(mods, key))
}

fn poll_bare_function_key(ui: &Ui<'_>) -> Option<KeyStroke> {
    let fkeys: &[(Key, u8)] = &[
        (Key::F1, 1),
        (Key::F2, 2),
        (Key::F3, 3),
        (Key::F4, 4),
        (Key::F5, 5),
        (Key::F6, 6),
        (Key::F7, 7),
        (Key::F8, 8),
        (Key::F9, 9),
        (Key::F10, 10),
        (Key::F11, 11),
        (Key::F12, 12),
    ];
    for &(key, n) in fkeys {
        if ui.key_pressed(key) {
            return Some(KeyStroke::new(KeyMods::empty(), KeyToken::F(n)));
        }
    }
    None
}
