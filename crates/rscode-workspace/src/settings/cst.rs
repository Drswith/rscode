//! Lossless JSONC CST parser and targeted node mutator backed by `jsonc-parser` (`MIT`).
//!
//! Preserves all `//` line comments, `/* */` block comments, blank lines, indentation style,
//! trailing commas, and unrelated settings byte-for-byte across insert, update, and remove edits.

use std::str::FromStr;

use jsonc_parser::cst::{CstInputValue, CstObject, CstRootNode};
use jsonc_parser::{JsonValue, ParseOptions, parse_to_value};
use serde_json::{Map, Number, Value};

use super::SettingsError;

/// Strict JSONC parse options compatible with VS Code `settings.json` / `keybindings.json`.
///
/// Permits `//` and `/* */` comments and trailing commas while rejecting malformed syntax
/// (missing commas, unquoted keys, single-quoted strings, non-finite numbers).
pub(crate) fn jsonc_parse_options() -> ParseOptions {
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

/// Parses a JSONC document expected to contain a root object.
///
/// Empty, whitespace-only, or comment-only documents resolve cleanly to an empty map.
/// Non-object roots (arrays, strings, numbers, booleans, null) and syntax errors return
/// [`SettingsError::Parse`].
pub fn parse_jsonc_object(source: &str) -> Result<Map<String, Value>, SettingsError> {
    let parsed = parse_to_value(source, &jsonc_parse_options())
        .map_err(|err| SettingsError::Parse(err.to_string()))?;
    let Some(root) = parsed else {
        return Ok(Map::new());
    };
    match json_value_to_serde(root)? {
        Value::Object(map) => Ok(map),
        other => Err(SettingsError::Parse(format!(
            "expected root JSON object, found {}",
            value_kind_name(&other)
        ))),
    }
}

/// Reads the value stored at `json_path` inside a JSONC object without mutating it.
pub fn read_jsonc_setting(source: &str, json_path: &[&str]) -> Result<Option<Value>, SettingsError> {
    if json_path.is_empty() {
        return Err(SettingsError::EmptyPath);
    }
    let root = parse_jsonc_object(source)?;
    let mut current: Option<&Value> = root.get(json_path[0]);
    for segment in &json_path[1..] {
        current = current.and_then(Value::as_object).and_then(|obj| obj.get(*segment));
    }
    Ok(current.cloned())
}

/// Inserts, updates, or removes the property at `json_path` inside a JSONC document while
/// preserving comments, blank lines, indentation, trailing commas, and unrelated properties
/// byte-for-byte.
///
/// - When `value` is `Some(val)`, intermediate missing/non-object segments are converted to
///   objects and the target leaf is created or replaced in place. If the existing value already
///   equals `val`, the original `source` is returned verbatim.
/// - When `value` is `None`, the target leaf is removed if present; missing intermediate paths
///   or missing keys return `source` verbatim.
/// - Empty, whitespace-only, or comment-only documents accept inserts cleanly and ignore
///   removals without modification.
pub fn mutate_jsonc_setting(
    source: &str,
    json_path: &[&str],
    value: Option<&Value>,
) -> Result<String, SettingsError> {
    if json_path.is_empty() {
        return Err(SettingsError::EmptyPath);
    }

    let root = CstRootNode::parse(source, &jsonc_parse_options())
        .map_err(|err| SettingsError::Parse(err.to_string()))?;

    let existing_root_value = root.value();
    let root_obj = match existing_root_value {
        None => {
            if value.is_none() {
                return Ok(source.to_owned());
            }
            root.object_value_or_set()
        }
        Some(node) => node.as_object().ok_or_else(|| {
            SettingsError::Parse("settings root must be a JSON object".to_owned())
        })?,
    };

    let (parents, leaf_key) = json_path.split_at(json_path.len() - 1);
    let leaf_key = leaf_key[0];

    match value {
        Some(new_value) => {
            let existing = read_jsonc_setting(source, json_path)?;
            if existing.as_ref() == Some(new_value) {
                return Ok(source.to_owned());
            }

            let target_obj = ensure_parent_object(root_obj, parents);
            let cst_value = serde_to_cst_input(new_value);
            if let Some(prop) = target_obj.get(leaf_key) {
                prop.set_value(cst_value);
            } else {
                target_obj.append(leaf_key, cst_value);
            }
            Ok(root.to_string())
        }
        None => {
            let Some(target_obj) = find_parent_object(root_obj, parents) else {
                return Ok(source.to_owned());
            };
            let Some(prop) = target_obj.get(leaf_key) else {
                return Ok(source.to_owned());
            };
            prop.remove();
            Ok(root.to_string())
        }
    }
}

fn ensure_parent_object(root: CstObject, parents: &[&str]) -> CstObject {
    let mut current = root;
    for segment in parents {
        current = current.object_value_or_set(segment);
    }
    current
}

fn find_parent_object(root: CstObject, parents: &[&str]) -> Option<CstObject> {
    let mut current = root;
    for segment in parents {
        current = current.object_value(segment)?;
    }
    Some(current)
}

pub(crate) fn json_value_to_serde(value: JsonValue<'_>) -> Result<Value, SettingsError> {
    match value {
        JsonValue::Null => Ok(Value::Null),
        JsonValue::Boolean(b) => Ok(Value::Bool(b)),
        JsonValue::String(s) => Ok(Value::String(s.into_owned())),
        JsonValue::Number(raw) => {
            let num = Number::from_str(raw)
                .map_err(|err| SettingsError::InvalidNumber(format!("{raw}: {err}")))?;
            Ok(Value::Number(num))
        }
        JsonValue::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                out.push(json_value_to_serde(item)?);
            }
            Ok(Value::Array(out))
        }
        JsonValue::Object(obj) => {
            let mut out = Map::new();
            for (key, item) in obj {
                out.insert(key.into_owned(), json_value_to_serde(item)?);
            }
            Ok(Value::Object(out))
        }
    }
}

pub(crate) fn serde_to_cst_input(value: &Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(b) => CstInputValue::Bool(*b),
        Value::Number(n) => CstInputValue::Number(n.to_string()),
        Value::String(s) => CstInputValue::String(s.clone()),
        Value::Array(items) => {
            CstInputValue::Array(items.iter().map(serde_to_cst_input).collect())
        }
        Value::Object(map) => CstInputValue::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), serde_to_cst_input(v)))
                .collect(),
        ),
    }
}

fn value_kind_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
