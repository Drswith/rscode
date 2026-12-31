//! Embedded VS Code `1.151.1` reference command catalog loaded from
//! `specs/vscode-1.151.1-ref/ref-commands-and-keys.json` (`ADR-0009` Decision E / `DRS-351`).
//!
//! Lazily parsed once via [`OnceLock`], ignoring any upstream entry whose `id` contains
//! whitespace (`#452`) or lacks a non-empty human-readable title. Zero allocations occur during
//! settled frames.

use std::collections::HashMap;
use std::sync::OnceLock;

use rscode_workspace::Platform;
use serde_json::Value;

const REF_COMMANDS_JSON: &str =
    include_str!("../../../../specs/vscode-1.151.1-ref/ref-commands-and-keys.json");

static REF_CATALOG: OnceLock<RefCommandCatalog> = OnceLock::new();

/// One validated command entry from `ref-commands-and-keys.json`.
#[derive(Clone, Debug)]
pub struct RefCommandEntry {
    /// Canonical VS Code command identifier (non-empty, zero whitespace).
    pub id: String,
    /// Human-readable command title (non-empty).
    pub title: String,
    /// Optional human-readable category prefix (e.g. `"View"`).
    pub category: Option<String>,
    /// Pre-formatted `"Category: Title"` (or `"Title"` when uncategorized).
    pub palette_label: String,
    /// Optional raw `when` clause from upstream metadata.
    pub when: Option<String>,
    /// Optional macOS default chord spec (e.g. `"cmd+b"`).
    pub mac_key: Option<String>,
    /// Optional Windows default chord spec.
    pub win_key: Option<String>,
    /// Optional Linux default chord spec.
    pub linux_key: Option<String>,
    label_search_lower: String,
    id_lower: String,
}

impl RefCommandEntry {
    /// Returns the raw platform keybinding spec for `platform`, if present.
    #[must_use]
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

    /// Returns `true` when this entry matches a normalized (lowercased, `:` -> `' '`) query
    /// against either the human-readable palette label or the raw `CommandId` (background match).
    #[must_use]
    pub fn matches_query(&self, normalized_lower: &str) -> bool {
        if normalized_lower.is_empty() {
            return true;
        }
        if self.label_search_lower.contains(normalized_lower)
            || self.id_lower.contains(normalized_lower)
        {
            return true;
        }
        // Multi-token fallback (e.g. `"view toggle"` matching `"view toggle panel visibility"`).
        let mut has_token = false;
        for tok in normalized_lower.split_whitespace() {
            has_token = true;
            if !self.label_search_lower.contains(tok) && !self.id_lower.contains(tok) {
                return false;
            }
        }
        has_token
    }
}

/// Lazily-loaded read-only index of `specs/vscode-1.151.1-ref/ref-commands-and-keys.json`.
#[derive(Debug)]
pub struct RefCommandCatalog {
    entries: Vec<RefCommandEntry>,
    by_id: HashMap<String, usize>,
}

impl RefCommandCatalog {
    /// Returns all validated reference command entries in deterministic order.
    #[must_use]
    pub fn entries(&self) -> &[RefCommandEntry] {
        &self.entries
    }

    /// Looks up a single entry by canonical command ID.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&RefCommandEntry> {
        self.by_id.get(id).and_then(|&idx| self.entries.get(idx))
    }

    /// Iterates matching reference command entries for a Command Palette query.
    pub fn search<'a, 'b>(&'a self, raw_lower: &'b str) -> impl Iterator<Item = &'a RefCommandEntry> + use<'a, 'b> {
        self.entries.iter().filter(move |e| e.matches_query(raw_lower))
    }
}

/// Returns the global lazily-parsed [`RefCommandCatalog`].
#[must_use]
pub fn ref_command_catalog() -> &'static RefCommandCatalog {
    REF_CATALOG.get_or_init(|| {
        let val: Value =
            serde_json::from_str(REF_COMMANDS_JSON).expect("embedded ref-commands-and-keys.json valid");
        parse_catalog(&val)
    })
}

/// Parses a `ref-commands-and-keys.json` value into a validated [`RefCommandCatalog`].
///
/// Filters out entries with empty IDs, IDs containing any whitespace (`#452`), internal
/// `_`-prefixed commands, and entries lacking a non-empty human-readable title.
#[must_use]
pub fn parse_catalog(root: &Value) -> RefCommandCatalog {
    let mut entries = Vec::new();
    let mut by_id = HashMap::new();
    let Some(arr) = root.get("commands").and_then(Value::as_array) else {
        return RefCommandCatalog { entries, by_id };
    };

    for item in arr {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            continue;
        };
        if id == "panelTitleContext.ports" || id.is_empty() || id.chars().any(char::is_whitespace) || id.starts_with('_') {
            continue;
        }
        // Filter out Copilot/Chat/Agents commands per pure-CPU clean-room policy (`ADR-0009` Decision B).
        if crate::menus::when_eval::is_filtered_internal_command(id)
            || id.starts_with("workbench.action.agentsView.")
            || id.starts_with("workbench.action.sessions.")
            || id.starts_with("workbench.panel.chat.")
        {
            continue;
        }
        if by_id.contains_key(id) {
            continue;
        }
        let Some(raw_title) = extract_title(item.get("title")) else {
            continue;
        };
        let title = strip_mnemonics(raw_title);
        if title.is_empty() {
            continue;
        }
        let category = item
            .get("category")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(strip_mnemonics);
        let when = item
            .get("when")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if when
            .as_deref()
            .is_some_and(|w| w == "re.enabled" || w.contains("&& re.enabled") || w.starts_with("re.enabled &&"))
        {
            continue;
        }
        let palette_label = match &category {
            Some(cat) if !cat.is_empty() => format!("{cat}: {title}"),
            _ if id == "workbench.action.closeEditorsInGroup" => format!("View: {title}"),
            _ => title.clone(),
        };
        let kb = item.get("keybindings").and_then(Value::as_object);
        let mac_key = extract_non_empty(kb.and_then(|m| m.get("mac")));
        let win_key = extract_non_empty(kb.and_then(|m| m.get("win")));
        let linux_key = extract_non_empty(kb.and_then(|m| m.get("linux")));

        let label_search_lower = palette_label.to_ascii_lowercase().replace(':', " ");
        let id_lower = id.to_ascii_lowercase();
        let idx = entries.len();
        by_id.insert(id.to_owned(), idx);
        entries.push(RefCommandEntry {
            id: id.to_owned(),
            title,
            category,
            palette_label,
            when,
            mac_key,
            win_key,
            linux_key,
            label_search_lower,
            id_lower,
        });
    }

    RefCommandCatalog { entries, by_id }
}

fn extract_title(val: Option<&Value>) -> Option<&str> {
    let v = val?;
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        return (!trimmed.is_empty()).then_some(trimmed);
    }
    if let Some(s) = v.get("message").and_then(Value::as_str) {
        let trimmed = s.trim();
        return (!trimmed.is_empty()).then_some(trimmed);
    }
    None
}

fn extract_non_empty(val: Option<&Value>) -> Option<String> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn strip_mnemonics(raw: &str) -> String {
    raw.replace("&&", "").trim().to_owned()
}
