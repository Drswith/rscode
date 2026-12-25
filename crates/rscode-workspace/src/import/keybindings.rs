//! Idempotent lossless JSONC CST `keybindings.json` merger.
//!
//! Preserves comments when target is empty, filters proprietary AI/Copilot/Cursor commands,
//! preserves `-command` unbinding tombstones, and guarantees repeating the import adds `0`
//! duplicate entries.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use jsonc_parser::ParseOptions;
use jsonc_parser::cst::CstRootNode;

use crate::import::AssetReport;
use crate::import::settings::write_atomic;
use crate::keymap::{
    KeybindingMutation, KeybindingOverride, KeymapError, mutate_keybindings_jsonc,
    parse_keybindings_jsonc,
};

/// Command prefixes belonging to AI/Copilot/Cursor-proprietary extensions that are skipped.
const EXCLUDED_COMMAND_PREFIXES: &[&str] = &[
    "github.copilot.",
    "cursor.",
    "cursorai.",
    "composer.",
    "aipopup.",
    "aichat.",
    "tabnine.",
    "codeium.",
    "windsurf.",
    "cody.",
    "inlineChat.",
    "workbench.action.chat.",
];

/// Returns `true` if `command` (or its `-command` unbinding) targets an excluded proprietary command.
#[must_use]
pub fn is_excluded_keybinding_command(command: &str) -> bool {
    let base = command.trim().strip_prefix('-').unwrap_or(command.trim());
    EXCLUDED_COMMAND_PREFIXES
        .iter()
        .any(|prefix| base.starts_with(prefix))
}

/// Result of merging a source `keybindings.json` JSONC array into a target document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeybindingsMergeOutput {
    /// Merged JSONC text.
    pub merged_jsonc: String,
    /// Per-asset summary counts.
    pub report: AssetReport,
    /// `true` when `merged_jsonc` differs from `target_jsonc`.
    pub changed: bool,
}

fn dedup_key(entry: &KeybindingOverride) -> (String, String, String) {
    let when_norm = entry
        .when
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    (
        entry.key.trim().to_ascii_lowercase(),
        entry.command.trim().to_owned(),
        when_norm,
    )
}

fn keybindings_parse_options() -> ParseOptions {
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

/// Merges `source_jsonc` into `target_jsonc` with full deduplication and comment preservation.
///
/// - When `target_jsonc` is absent or empty, excluded and duplicate entries are stripped directly
///   from the parsed source CST so leading/inline comments are preserved verbatim.
/// - When `target_jsonc` already has entries, only unseen non-excluded bindings (including
///   `-command` unbindings) are appended via [`mutate_keybindings_jsonc`].
/// - Repeating the import always adds `0` duplicates and leaves `changed == false`.
pub fn merge_keybindings_jsonc(
    source_jsonc: &str,
    target_jsonc: Option<&str>,
) -> Result<KeybindingsMergeOutput, KeymapError> {
    let source_entries = parse_keybindings_jsonc(source_jsonc)?;
    let target_raw = target_jsonc.unwrap_or("");
    let target_entries = parse_keybindings_jsonc(target_raw)?;
    let mut report = AssetReport::default();

    if target_entries.is_empty() && target_raw.trim().is_empty() {
        let root = CstRootNode::parse(source_jsonc, &keybindings_parse_options())
            .map_err(|e| KeymapError::InvalidJson(e.to_string()))?;
        let mut seen = HashSet::new();
        let mut filtered_ai = 0usize;
        let mut deduped = 0usize;

        if let Some(arr) = root.value().and_then(|v| v.as_array()) {
            let elements = arr.elements();
            for (entry, elem) in source_entries.iter().zip(elements) {
                if is_excluded_keybinding_command(&entry.command) {
                    elem.remove();
                    filtered_ai += 1;
                    report.skipped += 1;
                    continue;
                }
                if !seen.insert(dedup_key(entry)) {
                    elem.remove();
                    deduped += 1;
                    report.skipped += 1;
                    continue;
                }
                report.imported += 1;
            }
        }

        if filtered_ai > 0 {
            report
                .details
                .push(format!("Filtered {filtered_ai} proprietary AI keybinding(s)"));
        }
        if deduped > 0 {
            report
                .details
                .push(format!("Deduplicated {deduped} duplicate keybinding(s)"));
        }
        let merged_jsonc = root.to_string();
        let changed = target_jsonc.is_none() || merged_jsonc != target_raw;
        return Ok(KeybindingsMergeOutput {
            merged_jsonc,
            report,
            changed,
        });
    }

    let mut seen: HashSet<(String, String, String)> =
        target_entries.iter().map(dedup_key).collect();
    let mut merged = target_raw.to_owned();
    let mut filtered_ai = 0usize;
    let mut dup_count = 0usize;

    for entry in &source_entries {
        if is_excluded_keybinding_command(&entry.command) {
            filtered_ai += 1;
            report.skipped += 1;
            continue;
        }
        if !seen.insert(dedup_key(entry)) {
            dup_count += 1;
            report.skipped += 1;
            continue;
        }
        merged = mutate_keybindings_jsonc(
            &merged,
            &KeybindingMutation::Add {
                key: entry.key.clone(),
                command: entry.command.clone(),
                when: entry.when.clone(),
            },
        )?;
        report.imported += 1;
    }

    if dup_count > 0 {
        report
            .details
            .push(format!("Skipped {dup_count} duplicate keybinding(s)"));
    }
    if filtered_ai > 0 {
        report
            .details
            .push(format!("Filtered {filtered_ai} proprietary AI keybinding(s)"));
    }
    let changed = merged != target_raw;
    Ok(KeybindingsMergeOutput {
        merged_jsonc: merged,
        report,
        changed,
    })
}

/// Reads `source_path`, merges into `target_path` losslessly, and writes atomically if changed.
pub fn merge_keybindings_files(
    source_path: &Path,
    target_path: &Path,
) -> Result<KeybindingsMergeOutput, KeymapError> {
    let source_raw = fs::read_to_string(source_path)
        .map_err(|e| KeymapError::InvalidJson(format!("failed to read source keybindings: {e}")))?;
    let target_raw = if target_path.is_file() {
        Some(fs::read_to_string(target_path).map_err(|e| {
            KeymapError::InvalidJson(format!("failed to read target keybindings: {e}"))
        })?)
    } else {
        None
    };
    let out = merge_keybindings_jsonc(&source_raw, target_raw.as_deref())?;
    if out.changed {
        write_atomic(target_path, &out.merged_jsonc)
            .map_err(|e| KeymapError::InvalidJson(format!("failed to write keybindings: {e}")))?;
    }
    Ok(out)
}
