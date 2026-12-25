//! Multi-select QuickInput picker items and action handler for external editor import (`DRS-338`).

use rscode_workspace::import::ImportAssetKind;

use crate::WorkbenchApp;
use crate::quick_input::{QuickInputAction, QuickInputItem};
use crate::settings_import::SettingsImportStep;

/// Interactive action emitted by rows inside `QuickInputMode::SettingsImport`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsImportAction {
    /// Select a discovered source editor profile by index and advance to asset selection.
    SelectSource(usize),
    /// Toggle one of the 5 importable asset categories.
    ToggleAsset(ImportAssetKind),
    /// Start background import with the currently selected source & categories.
    ConfirmImport,
    /// Return to source editor selection.
    BackToSources,
    /// Trigger a fresh background disk scan.
    RescanSources,
}

/// Builds rows for `QuickInputMode::SettingsImport` (zero disk I/O).
#[must_use]
pub fn settings_import_items(app: &WorkbenchApp) -> Vec<QuickInputItem> {
    let st = &app.settings_import;
    let needle = app.quick_input_query.trim().to_ascii_lowercase();

    match st.step {
        SettingsImportStep::Scanning => vec![QuickInputItem::new(
            "Scanning installed editors...",
            "Looking for VS Code, VS Code Insiders, Cursor, and VSCodium profiles",
            "",
            QuickInputAction::SettingsImport(SettingsImportAction::RescanSources),
        )],
        SettingsImportStep::SelectSource => {
            if st.sources.is_empty() {
                return vec![QuickInputItem::new(
                    "No VS Code, Cursor, or VSCodium installations found",
                    "Press Enter to scan again",
                    "Retry",
                    QuickInputAction::SettingsImport(SettingsImportAction::RescanSources),
                )];
            }
            st.sources
                .iter()
                .enumerate()
                .filter(|(_, src)| {
                    needle.is_empty()
                        || src.display_name.to_ascii_lowercase().contains(&needle)
                        || src.user_dir.to_string_lossy().to_ascii_lowercase().contains(&needle)
                })
                .map(|(idx, src)| {
                    QuickInputItem::new(
                        src.display_name,
                        src.detected_summary(),
                        "Select",
                        QuickInputAction::SettingsImport(SettingsImportAction::SelectSource(idx)),
                    )
                    .with_group("Detected Editors")
                })
                .collect()
        }
        SettingsImportStep::SelectAssets => {
            let mut items = Vec::with_capacity(7);
            let source_name = st
                .selected_source()
                .map_or("Editor", |s| s.display_name);

            for kind in ImportAssetKind::ALL {
                let checked = st.selection.is_enabled(kind);
                let prefix = if checked { "[x]" } else { "[ ]" };
                let label = format!("{prefix} {}", kind.label());
                if !needle.is_empty() && !label.to_ascii_lowercase().contains(&needle) {
                    continue;
                }
                let hint = if checked { "Space: Exclude" } else { "Space: Include" };
                let detail = asset_detail(st.selected_source(), kind);
                items.push(
                    QuickInputItem::new(
                        label,
                        detail,
                        hint,
                        QuickInputAction::SettingsImport(SettingsImportAction::ToggleAsset(kind)),
                    )
                    .with_group("Assets to Import"),
                );
            }

            items.push(
                QuickInputItem::new(
                    format!("Import Selected from {source_name}"),
                    if st.selection.any_enabled() {
                        "Run lossless background import (AI/telemetry/secrets excluded)"
                    } else {
                        "Select at least one asset category above"
                    },
                    "Enter",
                    QuickInputAction::SettingsImport(SettingsImportAction::ConfirmImport),
                )
                .with_group("Actions"),
            );
            items.push(
                QuickInputItem::new(
                    "Back to Editor List",
                    "Choose a different source editor",
                    "",
                    QuickInputAction::SettingsImport(SettingsImportAction::BackToSources),
                )
                .with_group("Actions"),
            );
            items
        }
    }
}

fn asset_detail(
    src: Option<&rscode_workspace::import::ExternalEditorSource>,
    kind: ImportAssetKind,
) -> &'static str {
    let Some(s) = src else {
        return "not found";
    };
    let present = match kind {
        ImportAssetKind::Settings => s.has_settings,
        ImportAssetKind::Keybindings => s.has_keybindings,
        ImportAssetKind::Snippets => s.has_snippets,
        ImportAssetKind::Extensions => s.has_extensions,
        ImportAssetKind::RecentsAndLayout => s.has_recents || s.has_settings,
    };
    if present {
        "detected"
    } else {
        "not found in source"
    }
}

/// Applies a [`SettingsImportAction`] inside the active QuickInput session.
pub fn apply_settings_import_action(app: &mut WorkbenchApp, action: SettingsImportAction) {
    match action {
        SettingsImportAction::SelectSource(idx) => {
            if idx < app.settings_import.sources.len() {
                app.settings_import.selected_source_idx = idx;
                app.settings_import.step = SettingsImportStep::SelectAssets;
                app.quick_input_query.clear();
                app.quick_input_selected = 0;
            }
        }
        SettingsImportAction::ToggleAsset(kind) => {
            app.settings_import.selection.toggle(kind);
        }
        SettingsImportAction::ConfirmImport => {
            if app.settings_import.selection.any_enabled() {
                app.close_quick_input(false);
                app.start_selected_settings_import();
            }
        }
        SettingsImportAction::BackToSources => {
            app.settings_import.step = SettingsImportStep::SelectSource;
            app.quick_input_query.clear();
            app.quick_input_selected = 0;
        }
        SettingsImportAction::RescanSources => {
            app.settings_import.step = SettingsImportStep::Scanning;
            app.trigger_settings_import_scan();
        }
    }
}
