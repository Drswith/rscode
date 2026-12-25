//! Headless NLS catalog, 4-tier locale resolution, lossless `argv.json` CST access, and
//! official Open VSX language pack directory (`ADR-0007` Decision A / `DRS-336`).

pub mod argv;
pub mod catalog;
pub(crate) mod command_bindings;
pub mod locale;

pub use argv::{
    default_argv_path, read_argv_locale, read_argv_locale_str, write_argv_locale,
    write_argv_locale_str,
};
pub use catalog::{NlsCatalog, NlsCatalogBuilder, NlsKey, format_template, parse_mnemonic};
pub use locale::{
    DEFAULT_LOCALE, LocaleSource, OfficialLanguagePack, ResolvedLocale, detect_os_locale,
    normalize_locale_tag, official_language_packs, resolve_desktop_locale, resolve_headless_locale,
    resolve_locale_with_sources,
};
