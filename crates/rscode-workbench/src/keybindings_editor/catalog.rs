//! VS Code `1.151.1` Keyboard Shortcuts catalog (`keybindingsEditorModel.ts`).
//!
//! Labels follow `getCommandLabel` / `getActionsLabels`. Default chords prefer
//! `live_dom` `keybinding_rules` for platform-specific `when` clauses.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use rscode_workspace::Platform;
use serde_json::Value;

const LABELS_TXT: &str = include_str!("vscode_command_labels.txt");
const REF_COMMANDS_JSON: &str =
    include_str!("../../../../specs/vscode-1.151.1-ref/ref-commands-and-keys.json");

static CATALOG: OnceLock<KeybindingCatalog> = OnceLock::new();

/// One default keybinding row from `ref-commands-and-keys.json`.
#[derive(Clone, Debug)]
pub(super) struct CatalogRule {
    pub mac: Option<String>,
    pub win: Option<String>,
    pub linux: Option<String>,
    pub when: String,
    pub live_dom: bool,
}

impl CatalogRule {
    pub(super) fn key_for_platform(&self, platform: Platform) -> Option<&str> {
        match platform {
            Platform::MacOs => self.mac.as_deref(),
            Platform::WindowsLinux => {
                if cfg!(target_os = "linux") {
                    self.linux.as_deref().or(self.win.as_deref())
                } else {
                    self.win.as_deref().or(self.linux.as_deref())
                }
            }
        }
    }
}

/// One Keyboard Shortcuts command, including dump entries whose title is `null`.
#[derive(Clone, Debug)]
pub(super) struct CatalogCommand {
    pub id: String,
    pub label: String,
    pub rules: Vec<CatalogRule>,
}

/// Lazily parsed dump + label table.
#[derive(Debug)]
pub(super) struct KeybindingCatalog {
    commands: Vec<CatalogCommand>,
    by_id: HashMap<String, usize>,
}

impl KeybindingCatalog {
    pub(super) fn commands(&self) -> &[CatalogCommand] {
        &self.commands
    }

    /// `Some("")` when the dump lists the command with an empty `getCommandLabel`.
    pub(super) fn label(&self, id: &str) -> Option<&str> {
        self.by_id
            .get(id)
            .map(|&idx| self.commands[idx].label.as_str())
    }
}

pub(super) fn keybinding_catalog() -> &'static KeybindingCatalog {
    CATALOG.get_or_init(parse_catalog)
}

pub(super) fn command_label(id: &str) -> Option<&'static str> {
    keybinding_catalog().label(id)
}

fn parse_catalog() -> KeybindingCatalog {
    let labels = parse_labels(LABELS_TXT);
    let root: Value =
        serde_json::from_str(REF_COMMANDS_JSON).expect("embedded ref-commands-and-keys.json valid");
    let mut rules_by_cmd: HashMap<String, Vec<CatalogRule>> = HashMap::new();
    if let Some(arr) = root.get("keybinding_rules").and_then(Value::as_array) {
        for item in arr {
            let Some(command) = item.get("command").and_then(Value::as_str) else {
                continue;
            };
            if skip_command_id(command) {
                continue;
            }
            rules_by_cmd
                .entry(command.to_owned())
                .or_default()
                .push(CatalogRule {
                    mac: json_str(item.get("mac")),
                    win: json_str(item.get("win")),
                    linux: json_str(item.get("linux")),
                    when: json_str(item.get("when")).unwrap_or_default(),
                    live_dom: item.get("source").and_then(Value::as_str) == Some("live_dom"),
                });
        }
    }

    let mut commands = Vec::new();
    let mut seen = HashSet::new();
    if let Some(arr) = root.get("commands").and_then(Value::as_array) {
        for item in arr {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            if skip_command_id(id) || !seen.insert(id.to_owned()) {
                continue;
            }
            // unboundCommands.ts ignores preconditions, including the bundled `re.enabled`.
            // ref-dump also creates IDs for live menu items with no command or keybinding.
            if !rules_by_cmd.contains_key(id)
                && (id.starts_with("vscode.") || item["source"] == "live_dom")
            {
                continue;
            }
            push_command(&mut commands, id, &labels, rules_by_cmd.remove(id));
        }
    }
    for (id, rules) in rules_by_cmd {
        if seen.insert(id.clone()) {
            push_command(&mut commands, &id, &labels, Some(rules));
        }
    }
    commands.sort_by(|a, b| a.id.cmp(&b.id));
    let mut by_id = HashMap::with_capacity(commands.len());
    for (idx, cmd) in commands.iter().enumerate() {
        by_id.insert(cmd.id.clone(), idx);
    }
    KeybindingCatalog { commands, by_id }
}

fn push_command(
    commands: &mut Vec<CatalogCommand>,
    id: &str,
    labels: &HashMap<&str, &str>,
    rules: Option<Vec<CatalogRule>>,
) {
    commands.push(CatalogCommand {
        id: id.to_owned(),
        label: labels.get(id).copied().unwrap_or("").to_owned(),
        rules: dedup_rules(rules.unwrap_or_default()),
    });
}

fn dedup_rules(rules: Vec<CatalogRule>) -> Vec<CatalogRule> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for rule in rules {
        let key = (
            rule.mac.clone().unwrap_or_default(),
            rule.win.clone().unwrap_or_default(),
            rule.linux.clone().unwrap_or_default(),
            rule.when.clone(),
        );
        if seen.insert(key) {
            out.push(rule);
        }
    }
    out
}

fn parse_labels(src: &str) -> HashMap<&str, &str> {
    let mut labels = HashMap::new();
    for line in src.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((id, label)) = line.split_once('\t') else {
            continue;
        };
        if !id.is_empty() && !label.is_empty() {
            labels.insert(id, label);
        }
    }
    labels
}

fn skip_command_id(id: &str) -> bool {
    id.is_empty()
        || id.chars().any(char::is_whitespace)
        || id.starts_with('_')
        // The bundle AST also picks up non-command IDs. In 1.151.1 these are:
        || matches!(
            id,
            // Language, layout part, setting, onboarding tryout and workbench contribution.
            "markdown"
                | "workbench.parts.auxiliarybar"
                | "editor.inlineSuggest.edits.resetNewUserExperience"
                | "editor.smart-diff"
                | "workbench.contrib.agentHostNewWorktreeToggle"
                // testing.contribution.ts explicitly sets doNotRegisterOpenCommand.
                | "workbench.panel.testResults"
                // Local actions instantiated in the view, outside CommandsRegistry.
                | "additionalComposites.action"
                | "chatEditor.navigation.bearings"
                | "scm.input.cancelAction"
                | "workbench.files.action.closeGroup"
                | "editor.action.unicodeHighlight.disableHighlightingInStrings"
                // agentSessions.ts only probes for this optional external command.
                | "github.copilot.chat.cloudSessions.markTaskOpen"
        )
        || crate::menus::when_eval::is_filtered_internal_command(id)
}

fn json_str(val: Option<&Value>) -> Option<String> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_follow_source_titles_and_keyboard_shortcuts_categories() {
        for (id, expected) in [
            ("agentFeedbackEditor.action.clearAll", "Clear All Feedback"),
            ("agentFeedbackEditor.action.submit", "Submit Feedback"),
            (
                "editor.action.changeTabDisplaySize",
                "Change Tab Display Size",
            ),
            ("editor.action.triggerSuggest", "Trigger Suggest"),
            ("diffEditor.setViewMode.automatic", "Automatic (Currently Side by Side)"),
            ("workbench.scm.action.setListViewMode", "View as List"),
            (
                "editor.action.unicodeHighlight.disableHighlightingOfAmbiguousCharacters",
                "Disable highlighting of ambiguous characters",
            ),
            (
                "workbench.action.openWorkspace",
                "File: Open Workspace from File...",
            ),
            (
                "workbench.action.openGlobalKeybindingsFile",
                "Preferences: Open Keyboard Shortcuts (JSON)",
            ),
            (
                "workbench.action.debug.run",
                "Debug: Start Without Debugging",
            ),
        ] {
            assert_eq!(command_label(id), Some(expected), "{id}");
        }
    }

    #[test]
    fn preconditions_do_not_hide_commands_or_discard_keybinding_context() {
        let catalog = keybinding_catalog();
        assert_eq!(
            catalog.label("agentFeedbackEditor.action.clearAll"),
            Some("Clear All Feedback")
        );
        assert_eq!(
            catalog.label("sessionsViewPane.filterArchived"),
            Some("Show Done")
        );
        let voice = catalog
            .commands()
            .iter()
            .find(|c| c.id == "agentsVoice.cancelActiveRequest")
            .unwrap();
        assert!(
            voice
                .rules
                .iter()
                .any(|rule| rule.when.starts_with("re.enabled && "))
        );
    }

    #[test]
    fn catalog_has_only_dump_commands_and_each_label_resolves_once() {
        let catalog = keybinding_catalog();
        let root: Value = serde_json::from_str(REF_COMMANDS_JSON).unwrap();
        let ids: HashSet<_> = root["commands"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str())
            .chain(
                root["keybinding_rules"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|rule| rule["command"].as_str()),
            )
            .collect();
        for command in catalog.commands() {
            assert!(ids.contains(command.id.as_str()), "{}", command.id);
        }
        let mut seen = HashSet::new();
        for line in LABELS_TXT.lines().filter(|line| !line.starts_with('#')) {
            let (id, label) = line.split_once('\t').unwrap();
            assert!(seen.insert(id) && !label.is_empty(), "{id}");
            assert_eq!(catalog.label(id), Some(label), "{id}");
        }
        for id in [
            "activityBarContext.accounts",
            "panelTitleContext.ports",
            "statusBarContext.problems",
            "editor.smart-diff",
            "workbench.panel.testResults",
            "scm.input.cancelAction",
            "editor.inlineSuggest.edits.resetNewUserExperience",
        ] {
            assert_eq!(catalog.label(id), None, "{id}");
        }
    }
}
