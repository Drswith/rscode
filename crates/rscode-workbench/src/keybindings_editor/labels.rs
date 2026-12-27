//! VS Code `1.151.1` Keyboard Shortcuts labels and macOS UI keycap text.
//!
//! `keybindingsEditorModel.ts` `getCommandLabel` uses `MenuRegistry.getCommand`, then
//! Command Palette / editor-action labels from `keybindingsEditor.ts` `getActionsLabels`.
//! Unlabeled bound commands keep an empty Command column and sort last.
//! `usLayoutResolvedKeybinding.ts` `_keyCodeToUILabel` keeps macOS arrows as glyphs and
//! prints other keys with `KeyCodeUtils.toString` (`Tab`, `Enter`, `Escape`, `Del`, …).

use std::collections::HashMap;
use std::sync::OnceLock;

use rscode_workspace::{KeyChord, Platform};
use serde_json::Value;

use crate::tooltip::DisplayChord;

const LABEL_TSV: &str = include_str!("vscode_kb_labels.tsv");
const REF_COMMANDS_JSON: &str =
    include_str!("../../../../specs/vscode-1.151.1-ref/ref-commands-and-keys.json");

static LABELS: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
static DUMP_ROWS: OnceLock<Vec<DumpKeybinding>> = OnceLock::new();

/// One `ref-commands-and-keys.json` row, including entries whose dump title is null.
pub(super) struct DumpKeybinding {
    pub id: &'static str,
    pub when: String,
    pub mac_key: Option<String>,
    pub win_key: Option<String>,
    pub linux_key: Option<String>,
}

impl DumpKeybinding {
    pub fn key_for_platform(&self, platform: Platform) -> Option<&str> {
        match platform {
            Platform::MacOs => self.mac_key.as_deref(),
            Platform::WindowsLinux => {
                if cfg!(target_os = "linux") {
                    self.linux_key.as_deref().or(self.win_key.as_deref())
                } else {
                    self.win_key.as_deref().or(self.linux_key.as_deref())
                }
            }
        }
    }
}

fn labels() -> &'static HashMap<&'static str, &'static str> {
    LABELS.get_or_init(|| {
        let mut map = HashMap::new();
        for line in LABEL_TSV.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((id, label)) = line.split_once('\t')
                && !id.is_empty()
                && !label.is_empty()
            {
                map.insert(id, label);
            }
        }
        map
    })
}

/// VS Code Keyboard Shortcuts command label, or `""` when the command is unlabeled.
#[must_use]
pub(super) fn vscode_command_label(command: &str) -> &'static str {
    labels().get(command).copied().unwrap_or("")
}

/// Formats `chord` with VS Code macOS UI labels (`Tab` / `Enter` / `Del`, arrows stay glyphs).
#[must_use]
pub(super) fn vscode_ui_chord_display(chord: KeyChord, platform: Platform) -> String {
    let raw = DisplayChord::new(chord, platform).to_string();
    if platform != Platform::MacOs {
        return raw;
    }
    raw.replace('⇥', "Tab")
        .replace('↩', "Enter")
        .replace('⎋', "Escape")
        .replace('⌫', "Backspace")
        .replace('⌦', "Del")
        .replace('↖', "Home")
        .replace('↘', "End")
        .replace('⇞', "PageUp")
        .replace('⇟', "PageDown")
}

/// Dump commands skipped by the titled catalog, including live-DOM null-title rows.
pub(super) fn dump_keybindings() -> &'static [DumpKeybinding] {
    DUMP_ROWS.get_or_init(parse_dump_keybindings)
}

fn parse_dump_keybindings() -> Vec<DumpKeybinding> {
    let val: Value =
        serde_json::from_str(REF_COMMANDS_JSON).expect("embedded ref-commands-and-keys.json valid");
    let Some(arr) = val.get("commands").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        if id.is_empty() || id.chars().any(char::is_whitespace) || id.starts_with('_') {
            continue;
        }
        if crate::menus::when_eval::is_filtered_internal_command(id)
            || id.starts_with("workbench.action.agentsView.")
            || id.starts_with("workbench.action.sessions.")
            || id.starts_with("workbench.panel.chat.")
        {
            continue;
        }
        let when = item
            .get("when")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("")
            .to_owned();
        if when == "re.enabled" || when.contains("&& re.enabled") || when.starts_with("re.enabled &&")
        {
            continue;
        }
        let kb = item.get("keybindings").and_then(Value::as_object);
        out.push(DumpKeybinding {
            id: Box::leak(id.to_owned().into_boxed_str()),
            when,
            mac_key: json_non_empty(kb.and_then(|m| m.get("mac"))),
            win_key: json_non_empty(kb.and_then(|m| m.get("win"))),
            linux_key: json_non_empty(kb.and_then(|m| m.get("linux"))),
        });
    }
    out
}

fn json_non_empty(val: Option<&Value>) -> Option<String> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}
