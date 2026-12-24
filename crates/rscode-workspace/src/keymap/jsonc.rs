//! Lossless JSONC CST array parser & mutator for `keybindings.json` backed by
//! `jsonc-parser` (`MIT`), preserving 100% of comments, trailing commas, and formatting
//! byte-for-byte across add, update, unbind (`"-command"`), and reset edits.

use std::fs;
use std::path::PathBuf;

use jsonc_parser::cst::{CstInputValue, CstNode, CstObject, CstRootNode};
use jsonc_parser::{ParseOptions, parse_to_value};
use serde::Deserialize;

use super::types::KeymapError;

/// Strict JSONC parse options matching VS Code `keybindings.json`.
fn jsonc_parse_options() -> ParseOptions {
    ParseOptions {
        allow_comments: true,
        allow_trailing_commas: true,
        allow_loose_object_property_names: false,
        allow_missing_commas: false,
        allow_single_quoted_strings: false,
        allow_hexadecimal_numbers: false,
        allow_unary_plus_numbers: false,
        allow_bare_decimal_point_numbers: false,
        allow_non_finite_numbers: false,
        allow_extended_string_escapes: false,
    }
}

/// Parsed raw entry from a VS Code-compatible `keybindings.json` array.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct KeybindingOverride {
    /// VS Code key chord string (e.g. `"cmd+k cmd+s"` or `"ctrl+b"`).
    pub key: String,
    /// Command identifier (prefixed with `'-'` to unbind matching prior rules).
    pub command: String,
    /// Optional `when` context clause.
    #[serde(default)]
    pub when: Option<String>,
}

/// Targeted lossless CST mutation applied to the top-level array in `keybindings.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeybindingMutation {
    /// Appends a new binding entry at the end of the array.
    Add {
        /// Key chord string.
        key: String,
        /// Command identifier (or `"-command"` for explicit unbinding).
        command: String,
        /// Optional `when` expression.
        when: Option<String>,
    },
    /// Updates an existing entry matching `(match_key, match_command)` in place, or appends a
    /// new entry if none exists.
    Update {
        /// Optional existing key chord to narrow the match.
        match_key: Option<String>,
        /// Command identifier to match.
        match_command: String,
        /// Replacement key chord string.
        new_key: String,
        /// Replacement `when` expression (`None` preserves existing when `clear_when == false`).
        new_when: Option<String>,
        /// When `true`, removes any `"when"` property from the matched entry.
        clear_when: bool,
    },
    /// Updates only the `"when"` expression on a matching entry, or appends an override if absent.
    UpdateWhen {
        /// Existing key chord string.
        match_key: String,
        /// Command identifier.
        match_command: String,
        /// Replacement `when` expression (`None` removes `"when"`).
        new_when: Option<String>,
    },
    /// Unbinds `command` on `key`: removes matching user-added rules, and appends a `"-command"`
    /// tombstone rule when `unbind_builtin` is `true` (so System/Extension rules are disabled).
    Unbind {
        /// Key chord string.
        key: String,
        /// Command identifier (without leading `'-'`).
        command: String,
        /// Optional `when` expression on the tombstone entry.
        when: Option<String>,
        /// Whether to append a `"-command"` entry to suppress lower layers.
        unbind_lower_layer: bool,
    },
    /// Removes user entries matching `(key, command)` or `(key, "-command")`.
    RemoveUserRule {
        /// Key chord string.
        key: String,
        /// Command identifier.
        command: String,
    },
    /// Removes every user override and `"-command"` tombstone referencing `command`.
    ResetCommand {
        /// Command identifier (without leading `'-'`).
        command: String,
    },
}

/// Parses a `keybindings.json` JSONC document into raw [`KeybindingOverride`] entries.
///
/// Empty, whitespace-only, or comment-only documents yield an empty vector.
pub fn parse_keybindings_jsonc(source: &str) -> Result<Vec<KeybindingOverride>, KeymapError> {
    let parsed = parse_to_value(source, &jsonc_parse_options())
        .map_err(|e| KeymapError::InvalidJson(e.to_string()))?;
    let Some(val) = parsed else {
        return Ok(Vec::new());
    };
    let jsonc_parser::JsonValue::Array(items) = val else {
        return Err(KeymapError::InvalidJson(
            "keybindings.json root must be a JSON array".to_owned(),
        ));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let jsonc_parser::JsonValue::Object(obj) = item else {
            return Err(KeymapError::InvalidJson(
                "each keybinding entry must be a JSON object".to_owned(),
            ));
        };
        let mut key = None;
        let mut command = None;
        let mut when = None;
        for (k, v) in obj {
            match (k.as_ref(), v) {
                ("key", jsonc_parser::JsonValue::String(s)) => key = Some(s.into_owned()),
                ("command", jsonc_parser::JsonValue::String(s)) => command = Some(s.into_owned()),
                ("when", jsonc_parser::JsonValue::String(s)) => when = Some(s.into_owned()),
                _ => {}
            }
        }
        let Some(key) = key else {
            return Err(KeymapError::InvalidJson(
                "keybinding entry missing string 'key'".to_owned(),
            ));
        };
        let Some(command) = command else {
            return Err(KeymapError::InvalidJson(
                "keybinding entry missing string 'command'".to_owned(),
            ));
        };
        out.push(KeybindingOverride { key, command, when });
    }
    Ok(out)
}

/// Mutates a `keybindings.json` JSONC array losslessly via `jsonc-parser` CST, preserving all
/// comments, blank lines, indentation, trailing commas, and unrelated entries byte-for-byte.
pub fn mutate_keybindings_jsonc(
    source: &str,
    mutation: &KeybindingMutation,
) -> Result<String, KeymapError> {
    let root = CstRootNode::parse(source, &jsonc_parse_options())
        .map_err(|e| KeymapError::InvalidJson(e.to_string()))?;

    let is_removal_only = matches!(
        mutation,
        KeybindingMutation::RemoveUserRule { .. } | KeybindingMutation::ResetCommand { .. }
    );
    let array = match root.value() {
        None => {
            if is_removal_only {
                return Ok(source.to_owned());
            }
            root.array_value_or_set()
        }
        Some(node) => node.as_array().ok_or_else(|| {
            KeymapError::InvalidJson("keybindings.json root must be a JSON array".to_owned())
        })?,
    };

    match mutation {
        KeybindingMutation::Add { key, command, when } => {
            array.append(build_entry_input(key, command, when.as_deref()));
        }
        KeybindingMutation::Update {
            match_key,
            match_command,
            new_key,
            new_when,
            clear_when,
        } => {
            let mut updated = false;
            for elem in array.elements().into_iter().rev() {
                let Some(obj) = elem.as_object() else { continue };
                let cmd_match = obj_string(&obj, "command").as_deref() == Some(match_command.as_str());
                let key_match = match_key
                    .as_deref()
                    .is_none_or(|k| obj_string(&obj, "key").is_some_and(|ok| ok.eq_ignore_ascii_case(k)));
                if cmd_match && key_match {
                    set_string_prop(&obj, "key", new_key);
                    if *clear_when {
                        if let Some(prop) = obj.get("when") {
                            prop.remove();
                        }
                    } else if let Some(w) = new_when.as_deref() {
                        if w.trim().is_empty() {
                            if let Some(prop) = obj.get("when") {
                                prop.remove();
                            }
                        } else {
                            set_string_prop(&obj, "when", w);
                        }
                    }
                    updated = true;
                    break;
                }
            }
            if !updated {
                let when_opt = if *clear_when { None } else { new_when.as_deref() };
                array.append(build_entry_input(new_key, match_command, when_opt));
            }
        }
        KeybindingMutation::UpdateWhen {
            match_key,
            match_command,
            new_when,
        } => {
            let trimmed_when = new_when.as_deref().map(str::trim).filter(|s| !s.is_empty());
            let mut updated = false;
            for elem in array.elements().into_iter().rev() {
                let Some(obj) = elem.as_object() else { continue };
                if obj_string(&obj, "command").as_deref() == Some(match_command.as_str())
                    && obj_string(&obj, "key").is_some_and(|k| k.eq_ignore_ascii_case(match_key))
                {
                    if let Some(w) = trimmed_when {
                        set_string_prop(&obj, "when", w);
                    } else if let Some(prop) = obj.get("when") {
                        prop.remove();
                    }
                    updated = true;
                    break;
                }
            }
            if !updated {
                array.append(build_entry_input(match_key, match_command, trimmed_when));
            }
        }
        KeybindingMutation::Unbind {
            key,
            command,
            when,
            unbind_lower_layer,
        } => {
            let neg_cmd = format!("-{command}");
            let mut already_negated = false;
            let elements: Vec<CstNode> = array.elements();
            for elem in elements {
                let Some(obj) = elem.as_object() else { continue };
                let Some(cmd) = obj_string(&obj, "command") else { continue };
                let Some(k) = obj_string(&obj, "key") else { continue };
                if k.eq_ignore_ascii_case(key) {
                    if cmd == *command {
                        obj.remove();
                    } else if cmd == neg_cmd {
                        already_negated = true;
                    }
                }
            }
            if *unbind_lower_layer && !already_negated {
                array.append(build_entry_input(key, &neg_cmd, when.as_deref()));
            }
        }
        KeybindingMutation::RemoveUserRule { key, command } => {
            let neg_cmd = format!("-{command}");
            for elem in array.elements() {
                let Some(obj) = elem.as_object() else { continue };
                let Some(cmd) = obj_string(&obj, "command") else { continue };
                let Some(k) = obj_string(&obj, "key") else { continue };
                if k.eq_ignore_ascii_case(key) && (cmd == *command || cmd == neg_cmd) {
                    obj.remove();
                }
            }
        }
        KeybindingMutation::ResetCommand { command } => {
            let neg_cmd = format!("-{command}");
            for elem in array.elements() {
                let Some(obj) = elem.as_object() else { continue };
                let Some(cmd) = obj_string(&obj, "command") else { continue };
                if cmd == *command || cmd == neg_cmd {
                    obj.remove();
                }
            }
        }
    }

    Ok(root.to_string())
}

fn build_entry_input(key: &str, command: &str, when: Option<&str>) -> CstInputValue {
    let mut fields = vec![
        ("key".to_owned(), CstInputValue::String(key.to_owned())),
        ("command".to_owned(), CstInputValue::String(command.to_owned())),
    ];
    if let Some(w) = when.map(str::trim).filter(|s| !s.is_empty()) {
        fields.push(("when".to_owned(), CstInputValue::String(w.to_owned())));
    }
    CstInputValue::Object(fields)
}

fn obj_string(obj: &CstObject, name: &str) -> Option<String> {
    obj.get(name)?
        .value()?
        .as_string_lit()?
        .decoded_value()
        .ok()
}

fn set_string_prop(obj: &CstObject, name: &str, value: &str) {
    let cst_val = CstInputValue::String(value.to_owned());
    if let Some(prop) = obj.get(name) {
        prop.set_value(cst_val);
    } else {
        obj.append(name, cst_val);
    }
}

/// Resolves `rscode`'s default user `keybindings.json` path
/// (`$XDG_CONFIG_HOME/rscode/keybindings.json` or OS config directory).
#[must_use]
pub fn default_user_keybindings_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("rscode").join("keybindings.json"));
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(|dir| PathBuf::from(dir).join("rscode").join("keybindings.json"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join(".config")
                    .join("rscode")
                    .join("keybindings.json")
            })
    }
}

/// Resolves the host VS Code user `keybindings.json` path for read-only import.
///
/// Never writes to VS Code's configuration directory.
#[must_use]
pub fn vscode_user_keybindings_path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("Code")
                    .join("User")
                    .join("keybindings.json")
            })
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(|dir| {
                PathBuf::from(dir)
                    .join("Code")
                    .join("User")
                    .join("keybindings.json")
            })
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return Some(
                PathBuf::from(xdg)
                    .join("Code")
                    .join("User")
                    .join("keybindings.json"),
            );
        }
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join(".config")
                    .join("Code")
                    .join("User")
                    .join("keybindings.json")
            })
    }
}

/// Reads and parses the host VS Code user `keybindings.json` strictly read-only.
///
/// Returns `Ok(None)` when the host VS Code keybindings file does not exist.
pub fn read_vscode_user_keybindings() -> Result<Option<Vec<KeybindingOverride>>, KeymapError> {
    let Some(path) = vscode_user_keybindings_path() else {
        return Ok(None);
    };
    if !path.is_file() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path).map_err(|e| KeymapError::InvalidJson(e.to_string()))?;
    parse_keybindings_jsonc(&raw).map(Some)
}
