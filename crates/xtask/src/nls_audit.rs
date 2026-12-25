//! Offline & live language-pack NLS binding audit gate (`ADR-0007` Decision B / `DRS-337`).
//!
//! Zero external crates beyond `xtask`'s existing dependencies (`serde_json`, `anyhow`).
//! Zero hardcoded machine-local paths; `--pack-dir` and `--vscode-nls-dir` are opt-in CLI flags.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

/// Default minimum coverage threshold (percentage `0.0..=100.0`).
pub const DEFAULT_MIN_NLS_COVERAGE: f64 = 95.0;

/// Options controlling `cargo xtask nls-audit`.
#[derive(Clone, Debug)]
pub struct NlsAuditOptions {
    /// Repository workspace root.
    pub workspace_root: PathBuf,
    /// Optional unpacked language pack directory (containing `translations/main.i18n.json`).
    pub pack_dir: Option<PathBuf>,
    /// Optional extracted upstream NLS metadata directory.
    pub vscode_nls_dir: Option<PathBuf>,
    /// Minimum required coverage percentage (`0.0..=100.0`, default `95.0`).
    pub min_coverage: f64,
}

/// Extracted `(module, key, default_en)` binding site.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NlsBindingSite {
    /// Upstream `Code - OSS` module path.
    pub module: String,
    /// Localization key within `module`.
    pub key: String,
    /// Plain English fallback literal.
    pub default_en: String,
}

/// Summary outcome returned by [`run_nls_audit`].
#[derive(Clone, Debug)]
pub struct NlsAuditOutcome {
    /// Number of default commands declared in `CommandRegistry`.
    pub total_commands: usize,
    /// Number of default commands bound to at least one `NlsKey`.
    pub bound_commands: usize,
    /// Number of menubar items/submenus scanned in `menubar/builders.rs`.
    pub total_menubar_items: usize,
    /// Number of menubar items/submenus bound to `NlsKey`.
    pub bound_menubar_items: usize,
    /// Unique `(module, key)` pairs declared across workspace & workbench NLS tables.
    pub unique_nls_keys: usize,
    /// Combined offline binding coverage percentage (`0.0..=100.0`).
    pub binding_coverage_pct: f64,
    /// Optional live dictionary hit count when `--pack-dir` was provided.
    pub pack_hits: Option<usize>,
    /// Optional live dictionary miss list when `--pack-dir` was provided.
    pub pack_misses: Vec<NlsBindingSite>,
    /// Optional live dictionary hit percentage when `--pack-dir` was provided.
    pub pack_hit_pct: Option<f64>,
    /// Optional `--vscode-nls-dir` validation count.
    pub vscode_nls_hits: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct RawMainI18n {
    #[serde(default)]
    contents: BTreeMap<String, BTreeMap<String, String>>,
}

/// Executes the `nls-audit` gate and returns a structured [`NlsAuditOutcome`].
pub fn run_nls_audit(opts: &NlsAuditOptions) -> Result<NlsAuditOutcome> {
    let commands_rs = opts
        .workspace_root
        .join("crates/rscode-workspace/src/commands.rs");
    let cmd_bindings_rs = opts
        .workspace_root
        .join("crates/rscode-workspace/src/nls/command_bindings.rs");
    let wb_keys_rs = opts
        .workspace_root
        .join("crates/rscode-workbench/src/nls/keys.rs");
    let menubar_builders_rs = opts
        .workspace_root
        .join("crates/rscode-workbench/src/menubar/builders.rs");

    let commands_src = fs::read_to_string(&commands_rs)
        .with_context(|| format!("failed to read `{}`", commands_rs.display()))?;
    let cmd_bindings_src = fs::read_to_string(&cmd_bindings_rs)
        .with_context(|| format!("failed to read `{}`", cmd_bindings_rs.display()))?;
    let wb_keys_src = fs::read_to_string(&wb_keys_rs)
        .with_context(|| format!("failed to read `{}`", wb_keys_rs.display()))?;
    let menubar_src = fs::read_to_string(&menubar_builders_rs)
        .with_context(|| format!("failed to read `{}`", menubar_builders_rs.display()))?;

    let declared_cmds = extract_declared_commands(&commands_src);
    let bound_cmds = extract_bound_commands(&cmd_bindings_src);
    let bound_cmd_count = declared_cmds.intersection(&bound_cmds).count();

    let (bound_menu, total_menu) = count_menubar_nls_coverage(&menubar_src);

    let mut unique_sites: BTreeMap<(String, String), NlsBindingSite> = BTreeMap::new();
    for site in extract_nls_sites(&cmd_bindings_src)
        .into_iter()
        .chain(extract_nls_sites(&wb_keys_src))
    {
        unique_sites
            .entry((site.module.clone(), site.key.clone()))
            .or_insert(site);
    }

    let total_sites = declared_cmds.len() + total_menu;
    let bound_sites = bound_cmd_count + bound_menu;
    let binding_coverage_pct = if total_sites == 0 {
        100.0
    } else {
        (bound_sites as f64 / total_sites as f64) * 100.0
    };

    let mut pack_hits = None;
    let mut pack_misses = Vec::new();
    let mut pack_hit_pct = None;
    if let Some(pack_dir) = &opts.pack_dir {
        let dict = load_main_i18n_from_pack_dir(pack_dir)?;
        let mut hits = 0usize;
        for site in unique_sites.values() {
            if dict
                .get(&site.module)
                .is_some_and(|m| m.contains_key(&site.key))
            {
                hits += 1;
            } else {
                pack_misses.push(site.clone());
            }
        }
        let pct = if unique_sites.is_empty() {
            100.0
        } else {
            (hits as f64 / unique_sites.len() as f64) * 100.0
        };
        pack_hits = Some(hits);
        pack_hit_pct = Some(pct);
    }

    let vscode_nls_hits = if let Some(dir) = &opts.vscode_nls_dir {
        Some(count_vscode_nls_hits(dir, unique_sites.values())?)
    } else {
        None
    };

    let outcome = NlsAuditOutcome {
        total_commands: declared_cmds.len(),
        bound_commands: bound_cmd_count,
        total_menubar_items: total_menu,
        bound_menubar_items: bound_menu,
        unique_nls_keys: unique_sites.len(),
        binding_coverage_pct,
        pack_hits,
        pack_misses,
        pack_hit_pct,
        vscode_nls_hits,
    };

    if binding_coverage_pct < opts.min_coverage {
        bail!(
            "NLS binding coverage {:.1}% is below minimum {:.1}% (commands: {}/{}, menubar: {}/{})",
            binding_coverage_pct,
            opts.min_coverage,
            bound_cmd_count,
            declared_cmds.len(),
            bound_menu,
            total_menu,
        );
    }
    if let Some(pct) = outcome.pack_hit_pct
        && pct < opts.min_coverage
    {
        let preview: Vec<String> = outcome
            .pack_misses
            .iter()
            .take(12)
            .map(|s| format!("  - {} :: {} ({:?})", s.module, s.key, s.default_en))
            .collect();
        bail!(
            "Language pack NLS hit rate {:.1}% ({}/{}) is below minimum {:.1}%.\nMissing keys:\n{}",
            pct,
            outcome.pack_hits.unwrap_or(0),
            outcome.unique_nls_keys,
            opts.min_coverage,
            preview.join("\n"),
        );
    }

    Ok(outcome)
}

fn load_main_i18n_from_pack_dir(pack_dir: &Path) -> Result<BTreeMap<String, BTreeMap<String, String>>> {
    let candidates = [
        pack_dir.join("translations/main.i18n.json"),
        pack_dir.join("extension/translations/main.i18n.json"),
    ];
    let path = candidates
        .iter()
        .find(|p| p.is_file())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "no `translations/main.i18n.json` found under `{}`",
                pack_dir.display()
            )
        })?;
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read `{}`", path.display()))?;
    let parsed: RawMainI18n = serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse `{}`", path.display()))?;
    Ok(parsed.contents)
}

fn count_vscode_nls_hits<'a>(
    dir: &Path,
    sites: impl Iterator<Item = &'a NlsBindingSite>,
) -> Result<usize> {
    let mut keys_text = String::new();
    if dir.is_file() {
        keys_text = fs::read_to_string(dir)?;
    } else if dir.is_dir() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "json") {
                keys_text.push_str(&fs::read_to_string(&path)?);
                keys_text.push('\n');
            }
        }
    } else {
        bail!("--vscode-nls-dir `{}` does not exist", dir.display());
    }
    Ok(sites.filter(|s| keys_text.contains(&s.key)).count())
}

fn extract_declared_commands(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(start) = src.find("fn with_vscode_defaults") else {
        return out;
    };
    let slice = &src[start..];
    let end = slice
        .find("fn install_default_nls_bindings")
        .unwrap_or(slice.len());
    for line in slice[..end].lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("id: CommandId::") {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                out.insert(name);
            }
        }
    }
    out
}

fn extract_bound_commands(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in src.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("(CommandId::") {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                out.insert(name);
            }
        }
    }
    out
}

fn count_menubar_nls_coverage(src: &str) -> (usize, usize) {
    let mut bound = 0usize;
    let mut total = 0usize;
    for line in src.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with("fn ") {
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("cmd_item(ctx, ")
            .or_else(|| trimmed.strip_prefix("custom_item("))
        {
            total += 1;
            if rest.starts_with("t(nk::") {
                bound += 1;
            }
        } else if let Some(idx) = trimmed.find("label: ")
            && trimmed.contains("Submenu")
        {
            total += 1;
            if trimmed[idx + 7..].starts_with("t(nk::") {
                bound += 1;
            }
        }
    }
    (bound, total)
}

fn extract_nls_sites(src: &str) -> Vec<NlsBindingSite> {
    let mut out = Vec::new();
    for marker in ["NlsKey::new(", "k("] {
        let mut cursor = 0;
        while let Some(rel) = src[cursor..].find(marker) {
            let start = cursor + rel + marker.len();
            cursor = start;
            // Ensure `k(` isn't matching the tail of an identifier like `check(`.
            if marker == "k("
                && rel > 0
                && src[cursor - marker.len() - 1..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                continue;
            }
            let Some(end_rel) = src[start..].find(')') else {
                break;
            };
            let args_str = &src[start..start + end_rel];
            let lits = extract_quoted_literals(args_str);
            if lits.len() >= 3 {
                out.push(NlsBindingSite {
                    module: lits[0].clone(),
                    key: lits[1].clone(),
                    default_en: lits[2].clone(),
                });
            }
        }
    }
    out
}

fn extract_quoted_literals(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut buf = String::new();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(esc) = chars.next() {
                    buf.push(esc);
                }
                continue;
            }
            if c == '"' {
                break;
            }
            buf.push(c);
        }
        out.push(buf);
    }
    out
}
