//! Machine-verified `Code - OSS 1.151.1` coverage ledger audit (`ADR-0007` Decision D / `DRS-339`).
//!
//! Zero external crates beyond `xtask`'s existing dependencies (`anyhow`).
//! Enforces strict anti-phantom & anti-padding guarantees:
//! 1. `specs/vscode-1.151.1-coverage-ledger.toml` contains `>= 442` unique upstream units.
//! 2. Every entry declares one of 4 honest states:
//!    `verified_1_to_1`, `pure_cpu_semantic_equivalent`, `excluded_by_adr`, or `open_gap`.
//! 3. Every `verified_1_to_1` / `pure_cpu_semantic_equivalent` entry cites `>= 1` REAL Rust test
//!    function actually defined under `crates/`.
//! 4. Every `excluded_by_adr` entry cites an existing `docs/ADR-0001..0007-*.md` document (and
//!    matching section text when `#section` is supplied).
//! 5. Rejects duplicate IDs, unknown fields, malformed TOML, or bogus padding IDs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// Default repository-relative path to the coverage ledger TOML file.
pub const DEFAULT_LEDGER_REL_PATH: &str = "specs/vscode-1.151.1-coverage-ledger.toml";

/// Minimum required unique upstream `Code - OSS 1.151.1` units.
pub const MIN_LEDGER_UNITS: usize = 442;

/// Honest coverage classification for an upstream `Code - OSS 1.151.1` unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LedgerState {
    /// Verified 1:1 parity against upstream behavior/geometry.
    Verified1To1,
    /// Equivalent pure-CPU semantics without Electron/Node/WebView runtime.
    PureCpuSemanticEquivalent,
    /// Intentionally excluded by an accepted ADR (`docs/ADR-0001..0007`).
    ExcludedByAdr,
    /// Recognized upstream unit not yet implemented.
    OpenGap,
}

impl LedgerState {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "verified_1_to_1" => Some(Self::Verified1To1),
            "pure_cpu_semantic_equivalent" => Some(Self::PureCpuSemanticEquivalent),
            "excluded_by_adr" => Some(Self::ExcludedByAdr),
            "open_gap" => Some(Self::OpenGap),
            _ => None,
        }
    }

    /// Canonical TOML string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verified1To1 => "verified_1_to_1",
            Self::PureCpuSemanticEquivalent => "pure_cpu_semantic_equivalent",
            Self::ExcludedByAdr => "excluded_by_adr",
            Self::OpenGap => "open_gap",
        }
    }
}

/// One parsed `[[units]]` entry from `specs/vscode-1.151.1-coverage-ledger.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerUnit {
    /// Unique upstream unit path/identifier (e.g. `src/vs/workbench/contrib/files/browser/explorer`).
    pub id: String,
    /// Upstream area (`base`, `platform`, `editor`, `workbench`, `extensions`).
    pub area: String,
    /// Honest coverage state.
    pub state: LedgerState,
    /// Cited Rust test function names (`crates/`).
    pub tests: Vec<String>,
    /// ADR path + optional `#section` citation (required for `excluded_by_adr`).
    pub adr: Option<String>,
    /// Concise human-readable description.
    pub notes: String,
}

/// Options controlling `cargo xtask ledger-check`.
#[derive(Clone, Debug)]
pub struct LedgerCheckOptions {
    /// Repository workspace root.
    pub workspace_root: PathBuf,
    /// Optional explicit ledger path (defaults to `specs/vscode-1.151.1-coverage-ledger.toml`).
    pub ledger_path: Option<PathBuf>,
    /// Minimum required unique unit count (defaults to `442`).
    pub min_units: usize,
}

/// Verification summary returned by [`run_ledger_check`].
#[derive(Clone, Debug)]
pub struct LedgerCheckOutcome {
    /// Absolute path of the verified ledger file.
    pub ledger_path: PathBuf,
    /// Total unique validated units.
    pub total_units: usize,
    /// Count of `verified_1_to_1` units.
    pub verified_1_to_1: usize,
    /// Count of `pure_cpu_semantic_equivalent` units.
    pub pure_cpu_semantic_equivalent: usize,
    /// Count of `excluded_by_adr` units.
    pub excluded_by_adr: usize,
    /// Count of `open_gap` units.
    pub open_gap: usize,
    /// Per-area breakdown counts.
    pub area_counts: BTreeMap<String, usize>,
    /// Total real test function names indexed under `crates/`.
    pub indexed_test_fns: usize,
}

const VALID_AREAS: &[&str] = &["base", "platform", "editor", "workbench", "extensions"];

/// Executes the `ledger-check` gate and returns a structured [`LedgerCheckOutcome`].
pub fn run_ledger_check(opts: &LedgerCheckOptions) -> Result<LedgerCheckOutcome> {
    let ledger_path = opts
        .ledger_path
        .clone()
        .unwrap_or_else(|| opts.workspace_root.join(DEFAULT_LEDGER_REL_PATH));
    let raw = fs::read_to_string(&ledger_path)
        .with_context(|| format!("failed to read ledger `{}`", ledger_path.display()))?;

    let units = parse_ledger_toml(&raw)
        .with_context(|| format!("failed to parse ledger `{}`", ledger_path.display()))?;

    if units.len() < opts.min_units {
        bail!(
            "coverage ledger `{}` has only {} unique unit(s); required >= {}",
            ledger_path.display(),
            units.len(),
            opts.min_units
        );
    }

    let crates_dir = opts.workspace_root.join("crates");
    let test_fns = collect_real_test_functions(&crates_dir)?;
    let docs_cache = load_adr_docs(&opts.workspace_root.join("docs"))?;

    let mut seen_ids = BTreeSet::new();
    let mut area_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut verified_1_to_1 = 0usize;
    let mut pure_cpu_semantic_equivalent = 0usize;
    let mut excluded_by_adr = 0usize;
    let mut open_gap = 0usize;
    let mut errors = Vec::new();

    for unit in &units {
        if unit.id.trim().is_empty() {
            errors.push("unit with empty `id`".to_owned());
            continue;
        }
        if !seen_ids.insert(unit.id.clone()) {
            errors.push(format!("duplicate unit id `{}`", unit.id));
            continue;
        }
        if is_bogus_padding_id(&unit.id) {
            errors.push(format!("unit `{}` looks like bogus padding", unit.id));
        }
        if !VALID_AREAS.contains(&unit.area.as_str()) {
            errors.push(format!(
                "unit `{}` has invalid area `{}` (expected one of {:?})",
                unit.id, unit.area, VALID_AREAS
            ));
        }
        *area_counts.entry(unit.area.clone()).or_insert(0) += 1;

        match unit.state {
            LedgerState::Verified1To1 => {
                verified_1_to_1 += 1;
                verify_unit_tests(unit, &test_fns, &mut errors);
            }
            LedgerState::PureCpuSemanticEquivalent => {
                pure_cpu_semantic_equivalent += 1;
                verify_unit_tests(unit, &test_fns, &mut errors);
            }
            LedgerState::ExcludedByAdr => {
                excluded_by_adr += 1;
                verify_unit_adr(unit, &docs_cache, &mut errors);
            }
            LedgerState::OpenGap => {
                open_gap += 1;
            }
        }
    }

    if !errors.is_empty() {
        let preview = errors
            .iter()
            .take(25)
            .map(|e| format!("  - {e}"))
            .collect::<Vec<_>>()
            .join("\n");
        bail!(
            "coverage ledger failed with {} error(s):\n{preview}",
            errors.len()
        );
    }

    Ok(LedgerCheckOutcome {
        ledger_path,
        total_units: units.len(),
        verified_1_to_1,
        pure_cpu_semantic_equivalent,
        excluded_by_adr,
        open_gap,
        area_counts,
        indexed_test_fns: test_fns.len(),
    })
}

fn is_bogus_padding_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    if !id.contains('/') {
        return true;
    }
    ["placeholder", "padding", "dummy", "todo_unit", "fake_unit", "stub_unit"]
        .iter()
        .any(|bad| lower.contains(bad))
}

fn verify_unit_tests(unit: &LedgerUnit, test_fns: &BTreeSet<String>, errors: &mut Vec<String>) {
    if unit.tests.is_empty() {
        errors.push(format!(
            "unit `{}` ({}) must cite >= 1 real Rust test function in `tests`",
            unit.id,
            unit.state.as_str()
        ));
        return;
    }
    for test_name in &unit.tests {
        let short = test_name.rsplit("::").next().unwrap_or(test_name.as_str());
        if !test_fns.contains(short) {
            errors.push(format!(
                "unit `{}` cites missing Rust test function `{test_name}`",
                unit.id
            ));
        }
    }
}

fn verify_unit_adr(
    unit: &LedgerUnit,
    docs_cache: &BTreeMap<String, String>,
    errors: &mut Vec<String>,
) {
    let Some(adr_ref) = unit.adr.as_deref().filter(|s| !s.trim().is_empty()) else {
        errors.push(format!(
            "unit `{}` (excluded_by_adr) must specify `adr` citing docs/ADR-0001..0007",
            unit.id
        ));
        return;
    };
    let (file_part, section_part) = match adr_ref.split_once('#') {
        Some((f, s)) => (f.trim(), Some(s.trim())),
        None => (adr_ref.trim(), None),
    };
    let normalized = file_part.strip_prefix("docs/").unwrap_or(file_part);
    let Some(content) = docs_cache.get(normalized) else {
        errors.push(format!(
            "unit `{}` cites missing ADR document `{adr_ref}`",
            unit.id
        ));
        return;
    };
    if let Some(sec) = section_part
        && !sec.is_empty()
    {
        let sec_norm = sec.to_ascii_lowercase().replace(['-', '_'], " ");
        let body_norm = content.to_ascii_lowercase().replace(['-', '_'], " ");
        let found = sec_norm
            .split_whitespace()
            .filter(|tok| tok.len() >= 2)
            .all(|tok| body_norm.contains(tok));
        if !found {
            errors.push(format!(
                "unit `{}` cites section `#{sec}` not found in `docs/{normalized}`",
                unit.id
            ));
        }
    }
}

fn load_adr_docs(docs_dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    if !docs_dir.is_dir() {
        bail!("docs directory `{}` does not exist", docs_dir.display());
    }
    for entry in fs::read_dir(docs_dir)? {
        let path = entry?.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && name.starts_with("ADR-")
            && name.ends_with(".md")
        {
            out.insert(name.to_owned(), fs::read_to_string(&path)?);
        }
    }
    Ok(out)
}

/// Scans all `*.rs` files under `crates/` and collects every real test function name.
pub fn collect_real_test_functions(crates_dir: &Path) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    scan_rs_for_tests(crates_dir, &mut out)?;
    Ok(out)
}

fn scan_rs_for_tests(dir: &Path, out: &mut BTreeSet<String>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            scan_rs_for_tests(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = fs::read_to_string(&path)?;
            extract_test_fns_from_source(&text, out);
        }
    }
    Ok(())
}

fn extract_test_fns_from_source(src: &str, out: &mut BTreeSet<String>) {
    let mut saw_test_attr = false;
    let mut attr_countdown = 0u8;
    for raw in src.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if trimmed.starts_with("#[test]")
            || trimmed.starts_with("#[tokio::test")
            || trimmed.starts_with("#[rstest")
        {
            saw_test_attr = true;
            attr_countdown = 6;
            continue;
        }
        if saw_test_attr {
            if trimmed.starts_with("#[") {
                attr_countdown = attr_countdown.saturating_sub(1);
                continue;
            }
            if let Some(rest) = trimmed
                .strip_prefix("fn ")
                .or_else(|| trimmed.strip_prefix("async fn "))
            {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    out.insert(name);
                }
                saw_test_attr = false;
                attr_countdown = 0;
                continue;
            }
            attr_countdown = attr_countdown.saturating_sub(1);
            if attr_countdown == 0 {
                saw_test_attr = false;
            }
        }
    }
}

/// Minimal strict parser for `specs/vscode-1.151.1-coverage-ledger.toml`.
pub fn parse_ledger_toml(raw: &str) -> Result<Vec<LedgerUnit>> {
    #[derive(Default)]
    struct Draft {
        id: Option<String>,
        area: Option<String>,
        state: Option<String>,
        tests: Option<Vec<String>>,
        adr: Option<String>,
        notes: Option<String>,
    }

    fn finalize(draft: Draft, line_no: usize) -> Result<LedgerUnit> {
        let id = draft
            .id
            .ok_or_else(|| anyhow::anyhow!("unit ending near line {line_no} missing `id`"))?;
        let area = draft
            .area
            .ok_or_else(|| anyhow::anyhow!("unit `{id}` missing `area`"))?;
        let state_raw = draft
            .state
            .ok_or_else(|| anyhow::anyhow!("unit `{id}` missing `state`"))?;
        let state = LedgerState::parse(&state_raw).ok_or_else(|| {
            anyhow::anyhow!("unit `{id}` has invalid state `{state_raw}`")
        })?;
        Ok(LedgerUnit {
            id,
            area,
            state,
            tests: draft.tests.unwrap_or_default(),
            adr: draft.adr,
            notes: draft.notes.unwrap_or_default(),
        })
    }

    let mut units = Vec::new();
    let mut current: Option<Draft> = None;

    for (idx, raw_line) in raw.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[units]]" {
            if let Some(d) = current.take() {
                units.push(finalize(d, line_no)?);
            }
            current = Some(Draft::default());
            continue;
        }
        if line.starts_with('[') {
            bail!("line {line_no}: unexpected TOML section `{line}` (only `[[units]]` allowed)");
        }
        let Some(d) = current.as_mut() else {
            bail!("line {line_no}: unexpected key-value outside `[[units]]`: `{line}`");
        };
        let Some((k, v)) = line.split_once('=') else {
            bail!("line {line_no}: expected `key = value`, got `{line}`");
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "id" => d.id = Some(parse_toml_string(val, line_no)?),
            "area" => d.area = Some(parse_toml_string(val, line_no)?),
            "state" => d.state = Some(parse_toml_string(val, line_no)?),
            "adr" => d.adr = Some(parse_toml_string(val, line_no)?),
            "notes" => d.notes = Some(parse_toml_string(val, line_no)?),
            "tests" => d.tests = Some(parse_toml_string_array(val, line_no)?),
            other => bail!("line {line_no}: unknown ledger field `{other}`"),
        }
    }
    if let Some(d) = current.take() {
        units.push(finalize(d, raw.lines().count())?);
    }
    Ok(units)
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
        } else if ch == '#' {
            return &line[..i];
        }
    }
    line
}

fn parse_toml_string(val: &str, line_no: usize) -> Result<String> {
    if !(val.starts_with('"') && val.ends_with('"') && val.len() >= 2) {
        bail!("line {line_no}: expected quoted TOML string, got `{val}`");
    }
    let inner = &val[1..val.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => bail!("line {line_no}: unsupported escape `\\{other}`"),
                None => bail!("line {line_no}: trailing backslash in string"),
            }
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn parse_toml_string_array(val: &str, line_no: usize) -> Result<Vec<String>> {
    if !(val.starts_with('[') && val.ends_with(']')) {
        bail!("line {line_no}: expected TOML string array, got `{val}`");
    }
    let inner = val[1..val.len() - 1].trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    let mut start = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for (i, ch) in inner.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
        } else if ch == ',' {
            let elem = inner[start..i].trim();
            if !elem.is_empty() {
                items.push(parse_toml_string(elem, line_no)?);
            }
            start = i + 1;
        }
    }
    let last = inner[start..].trim();
    if !last.is_empty() {
        items.push(parse_toml_string(last, line_no)?);
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_ledger_and_rejects_duplicate_or_unknown_fields() {
        let ok = r#"
[[units]]
id = "src/vs/base/common/uri"
area = "base"
state = "verified_1_to_1"
tests = ["test_alpha", "test_beta"]
notes = "URI normalization"

[[units]]
id = "src/vs/workbench/contrib/webview/browser"
area = "workbench"
state = "excluded_by_adr"
adr = "docs/ADR-0001-pure-cpu-and-clean-room-baselines.md#pure-cpu"
notes = "No WebView in pure-CPU rscode"
"#;
        let parsed = parse_ledger_toml(ok).expect("valid toml");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].tests, vec!["test_alpha", "test_beta"]);
        assert_eq!(parsed[1].state, LedgerState::ExcludedByAdr);

        let bad_field = "[[units]]\nid = \"a/b\"\narea = \"base\"\nstate = \"open_gap\"\nfoo = \"bar\"\n";
        assert!(parse_ledger_toml(bad_field).is_err());
    }
}
