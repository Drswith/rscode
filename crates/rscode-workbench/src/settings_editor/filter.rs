//! Filter parsing and row builder for the table-driven `Settings Editor` (`DRS-315`).

use rscode_workspace::{
    MergedSettingDescriptor, ResolvedSettings, SETTING_DESCRIPTORS, SettingDescriptor,
    SettingScope, SettingSupportTier, SettingValueType,
};
use serde_json::Value;

use super::{
    ParsedSearchFilter, RowWidgetState, SettingsEditorRow, SettingsEditorState, SettingsScopeTab,
};

/// Top-level TOC labels from `settingsLayout.ts` `tocData` (1.151.1).
const SETTINGS_TOC: &[&str] = &[
    "Text Editor",
    "Workbench",
    "Window",
    "Chat",
    "Features",
    "Application",
    "Security",
    "Extensions",
];

pub(super) fn collect_categories() -> Vec<String> {
    SETTINGS_TOC.iter().map(|label| (*label).to_owned()).collect()
}

/// Maps a descriptor category onto the VS Code Settings TOC group (`settingsLayout.ts`).
pub(super) fn toc_group(category: &str, key: &str) -> &'static str {
    if key.starts_with("editor.")
        || key.starts_with("files.")
        || key.starts_with("diffEditor.")
        || key.starts_with("multiDiffEditor.")
    {
        return "Text Editor";
    }
    if key.starts_with("workbench.") || key.starts_with("breadcrumbs.") || key.starts_with("zenmode.")
    {
        return "Workbench";
    }
    if key.starts_with("window.") {
        return "Window";
    }
    if key.starts_with("chat.") || key.starts_with("inlineChat.") {
        return "Chat";
    }
    if key.starts_with("security.") {
        return "Security";
    }
    if key.starts_with("extensions.") {
        return "Extensions";
    }
    if key.starts_with("telemetry.")
        || key.starts_with("update.")
        || key.starts_with("settingsSync.")
        || key.starts_with("http.")
        || key.starts_with("application.")
    {
        return "Application";
    }
    match category {
        "Text Editor" | "Files" | "Diff Editor" => "Text Editor",
        "Workbench" | "Breadcrumbs" => "Workbench",
        "Window" => "Window",
        "Chat" => "Chat",
        "Security" => "Security",
        "Extensions" => "Extensions",
        "Telemetry" | "Update" | "Settings Sync" | "Webview" => "Application",
        _ => "Features",
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_rows(
    resolved: &ResolvedSettings,
    user_raw: &serde_json::Map<String, Value>,
    workspace_raw: &serde_json::Map<String, Value>,
    folder_raw: &serde_json::Map<String, Value>,
    ext_descriptors: &[MergedSettingDescriptor],
    scope: SettingsScopeTab,
    filter: &ParsedSearchFilter,
    selected_category: Option<&str>,
    highlighted_key: Option<&str>,
) -> Vec<SettingsEditorRow> {
    let mut rows = Vec::new();
    let lang = filter.lang_filter.as_deref();
    let reveal_unsupported = filter.include_unsupported || !filter.terms.is_empty();

    if filter.ext_filter.is_none() {
        for desc in SETTING_DESCRIPTORS {
            if let Some(cat) = selected_category
                && cat != toc_group(desc.category, desc.key)
            {
                continue;
            }
            match desc.tier {
                SettingSupportTier::WiredAndTested => {
                    if filter.include_unsupported && filter.terms.is_empty() && !filter.modified_only
                    {
                        continue;
                    }
                }
                SettingSupportTier::PlannedUnwired | SettingSupportTier::IgnoredPureCpu => {
                    if !reveal_unsupported {
                        continue;
                    }
                }
            }
            if lang.is_some() && desc.scope != SettingScope::LanguageOverridable {
                continue;
            }
            let modified = SettingsEditorState::is_modified_in_scope(
                user_raw,
                workspace_raw,
                folder_raw,
                scope,
                lang,
                desc.key,
            );
            if filter.modified_only && !modified {
                continue;
            }
            if !matches_terms_builtin(desc, &filter.terms) {
                continue;
            }
            rows.push(build_builtin_row(
                desc,
                resolved,
                scope,
                lang,
                modified,
                highlighted_key == Some(desc.key),
            ));
        }
        // formatActionsMultiple.ts registers editor.defaultFormatter; schema crate does not.
        const DF_KEY: &str = "editor.defaultFormatter";
        let df_visible = SETTING_DESCRIPTORS.iter().all(|d| d.key != DF_KEY)
            && selected_category.is_none_or(|cat| cat == toc_group("Text Editor", DF_KEY))
            && !(filter.include_unsupported && filter.terms.is_empty() && !filter.modified_only);
        if df_visible {
            let modified = SettingsEditorState::is_modified_in_scope(
                user_raw,
                workspace_raw,
                folder_raw,
                scope,
                lang,
                DF_KEY,
            );
            const TITLE: &str = "Default Formatter";
            const DESC: &str = "Defines a default formatter which takes precedence over all other formatter settings. Must be the identifier of an extension contributing a formatter.";
            let terms_ok = filter.terms.iter().all(|tok| {
                DF_KEY.contains(tok)
                    || TITLE.to_ascii_lowercase().contains(tok)
                    || DESC.to_ascii_lowercase().contains(tok)
                    || "editor".contains(tok)
                    || "text editor".contains(tok)
            });
            if (!filter.modified_only || modified) && terms_ok {
                rows.push(SettingsEditorRow {
                    key: DF_KEY.to_owned(),
                    category: "Text Editor".to_owned(),
                    display_category: "Editor".to_owned(),
                    title: TITLE.to_owned(),
                    description: DESC.to_owned(),
                    tier: SettingSupportTier::WiredAndTested,
                    scope: SettingScope::LanguageOverridable,
                    source_extension: None,
                    meta_label: match lang {
                        Some(l) => format!("[{l}] · Editor · {DF_KEY}"),
                        None => format!("Editor · {DF_KEY}"),
                    },
                    modified_in_active_scope: modified,
                    blocked_application_scope: false,
                    blocked_folder_scope: false,
                    highlighted: highlighted_key == Some(DF_KEY),
                    widget: RowWidgetState::Enum {
                        selected: 0,
                        options: vec![(0, "None")],
                    },
                });
            }
        }
    }

    let show_ext = filter.ext_filter.is_some()
        || selected_category == Some("Extensions")
        || filter.include_unsupported
        || !filter.terms.is_empty();
    if show_ext {
        for ext in ext_descriptors {
            if let Some(ext_q) = filter.ext_filter.as_deref()
                && !ext
                    .source_extension
                    .as_deref()
                    .is_some_and(|id| id.to_ascii_lowercase().contains(ext_q))
            {
                continue;
            }
            if lang.is_some() && ext.scope != SettingScope::LanguageOverridable {
                continue;
            }
            let modified = SettingsEditorState::is_modified_in_scope(
                user_raw,
                workspace_raw,
                folder_raw,
                scope,
                lang,
                &ext.key,
            );
            if filter.modified_only && !modified {
                continue;
            }
            if !matches_terms_owned(ext, &filter.terms) {
                continue;
            }
            let meta_label = match (&ext.source_extension, lang) {
                (Some(src), Some(l)) => format!("[{l}] · {src} · {}", ext.key),
                (Some(src), None) => format!("{src} · {}", ext.key),
                (None, Some(l)) => format!("[{l}] · {}", ext.key),
                (None, None) => ext.key.clone(),
            };
            rows.push(SettingsEditorRow {
                key: ext.key.clone(),
                category: ext.category.clone(),
                display_category: ext.category.clone(),
                title: ext.title.clone(),
                description: ext.description.clone(),
                tier: ext.tier,
                scope: ext.scope,
                source_extension: ext.source_extension.clone(),
                meta_label,
                modified_in_active_scope: modified,
                blocked_application_scope: scope == SettingsScopeTab::Workspace
                    && ext.scope == SettingScope::Application,
                blocked_folder_scope: scope == SettingsScopeTab::Folder
                    && matches!(ext.scope, SettingScope::Application | SettingScope::Window),
                highlighted: highlighted_key == Some(ext.key.as_str()),
                widget: RowWidgetState::ReadOnly,
            });
        }
    }

    // settingsLayout.ts getCommonlyUsedData skips entries outside the installed catalog.
    if selected_category.is_none() && !filter.has_query() {
        rows.sort_by_key(|r| common_rank(&r.key));
    }
    rows
}

pub(super) fn common_rank(key: &str) -> usize {
    const COMMON: &[&str] = &[
        "editor.fontSize", "editor.formatOnSave", "files.autoSave", "GitHub.copilot-chat.manageExtension",
        "editor.defaultFormatter", "editor.fontFamily", "editor.wordWrap", "chat.agent.maxRequests",
        "files.exclude", "workbench.colorTheme", "editor.tabSize", "editor.mouseWheelZoom", "editor.formatOnPaste",
    ];
    COMMON.iter().position(|&id| id == key).unwrap_or(usize::MAX)
}

pub(super) fn override_scope_label(
    scope: SettingsScopeTab,
    lang: Option<&str>,
    user_raw: &serde_json::Map<String, Value>,
    workspace_raw: &serde_json::Map<String, Value>,
    key: &str,
) -> Option<&'static str> {
    if lang.is_some() {
        return None;
    }
    // settingsTreeModels.ts: user target lists workspace overrides; workspace lists user.
    match scope {
        SettingsScopeTab::User if workspace_raw.contains_key(key) => Some("Workspace"),
        SettingsScopeTab::Workspace if user_raw.contains_key(key) => Some("User"),
        _ => None,
    }
}

fn build_builtin_row(
    desc: &SettingDescriptor,
    resolved: &ResolvedSettings,
    scope: SettingsScopeTab,
    lang: Option<&str>,
    modified: bool,
    highlighted: bool,
) -> SettingsEditorRow {
    let blocked_application_scope =
        scope == SettingsScopeTab::Workspace && desc.scope == SettingScope::Application;
    let blocked_folder_scope = scope == SettingsScopeTab::Folder
        && matches!(desc.scope, SettingScope::Application | SettingScope::Window);
    let meta_label = if let Some(l) = lang {
        format!("[{l}] · {} · {}", desc.category, desc.key)
    } else {
        format!("{} · {}", desc.category, desc.key)
    };
    let widget = if desc.tier != SettingSupportTier::WiredAndTested
        || blocked_application_scope
        || blocked_folder_scope
    {
        RowWidgetState::ReadOnly
    } else {
        let effective = resolved.effective_value(desc.key, lang);
        build_widget_state(desc.value_type, effective.as_ref(), desc.default_json)
    };
    let display_category = desc.display_category();
    // Some descriptor titles include their subgroup for standalone use.
    let title = display_category.rsplit_once(" › ")
        .and_then(|(_, group)| desc.title.strip_prefix(group))
        .and_then(|rest| rest.strip_prefix(' '))
        .unwrap_or(desc.title);
    SettingsEditorRow {
        key: desc.key.to_owned(),
        category: desc.category.to_owned(),
        display_category,
        title: title.to_owned(),
        description: desc.description.to_owned(),
        tier: desc.tier,
        scope: desc.scope,
        source_extension: None,
        meta_label,
        modified_in_active_scope: modified,
        blocked_application_scope,
        blocked_folder_scope,
        highlighted,
        widget,
    }
}

fn build_widget_state(
    ty: SettingValueType,
    effective: Option<&Value>,
    default_json: &str,
) -> RowWidgetState {
    let parsed_def = serde_json::from_str::<Value>(default_json).ok();
    let val = effective.or(parsed_def.as_ref());
    match ty {
        SettingValueType::Bool => {
            RowWidgetState::Bool(val.and_then(Value::as_bool).unwrap_or(false))
        }
        SettingValueType::Enum { options } => {
            let current = val.and_then(Value::as_str).unwrap_or_default();
            let selected = options.iter().position(|&o| o == current).unwrap_or(0);
            let pairs = options.iter().enumerate().map(|(i, &o)| (i, o)).collect();
            RowWidgetState::Enum {
                selected,
                options: pairs,
            }
        }
        SettingValueType::Int { min, max } => {
            let num = val.and_then(Value::as_i64).unwrap_or(0);
            RowWidgetState::Int {
                draft: num.to_string(),
                min,
                max,
                error: None,
            }
        }
        SettingValueType::Float { min, max } => {
            let num = val.and_then(Value::as_f64).unwrap_or(0.0);
            let draft = if num.fract() == 0.0 {
                format!("{num:.0}")
            } else {
                format!("{num}")
            };
            RowWidgetState::Float {
                draft,
                min,
                max,
                error: None,
            }
        }
        SettingValueType::String => RowWidgetState::String {
            draft: val
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        },
        SettingValueType::StringArray => {
            let items = val
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            RowWidgetState::StringArray {
                items,
                add_draft: String::new(),
            }
        }
        SettingValueType::Object => {
            let preview = val
                .and_then(|v| serde_json::to_string(v).ok())
                .unwrap_or_else(|| "{}".to_owned());
            RowWidgetState::Object { preview }
        }
    }
}

fn matches_terms_builtin(desc: &SettingDescriptor, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }
    terms.iter().all(|tok| {
        desc.key.to_ascii_lowercase().contains(tok)
            || desc.title.to_ascii_lowercase().contains(tok)
            || desc.description.to_ascii_lowercase().contains(tok)
            || desc.category.to_ascii_lowercase().contains(tok)
            || desc.tags.iter().any(|t| t.to_ascii_lowercase().contains(tok))
    })
}

fn matches_terms_owned(desc: &MergedSettingDescriptor, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }
    terms.iter().all(|tok| {
        desc.key.to_ascii_lowercase().contains(tok)
            || desc.title.to_ascii_lowercase().contains(tok)
            || desc.description.to_ascii_lowercase().contains(tok)
            || desc.category.to_ascii_lowercase().contains(tok)
            || desc
                .source_extension
                .as_deref()
                .is_some_and(|e| e.to_ascii_lowercase().contains(tok))
            || desc.tags.iter().any(|t| t.to_ascii_lowercase().contains(tok))
    })
}
