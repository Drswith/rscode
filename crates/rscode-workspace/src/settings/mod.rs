//! Lossless JSONC CST settings engine, 3-tier honesty schema registry, and 4-layer cascade.
//!
//! Implements `ADR-0004` Decision B (`DRS-313`):
//! - [`cst`]: Byte-for-byte comment/whitespace/comma-preserving JSONC mutations via `jsonc-parser`.
//! - [`schema`]: Static [`SettingDescriptor`] catalog with 3-tier honesty gating
//!   ([`SettingSupportTier::WiredAndTested`], [`SettingSupportTier::PlannedUnwired`],
//!   [`SettingSupportTier::IgnoredPureCpu`]) plus `.vsix` `contributes.configuration` merging.
//! - [`cascade`]: Immutable [`ResolvedSettings`] snapshot across `Default -> User -> Workspace
//!   -> LanguageOverride` with strict [`SettingScope::Application`] security isolation.

pub mod cascade;
pub mod cst;
pub mod schema;
pub mod watcher;

pub use cascade::{
    DEFAULT_EDITOR_FONT_FAMILY, DEFAULT_MONO_FONT_SIZE, MultiRootSettings, ResolvedSettings,
    SecurityWarning, SettingsLayer, TypedSettingValue, default_user_settings_path,
    read_vscode_user_settings, vscode_user_settings_path,
};
pub use cst::{mutate_jsonc_setting, parse_jsonc_object, read_jsonc_setting};
pub use schema::{
    ExtensionConfigProperty, ExtensionConfigSchema, MergedSettingDescriptor, SETTING_DESCRIPTORS,
    SettingDescriptor, SettingScope, SettingSupportTier, SettingValueType, find_descriptor,
    is_application_scoped, is_window_scoped, merge_extension_configs, search_descriptors,
    tier_counts,
};
pub use watcher::{SettingsWatchEvent, SettingsWatcher};

use thiserror::Error;

/// Errors returned by JSONC CST parsing, mutation, and settings file loading.
#[derive(Debug, Error)]
pub enum SettingsError {
    /// Source text failed strict JSONC parsing or root was not a JSON object.
    #[error("invalid JSONC settings: {0}")]
    Parse(String),
    /// Caller supplied an empty JSON path to [`mutate_jsonc_setting`].
    #[error("settings JSON path must not be empty")]
    EmptyPath,
    /// A numeric literal could not be represented as a valid JSON number.
    #[error("invalid JSON number: {0}")]
    InvalidNumber(String),
    /// Filesystem I/O failure while reading settings files.
    #[error("settings I/O error: {0}")]
    Io(#[from] std::io::Error),
}
