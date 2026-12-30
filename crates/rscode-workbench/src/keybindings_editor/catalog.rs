//! VS Code `1.151.1` Keyboard Shortcuts catalog (`keybindingsEditorModel.ts`).
//!
//! Labels follow `getCommandLabel` / `getActionsLabels`. Default chords prefer
//! `live_dom` `keybinding_rules` for platform-specific `when` clauses.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use rscode_workspace::{CommandId, KeyChord, KeybindingSource, KeychordMachine, Platform, WhenExpr};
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

impl CatalogCommand {
    /// User edits affect the shortcut table even before a command can be dispatched.
    pub(super) fn bindings<'a>(
        &'static self,
        keymap: &'a KeychordMachine,
    ) -> impl Iterator<Item = (KeyChord, &'a str, KeybindingSource)> {
        let platform = keymap.platform();
        let edits = keymap.catalog_overrides(CommandId(&self.id));
        let user = edits.iter().rev().filter_map(|(chord, entry)| {
            (!entry.command.starts_with('-')).then_some((
                *chord, entry.when.as_deref().unwrap_or("").trim(), KeybindingSource::User,
            ))
        });
        let live = self.rules.iter().any(|r| r.live_dom && r.key_for_platform(platform).is_some());
        let defaults = self.rules.iter().filter_map(move |rule| {
            if live && !rule.live_dom {
                return None;
            }
            let chord = KeyChord::parse_for_platform(rule.key_for_platform(platform)?, platform).ok()?;
            let removed = edits.iter().any(|(key, entry)| {
                *key == chord && entry.command.starts_with('-')
                    && WhenExpr::removal_matches(&rule.when, entry.when.as_deref().unwrap_or(""))
            });
            (!removed).then_some((chord, rule.when.as_str(), KeybindingSource::System))
        });
        user.chain(defaults)
    }
}

pub(super) fn catalog_command_id(id: &str) -> Option<CommandId> {
    let catalog = keybinding_catalog();
    let idx = *catalog.by_id.get(id)?;
    Some(CommandId(&catalog.commands[idx].id))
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

pub(crate) fn command_label(id: &str) -> Option<&'static str> {
    keybinding_catalog().label(id)
}

// Menu labels include commands known only to the shortcut catalog. They must not
// install dispatch rules or bring back a default removed in keybindings.json.
pub(crate) fn menu_shortcut(
    id: &str,
    keys: &KeychordMachine,
    env: &crate::menus::MenuWhenEnv,
) -> Option<String> {
    let catalog = keybinding_catalog();
    let entry = &catalog.commands[*catalog.by_id.get(id)?];
    let command = CommandId(&entry.id);
    let chord = crate::tooltip::resolve_command_chord(keys, command, env.base).or_else(|| {
        if keys.has_removed_default(command) && keys.catalog_overrides(command).is_empty() {
            return None;
        }
        // lookupPrimaryKeybinding prefers a matching rule, then the highest priority fallback.
        let (mut user, mut default, mut matched) = (None, None, None);
        for (chord, when, source) in entry.bindings(keys) {
            let active = crate::menus::when_eval::eval_menu_when(Some(when), env);
            if source == KeybindingSource::User {
                if active {
                    return Some(chord);
                }
                user.get_or_insert(chord);
            } else {
                default = Some(chord);
                if active {
                    matched = Some(chord);
                }
            }
        }
        matched.or(user).or(default)
    })?;
    Some(super::vscode_ui_chord_display(chord, keys.platform()))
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
    fn menu_labels_follow_the_invoking_view_and_user_removals() {
        use crate::menus::MenuWhenEnv;
        use rscode_workspace::CommandRegistry;
        let load = |json| {
            let (keys, warning) = KeychordMachine::rebuild_with_catalog(
                Platform::MacOs,
                &[],
                Some(json),
                &CommandRegistry::with_vscode_defaults(),
                catalog_command_id,
            );
            assert_eq!(warning, None);
            keys
        };
        let output = MenuWhenEnv::default().with_view("workbench.panel.output");
        let search = MenuWhenEnv::default().for_search_row(true, false);
        let file = search.for_search_row(false, true);
        let defaults = load("[]");
        let label = |id, env| menu_shortcut(id, &defaults, env);
        assert_eq!(
            label("search.action.remove", &search).as_deref(),
            Some("⌘Backspace")
        );
        assert_eq!(
            label("search.action.copyMatch", &search).as_deref(),
            Some("⌘C")
        );
        assert_eq!(label("search.action.copyAll", &search), None);
        assert_eq!(
            label("search.action.replaceAllInFile", &file).as_deref(),
            Some("⇧⌘1")
        );
        assert_eq!(label("workbench.output.action.clearOutput", &output), None);
        assert_eq!(
            label("workbench.action.showCommands", &output).as_deref(),
            Some("⇧⌘P")
        );
        let edited = load(
            r#"[
                {"key":"cmd+x","command":"editor.action.clipboardCopyAction","when":"!inOutput"},
                {"key":"cmd+j","command":"search.action.copyMatch","when":"fileMatchFocus"},
                {"key":"cmd+backspace","command":"-search.action.remove"},
                {"key":"shift+cmd+1","command":"-search.action.replaceAllInFile"},
                {"key":"cmd+shift+p","command":"-workbench.action.showCommands"}
            ]"#,
        );
        let label = |id, env| menu_shortcut(id, &edited, env);
        assert_eq!(
            label("editor.action.clipboardCopyAction", &output).as_deref(),
            Some("⌘C")
        );
        assert_eq!(
            label("search.action.copyMatch", &search).as_deref(),
            Some("⌘C")
        );
        assert_eq!(
            label("search.action.copyMatch", &file).as_deref(),
            Some("⌘J")
        );
        assert_eq!(label("search.action.remove", &search), None);
        assert_eq!(
            label("search.action.replaceAllInFile", &file).as_deref(),
            Some("⇧⌘Enter")
        );
        assert_eq!(
            label("workbench.action.showCommands", &output).as_deref(),
            Some("F1")
        );
        let cleared = load(
            r#"[
                {"key":"cmd+shift+p","command":"-workbench.action.showCommands"},
                {"key":"f1","command":"-workbench.action.showCommands"}
            ]"#,
        );
        assert_eq!(
            menu_shortcut("workbench.action.showCommands", &cleared, &output),
            None
        );
    }

    #[test]
    fn same_chord_catalog_edits_survive_reload_without_adding_dispatch_rules() {
        use rscode_workspace::{CommandRegistry, KeybindingMutation, mutate_keybindings_jsonc};
        let platform = Platform::MacOs;
        let registry = CommandRegistry::with_vscode_defaults();
        let load = |json: &str| {
            let (map, warning) = KeychordMachine::rebuild_with_catalog(
                platform, &[], Some(json), &registry, catalog_command_id,
            );
            assert_eq!(warning, None);
            map
        };
        let catalog = keybinding_catalog();
        let defaults = load("[]");
        for id in ["editor.action.inlineSuggest.commit", "editor.action.inlineSuggest.commitAlternativeAction"] {
            let command = catalog_command_id(id).unwrap();
            let entry = &catalog.commands[catalog.by_id[id]];
            let original: Vec<_> = entry.bindings(&defaults).collect();
            assert_eq!(original.len(), 2);
            for (i, &(chord, condition, source)) in original.iter().enumerate() {
                for replacement in [None, Some((chord, "editorTextFocus".to_owned()))] {
                    let edit = KeybindingMutation::EditRow {
                        command: id.into(), chord, source, original_when: condition.into(),
                        replacement: replacement.clone(), platform,
                    };
                    let json = mutate_keybindings_jsonc("[]", &edit).unwrap();
                    let map = load(&json);
                    assert!(map.has_removed_default(command));
                    assert!(!map.rules().iter().any(|r| r.command == command));
                    let rows: Vec<_> = entry.bindings(&map).collect();
                    assert_eq!(rows.len(), 1 + usize::from(replacement.is_some()));
                    assert!(rows.contains(&original[1 - i]));
                    assert!(!rows.contains(&original[i]));
                    if replacement.is_some() {
                        assert!(rows.contains(&(chord, "editorTextFocus", KeybindingSource::User)));
                    }
                    let reset = KeybindingMutation::ResetCommand { command: id.into() };
                    let restored = load(&mutate_keybindings_jsonc(&json, &reset).unwrap());
                    assert_eq!(entry.bindings(&restored).collect::<Vec<_>>(), original);
                }
            }
        }
    }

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
