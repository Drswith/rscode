//! `Configure Display Language` (`workbench.action.configureLocale`) QuickInput provider
//! (`ADR-0007` Decision B / `DRS-337`).
//!
//! Strictly reads the in-memory installed locale cache — **zero** disk I/O or JSONC parsing
//! inside `App::ui()`.

use rscode_workspace::nls::official_language_packs;

use crate::WorkbenchApp;
use crate::quick_input::{QuickInputAction, QuickInputItem};

/// Builds the candidate list for `QuickInputMode::ConfigureLocale`.
///
/// Displays:
/// 1. Built-in English (`en`)
/// 2. Currently active / cached installed language packs
/// 3. All 16 official `MS-CEINTL.vscode-language-pack-*` packs available on `open-vsx.org`
#[must_use]
pub fn configure_locale_items(app: &WorkbenchApp, needle_lower: &str) -> Vec<QuickInputItem> {
    let active = app.nls_catalog.locale();
    let installed = app.cached_installed_locales();
    let mut items = Vec::new();

    // 1. Built-in English entry
    let en_label = "en — English (Built-in)";
    let en_desc = if active == "en" {
        "Current display language"
    } else {
        "Built-in fallback"
    };
    if needle_lower.is_empty()
        || en_label.to_ascii_lowercase().contains(needle_lower)
        || en_desc.to_ascii_lowercase().contains(needle_lower)
    {
        items.push(
            QuickInputItem::new(
                en_label,
                en_desc,
                if active == "en" { "Active" } else { "" },
                QuickInputAction::SelectLocale {
                    locale: "en".to_owned(),
                    extension_id: None,
                    installed: true,
                },
            )
            .with_group("Installed"),
        );
    }

    // 2. Installed / active packs from official directory (memory-only check).
    for pack in official_language_packs() {
        let is_installed = installed.iter().any(|l| l == pack.locale);
        let is_active = active == pack.locale;
        if !is_installed && !is_active {
            continue;
        }
        let label = format!(
            "{} — {} ({})",
            pack.locale, pack.localized_name, pack.language_name
        );
        let hay = format!("{} {} {}", pack.locale, pack.localized_name, pack.language_name)
            .to_lowercase();
        if !needle_lower.is_empty() && !hay.contains(needle_lower) {
            continue;
        }
        let badge = if is_active { "Active" } else { "Installed" };
        items.push(
            QuickInputItem::new(
                label,
                pack.extension_id,
                badge,
                QuickInputAction::SelectLocale {
                    locale: pack.locale.to_owned(),
                    extension_id: Some(pack.extension_id.to_owned()),
                    installed: true,
                },
            )
            .with_group("Installed"),
        );
    }

    // 3. Uninstalled official Open VSX language packs.
    for pack in official_language_packs() {
        let is_installed = installed.iter().any(|l| l == pack.locale);
        let is_active = active == pack.locale;
        if is_installed || is_active {
            continue;
        }
        let label = format!(
            "{} — {} ({})",
            pack.locale, pack.localized_name, pack.language_name
        );
        let hay = format!(
            "{} {} {} {}",
            pack.locale, pack.localized_name, pack.language_name, pack.extension_id
        )
        .to_lowercase();
        if !needle_lower.is_empty() && !hay.contains(needle_lower) {
            continue;
        }
        items.push(
            QuickInputItem::new(
                label,
                format!("{} (open-vsx.org)", pack.extension_id),
                "Install",
                QuickInputAction::SelectLocale {
                    locale: pack.locale.to_owned(),
                    extension_id: Some(pack.extension_id.to_owned()),
                    installed: false,
                },
            )
            .with_group("Install Additional Languages (Open VSX)"),
        );
    }

    items
}
