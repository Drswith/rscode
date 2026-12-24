//! VS Code `snippets/*.json` loader (`prefix`, `body`, `description`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use rscode_theme::strip_jsonc;
use serde::Deserialize;

use crate::VsixError;

/// A single snippet entry loaded from a VS Code `snippets/*.json` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetDefinition {
    /// Display name (the JSON object key).
    pub name: String,
    /// Trigger prefixes that expand this snippet.
    pub prefix: Vec<String>,
    /// Multi-line snippet template body joined with `\n`.
    pub body: String,
    /// Optional human-readable description.
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum StringOrVec {
    One(String),
    Many(Vec<String>),
}

impl StringOrVec {
    fn into_vec(self) -> Vec<String> {
        match self {
            Self::One(s) => vec![s],
            Self::Many(v) => v,
        }
    }

    fn into_body(self) -> String {
        match self {
            Self::One(s) => s,
            Self::Many(lines) => lines.join("\n"),
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawSnippetEntry {
    prefix: StringOrVec,
    body: StringOrVec,
    #[serde(default)]
    description: Option<StringOrVec>,
}

/// Parses a VS Code `snippets/*.json` (JSONC) document into sorted [`SnippetDefinition`]s.
pub fn load_snippets_jsonc(jsonc: &str) -> Result<Vec<SnippetDefinition>, VsixError> {
    let stripped = strip_jsonc(jsonc);
    let raw: BTreeMap<String, RawSnippetEntry> = serde_json::from_str(&stripped)?;
    let snippets = raw
        .into_iter()
        .map(|(name, entry)| SnippetDefinition {
            name,
            prefix: entry.prefix.into_vec(),
            body: entry.body.into_body(),
            description: entry.description.map(StringOrVec::into_body),
        })
        .collect();
    Ok(snippets)
}

/// Reads and parses a VS Code `snippets/*.json` file from disk.
pub fn load_snippets_path(path: &Path) -> Result<Vec<SnippetDefinition>, VsixError> {
    let raw = fs::read_to_string(path)?;
    load_snippets_jsonc(&raw)
}
