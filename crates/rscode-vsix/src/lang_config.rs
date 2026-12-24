//! VS Code `language-configuration.json` parser (comments, brackets, auto-closing/surrounding pairs).

use std::fs;
use std::path::Path;

use rscode_theme::strip_jsonc;
use serde::{Deserialize, Serialize};

use crate::VsixError;

/// Line and block comment delimiters declared in `language-configuration.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentRule {
    /// Single-line comment prefix (e.g. `"//"`, `"#"`).
    #[serde(default)]
    pub line_comment: Option<String>,
    /// Block comment `(open, close)` delimiters (e.g. `("/*", "*/")`).
    #[serde(default)]
    pub block_comment: Option<(String, String)>,
}

/// Auto-closing or surrounding delimiter pair (`["{", "}"]` or `{ "open": "{", "close": "}" }`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoClosingPair {
    /// Opening delimiter string.
    pub open: String,
    /// Closing delimiter string.
    pub close: String,
    /// Optional syntax contexts where auto-closing is suppressed (e.g. `["string", "comment"]`).
    #[serde(default)]
    pub not_in: Vec<String>,
}

/// Parsed VS Code `language-configuration.json` document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LanguageConfiguration {
    /// Comment toggle rules.
    pub comments: CommentRule,
    /// Matching bracket pairs for highlighting and indentation.
    pub brackets: Vec<(String, String)>,
    /// Pairs inserted automatically when typing the opening delimiter.
    pub auto_closing_pairs: Vec<AutoClosingPair>,
    /// Pairs wrapping an active selection when typing the opening delimiter.
    pub surrounding_pairs: Vec<AutoClosingPair>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawPairEntry {
    Tuple((String, String)),
    Object {
        open: String,
        close: String,
        #[serde(default, rename = "notIn")]
        not_in: Vec<String>,
    },
}

impl RawPairEntry {
    fn into_pair(self) -> AutoClosingPair {
        match self {
            Self::Tuple((open, close)) => AutoClosingPair {
                open,
                close,
                not_in: Vec::new(),
            },
            Self::Object {
                open,
                close,
                not_in,
            } => AutoClosingPair {
                open,
                close,
                not_in,
            },
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLanguageConfiguration {
    #[serde(default)]
    comments: CommentRule,
    #[serde(default)]
    brackets: Vec<(String, String)>,
    #[serde(default)]
    auto_closing_pairs: Vec<RawPairEntry>,
    #[serde(default)]
    surrounding_pairs: Vec<RawPairEntry>,
}

/// Parses a `language-configuration.json` (JSONC) string into [`LanguageConfiguration`].
pub fn load_language_configuration_jsonc(jsonc: &str) -> Result<LanguageConfiguration, VsixError> {
    let stripped = strip_jsonc(jsonc);
    let raw: RawLanguageConfiguration = serde_json::from_str(&stripped)?;
    Ok(LanguageConfiguration {
        comments: raw.comments,
        brackets: raw.brackets,
        auto_closing_pairs: raw
            .auto_closing_pairs
            .into_iter()
            .map(RawPairEntry::into_pair)
            .collect(),
        surrounding_pairs: raw
            .surrounding_pairs
            .into_iter()
            .map(RawPairEntry::into_pair)
            .collect(),
    })
}

/// Reads and parses a `language-configuration.json` file from disk.
pub fn load_language_configuration_path(path: &Path) -> Result<LanguageConfiguration, VsixError> {
    let raw = fs::read_to_string(path)?;
    load_language_configuration_jsonc(&raw)
}
