//! 4-tier display locale resolution, OS tag normalization, and official Open VSX language packs.
//!
//! Determinism guarantee:
//! - [`resolve_desktop_locale`] applies the full 4-tier desktop chain:
//!   `CLI --locale > argv.json "locale" > OS preferred locale > "en"`.
//! - [`resolve_headless_locale`] intentionally ignores both `argv.json` and OS locale env vars
//!   so headless tests, snapshots, and visual audits always stay pinned to `"en"` unless
//!   explicitly configured.

use std::path::Path;

use super::argv::{default_argv_path, read_argv_locale};

/// Default fallback display locale.
pub const DEFAULT_LOCALE: &str = "en";

/// Provenance of the resolved display locale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocaleSource {
    /// Explicit CLI `--locale <tag>` argument (tier 1).
    CliArg,
    /// Persistent `~/.config/rscode/argv.json` `"locale"` setting (tier 2).
    ArgvJson,
    /// Host operating system preferred locale (tier 3).
    OsPreferred,
    /// Built-in default English fallback (tier 4).
    Default,
}

/// Normalized display locale tag together with the tier that selected it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedLocale {
    /// Canonical lowercase VS Code language ID (e.g. `"en"`, `"zh-cn"`, `"zh-tw"`, `"ja"`).
    pub tag: String,
    /// Source tier that produced [`Self::tag`].
    pub source: LocaleSource,
}

impl ResolvedLocale {
    /// Returns `true` when the active locale is English.
    #[must_use]
    pub fn is_english(&self) -> bool {
        self.tag == DEFAULT_LOCALE
    }
}

/// Metadata for one of the 16 official `open-vsx.org` `MS-CEINTL` language packs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfficialLanguagePack {
    /// Open VSX `<publisher>.<name>` identifier.
    pub extension_id: &'static str,
    /// Normalized VS Code `languageId`.
    pub locale: &'static str,
    /// English display name.
    pub language_name: &'static str,
    /// Native localized display label.
    pub localized_name: &'static str,
}

const OFFICIAL_LANGUAGE_PACKS: &[OfficialLanguagePack] = &[
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-zh-hans",
        locale: "zh-cn",
        language_name: "Chinese (Simplified)",
        localized_name: "中文(简体)",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-zh-hant",
        locale: "zh-tw",
        language_name: "Chinese (Traditional)",
        localized_name: "中文(繁體)",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-ja",
        locale: "ja",
        language_name: "Japanese",
        localized_name: "日本語",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-ko",
        locale: "ko",
        language_name: "Korean",
        localized_name: "한국어",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-de",
        locale: "de",
        language_name: "German",
        localized_name: "Deutsch",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-fr",
        locale: "fr",
        language_name: "French",
        localized_name: "Français",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-es",
        locale: "es",
        language_name: "Spanish",
        localized_name: "Español",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-ru",
        locale: "ru",
        language_name: "Russian",
        localized_name: "Русский",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-pt-br",
        locale: "pt-br",
        language_name: "Portuguese (Brazil)",
        localized_name: "Português (Brasil)",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-it",
        locale: "it",
        language_name: "Italian",
        localized_name: "Italiano",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-tr",
        locale: "tr",
        language_name: "Turkish",
        localized_name: "Türkçe",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-pl",
        locale: "pl",
        language_name: "Polish",
        localized_name: "Polski",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-cs",
        locale: "cs",
        language_name: "Czech",
        localized_name: "Čeština",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-hu",
        locale: "hu",
        language_name: "Hungarian",
        localized_name: "Magyar",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-bg",
        locale: "bg",
        language_name: "Bulgarian",
        localized_name: "Български",
    },
    OfficialLanguagePack {
        extension_id: "MS-CEINTL.vscode-language-pack-uk",
        locale: "uk",
        language_name: "Ukrainian",
        localized_name: "Українська",
    },
];

/// Returns the 16 official `open-vsx.org` `MS-CEINTL.vscode-language-pack-*` language packs.
#[must_use]
pub const fn official_language_packs() -> &'static [OfficialLanguagePack] {
    OFFICIAL_LANGUAGE_PACKS
}

/// Normalizes a POSIX, BCP-47, macOS, or Windows locale tag to a VS Code `languageId`.
///
/// Examples:
/// - `"zh-Hans-CN"` / `"zh_CN.UTF-8"` / `"zh-SG"` -> `"zh-cn"`
/// - `"zh-Hant-TW"` / `"zh_TW"` / `"zh-HK"` -> `"zh-tw"`
/// - `"ja_JP.UTF-8"` -> `"ja"`
/// - `"pt_BR"` -> `"pt-br"`
/// - `""` / `"C"` / `"POSIX"` -> `"en"`
#[must_use]
pub fn normalize_locale_tag(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return DEFAULT_LOCALE.to_owned();
    }
    // Strip POSIX encoding (`.UTF-8`) and modifier (`@euro`) suffixes.
    let without_encoding = trimmed.split(['.', '@']).next().unwrap_or(trimmed).trim();
    let normalized = without_encoding.replace('_', "-").to_ascii_lowercase();
    if normalized.is_empty() || matches!(normalized.as_str(), "c" | "posix") {
        return DEFAULT_LOCALE.to_owned();
    }

    if normalized == "zh"
        || normalized.starts_with("zh-hans")
        || normalized.starts_with("zh-cn")
        || normalized.starts_with("zh-sg")
    {
        return "zh-cn".to_owned();
    }
    if normalized.starts_with("zh-hant")
        || normalized.starts_with("zh-tw")
        || normalized.starts_with("zh-hk")
        || normalized.starts_with("zh-mo")
    {
        return "zh-tw".to_owned();
    }
    if normalized.starts_with("pt-br") {
        return "pt-br".to_owned();
    }

    let primary = normalized.split('-').next().unwrap_or(&normalized);
    if matches!(
        primary,
        "en" | "ja"
            | "ko"
            | "de"
            | "fr"
            | "es"
            | "ru"
            | "it"
            | "tr"
            | "pl"
            | "cs"
            | "hu"
            | "bg"
            | "uk"
    ) {
        return primary.to_owned();
    }

    normalized
}

/// Resolves the active locale from explicit tier inputs (`CLI > argv.json > OS > "en"`).
#[must_use]
pub fn resolve_locale_with_sources(
    cli_locale: Option<&str>,
    argv_locale: Option<&str>,
    os_locale: Option<&str>,
) -> ResolvedLocale {
    if let Some(tag) = cli_locale.map(str::trim).filter(|s| !s.is_empty()) {
        return ResolvedLocale {
            tag: normalize_locale_tag(tag),
            source: LocaleSource::CliArg,
        };
    }
    if let Some(tag) = argv_locale.map(str::trim).filter(|s| !s.is_empty()) {
        return ResolvedLocale {
            tag: normalize_locale_tag(tag),
            source: LocaleSource::ArgvJson,
        };
    }
    if let Some(tag) = os_locale.map(str::trim).filter(|s| !s.is_empty()) {
        return ResolvedLocale {
            tag: normalize_locale_tag(tag),
            source: LocaleSource::OsPreferred,
        };
    }
    ResolvedLocale {
        tag: DEFAULT_LOCALE.to_owned(),
        source: LocaleSource::Default,
    }
}

/// Reads the host OS preferred locale tag from standard environment variables without spawning
/// any subprocesses.
#[must_use]
pub fn detect_os_locale() -> Option<String> {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            let base = trimmed.split(['.', '@']).next().unwrap_or(trimmed);
            if !trimmed.is_empty()
                && !base.eq_ignore_ascii_case("c")
                && !base.eq_ignore_ascii_case("posix")
            {
                return Some(trimmed.to_owned());
            }
        }
    }
    if let Ok(list) = std::env::var("LANGUAGE") {
        for entry in list.split(':') {
            let trimmed = entry.trim();
            if !trimmed.is_empty()
                && !trimmed.eq_ignore_ascii_case("c")
                && !trimmed.eq_ignore_ascii_case("posix")
            {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// Resolves the display locale for interactive desktop sessions using the full 4-tier chain:
/// `cli_locale > argv.json "locale" > OS preferred locale > "en"`.
#[must_use]
pub fn resolve_desktop_locale(cli_locale: Option<&str>, argv_path: Option<&Path>) -> ResolvedLocale {
    if let Some(tag) = cli_locale.map(str::trim).filter(|s| !s.is_empty()) {
        return ResolvedLocale {
            tag: normalize_locale_tag(tag),
            source: LocaleSource::CliArg,
        };
    }
    let resolved_path = argv_path.map(Path::to_path_buf).or_else(default_argv_path);
    let argv_locale = resolved_path
        .as_deref()
        .and_then(|path| read_argv_locale(path).ok().flatten());
    let os_locale = detect_os_locale();
    resolve_locale_with_sources(None, argv_locale.as_deref(), os_locale.as_deref())
}

/// Resolves the display locale deterministically for headless tests, snapshots, and visual audits.
///
/// Never reads `~/.config/rscode/argv.json` or host OS locale environment variables so test runs
/// stay pinned to `"en"` unless explicitly requested.
#[must_use]
pub fn resolve_headless_locale(
    cli_locale: Option<&str>,
    explicit_locale: Option<&str>,
) -> ResolvedLocale {
    resolve_locale_with_sources(cli_locale, explicit_locale, None)
}
