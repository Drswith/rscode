//! Extraction helpers for VS Code `contributes.configuration` schemas in `.vsix` manifests.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// Single `contributes.configuration` section declared by a VS Code extension.
///
/// Per the VS Code manifest specification, `contributes.configuration` may be either
/// a single object or an array of objects.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigurationContribution {
    /// Optional section heading displayed in the Settings Editor.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional sort order among configuration sections.
    #[serde(default)]
    pub order: Option<i64>,
    /// Contributed setting definitions keyed by setting ID (e.g. `"rust-analyzer.check.command"`).
    #[serde(default)]
    pub properties: BTreeMap<String, ConfigurationProperty>,
}

/// JSON Schema subset describing a single contributed extension setting.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigurationProperty {
    /// JSON Schema type (`"boolean"`, `"string"`, `"integer"`, `"number"`, `"array"`, `"object"`,
    /// or an array of type strings).
    #[serde(rename = "type", default, deserialize_with = "deserialize_type_list")]
    pub value_types: Vec<String>,
    /// Default JSON value declared by the extension.
    #[serde(default)]
    pub default: Option<Value>,
    /// Plain-text description.
    #[serde(default)]
    pub description: Option<String>,
    /// Optional Markdown description (preferred over `description` when present).
    #[serde(default)]
    pub markdown_description: Option<String>,
    /// Optional enumerated allowed values.
    #[serde(rename = "enum", default)]
    pub enum_values: Vec<Value>,
    /// Optional descriptions corresponding to `enum_values`.
    #[serde(default)]
    pub enum_descriptions: Vec<String>,
    /// Optional numeric lower bound.
    #[serde(default)]
    pub minimum: Option<f64>,
    /// Optional numeric upper bound.
    #[serde(default)]
    pub maximum: Option<f64>,
    /// VS Code configuration scope (`"application"`, `"machine"`, `"window"`, `"resource"`,
    /// `"language-overridable"`, etc.).
    #[serde(default)]
    pub scope: Option<String>,
    /// Optional search tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Optional deprecation message.
    #[serde(default)]
    pub deprecation_message: Option<String>,
}

impl ConfigurationContribution {
    /// Substitutes `%key%` NLS placeholders in the section title and all property descriptions.
    pub fn substitute_nls(&mut self, replacer: &impl Fn(&str) -> String) {
        if let Some(title) = self.title.as_mut() {
            *title = replacer(title);
        }
        for prop in self.properties.values_mut() {
            prop.substitute_nls(replacer);
        }
    }
}

impl ConfigurationProperty {
    /// Returns the preferred human-readable description (Markdown fallback to plain text).
    #[must_use]
    pub fn effective_description(&self) -> &str {
        self.markdown_description
            .as_deref()
            .or(self.description.as_deref())
            .unwrap_or("")
    }

    /// Returns the primary JSON Schema type string when declared.
    #[must_use]
    pub fn primary_type(&self) -> Option<&str> {
        self.value_types.first().map(String::as_str)
    }

    /// Substitutes `%key%` NLS placeholders across description and deprecation text fields.
    pub fn substitute_nls(&mut self, replacer: &impl Fn(&str) -> String) {
        if let Some(desc) = self.description.as_mut() {
            *desc = replacer(desc);
        }
        if let Some(md) = self.markdown_description.as_mut() {
            *md = replacer(md);
        }
        for item in &mut self.enum_descriptions {
            *item = replacer(item);
        }
        if let Some(msg) = self.deprecation_message.as_mut() {
            *msg = replacer(msg);
        }
    }
}

/// Deserializes VS Code's `contributes.configuration`, which may be either a single object
/// or an array of objects (or `null` / omitted).
pub(crate) fn deserialize_configuration<'de, D>(
    deserializer: D,
) -> Result<Vec<ConfigurationContribution>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    match value {
        Value::Null => Ok(Vec::new()),
        Value::Object(_) => {
            let single: ConfigurationContribution =
                serde_json::from_value(value).map_err(serde::de::Error::custom)?;
            Ok(vec![single])
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                if item.is_object() {
                    let entry: ConfigurationContribution =
                        serde_json::from_value(item).map_err(serde::de::Error::custom)?;
                    out.push(entry);
                }
            }
            Ok(out)
        }
        _ => Ok(Vec::new()),
    }
}

fn deserialize_type_list<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    match value {
        Value::String(single) => Ok(vec![single]),
        Value::Array(arr) => Ok(arr
            .into_iter()
            .filter_map(|v| match v {
                Value::String(s) => Some(s),
                _ => None,
            })
            .collect()),
        _ => Ok(Vec::new()),
    }
}

/// Helper to extract `contributes.configuration` sections directly from raw JSONC `package.json`.
pub fn extract_configuration_contributions_jsonc(
    jsonc: &str,
) -> Result<Vec<ConfigurationContribution>, crate::VsixError> {
    let stripped = crate::archive::strip_jsonc_utf8(jsonc);
    let root: Value = serde_json::from_str(&stripped)?;
    let Some(config) = root.get("contributes").and_then(|c| c.get("configuration")) else {
        return Ok(Vec::new());
    };
    match config {
        Value::Object(_) => Ok(vec![serde_json::from_value(config.clone())?]),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                if item.is_object() {
                    out.push(serde_json::from_value(item.clone())?);
                }
            }
            Ok(out)
        }
        _ => Ok(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_extension_manifest_jsonc;
    use std::path::PathBuf;

    #[test]
    fn extracts_single_object_configuration_contribution() {
        let manifest = r#"{
            // comment allowed
            "publisher": "acme",
            "name": "demo",
            "version": "1.0.0",
            "contributes": {
                "configuration": {
                    "title": "Acme Demo",
                    "properties": {
                        "acme.enable": {
                            "type": "boolean",
                            "default": true,
                            "description": "Enable demo mode",
                            "scope": "language-overridable"
                        },
                        "acme.mode": {
                            "type": ["string", "null"],
                            "enum": ["fast", "strict"],
                            "markdownDescription": "Select **mode**."
                        }
                    }
                }
            }
        }"#;
        let pkg = parse_extension_manifest_jsonc(manifest, PathBuf::from("ext")).unwrap();
        assert_eq!(pkg.contributes.configuration.len(), 1);
        let cfg = &pkg.contributes.configuration[0];
        assert_eq!(cfg.title.as_deref(), Some("Acme Demo"));
        assert_eq!(cfg.properties["acme.enable"].primary_type(), Some("boolean"));
        assert_eq!(
            cfg.properties["acme.mode"].value_types,
            vec!["string", "null"]
        );
        assert_eq!(
            cfg.properties["acme.mode"].effective_description(),
            "Select **mode**."
        );
    }

    #[test]
    fn extracts_array_configuration_contributions() {
        let manifest = r#"{
            "publisher": "acme",
            "name": "multi",
            "version": "2.0.0",
            "contributes": {
                "configuration": [
                    { "title": "General", "properties": { "acme.a": { "type": "integer", "minimum": 1, "maximum": 10 } } },
                    { "title": "Advanced", "properties": { "acme.b": { "type": "string", "scope": "application" } } }
                ]
            }
        }"#;
        let configs = extract_configuration_contributions_jsonc(manifest).unwrap();
        assert_eq!(configs.len(), 2);
        assert_eq!(configs[0].properties["acme.a"].minimum, Some(1.0));
        assert_eq!(
            configs[1].properties["acme.b"].scope.as_deref(),
            Some("application")
        );
    }
}
