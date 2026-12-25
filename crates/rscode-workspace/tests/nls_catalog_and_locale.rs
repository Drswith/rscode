//! Unit/integration tests for `rscode-workspace::nls` (4-tier locale priority, lossless
//! `argv.json` CST edits, `NlsCatalog` mnemonic handling, and `{0}`/`{1}` formatting).

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use rscode_workspace::nls::{
    LocaleSource, NlsCatalog, NlsCatalogBuilder, NlsKey, format_template, normalize_locale_tag,
    official_language_packs, parse_mnemonic, read_argv_locale, read_argv_locale_str,
    resolve_desktop_locale, resolve_headless_locale, resolve_locale_with_sources,
    write_argv_locale, write_argv_locale_str,
};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rscode-ws-nls-test-{prefix}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn locale_priority_respects_four_tiers() {
    let r = resolve_locale_with_sources(Some("ja"), Some("zh-cn"), Some("fr_FR.UTF-8"));
    assert_eq!(r.tag, "ja");
    assert_eq!(r.source, LocaleSource::CliArg);

    let r = resolve_locale_with_sources(Some("  "), Some("zh-Hans-CN"), Some("fr_FR.UTF-8"));
    assert_eq!(r.tag, "zh-cn");
    assert_eq!(r.source, LocaleSource::ArgvJson);

    let r = resolve_locale_with_sources(None, Some(""), Some("zh-Hant-TW"));
    assert_eq!(r.tag, "zh-tw");
    assert_eq!(r.source, LocaleSource::OsPreferred);

    let r = resolve_locale_with_sources(None, None, None);
    assert_eq!(r.tag, "en");
    assert_eq!(r.source, LocaleSource::Default);
    assert!(r.is_english());
}

#[test]
fn normalizes_os_locale_variants() {
    assert_eq!(normalize_locale_tag("zh-Hans-CN"), "zh-cn");
    assert_eq!(normalize_locale_tag("zh_CN.UTF-8"), "zh-cn");
    assert_eq!(normalize_locale_tag("zh-SG"), "zh-cn");
    assert_eq!(normalize_locale_tag("zh"), "zh-cn");
    assert_eq!(normalize_locale_tag("zh-Hant-TW"), "zh-tw");
    assert_eq!(normalize_locale_tag("zh_TW.UTF-8"), "zh-tw");
    assert_eq!(normalize_locale_tag("zh-HK"), "zh-tw");
    assert_eq!(normalize_locale_tag("zh-MO"), "zh-tw");
    assert_eq!(normalize_locale_tag("ja_JP.UTF-8"), "ja");
    assert_eq!(normalize_locale_tag("ko_KR"), "ko");
    assert_eq!(normalize_locale_tag("pt_BR.UTF-8"), "pt-br");
    assert_eq!(normalize_locale_tag("de_DE.UTF-8@euro"), "de");
    assert_eq!(normalize_locale_tag("fr-CA"), "fr");
    assert_eq!(normalize_locale_tag("es_MX"), "es");
    assert_eq!(normalize_locale_tag("ru_RU"), "ru");
    assert_eq!(normalize_locale_tag("it_IT"), "it");
    assert_eq!(normalize_locale_tag("tr_TR"), "tr");
    assert_eq!(normalize_locale_tag("pl_PL"), "pl");
    assert_eq!(normalize_locale_tag("cs_CZ"), "cs");
    assert_eq!(normalize_locale_tag("hu_HU"), "hu");
    assert_eq!(normalize_locale_tag("bg_BG"), "bg");
    assert_eq!(normalize_locale_tag("uk_UA"), "uk");
    assert_eq!(normalize_locale_tag("C"), "en");
    assert_eq!(normalize_locale_tag("POSIX"), "en");
    assert_eq!(normalize_locale_tag(""), "en");
}

#[test]
fn headless_locale_ignores_argv_and_host_environment() {
    let tmp = TempDir::new("headless");
    let argv_path = tmp.0.join("argv.json");
    write_argv_locale(&argv_path, Some("zh-cn")).expect("write argv.json");

    // Desktop resolver reads explicit argv.json path.
    let desktop = resolve_desktop_locale(None, Some(&argv_path));
    assert_eq!(desktop.tag, "zh-cn");
    assert_eq!(desktop.source, LocaleSource::ArgvJson);

    // CLI overrides argv.json in desktop mode.
    let cli_override = resolve_desktop_locale(Some("de"), Some(&argv_path));
    assert_eq!(cli_override.tag, "de");
    assert_eq!(cli_override.source, LocaleSource::CliArg);

    // Headless resolver stays pinned to "en" regardless of argv.json or host OS locale.
    let headless = resolve_headless_locale(None, None);
    assert_eq!(headless.tag, "en");
    assert_eq!(headless.source, LocaleSource::Default);

    // Headless resolver honors explicit caller-provided locale.
    let explicit = resolve_headless_locale(None, Some("zh-Hans"));
    assert_eq!(explicit.tag, "zh-cn");
    assert_eq!(explicit.source, LocaleSource::ArgvJson);
}

#[test]
fn argv_json_cst_write_preserves_comments_and_unrelated_keys() {
    let original = r#"{
	// Runtime arguments for rscode
	/* Block comment preserved */
	"enable-crash-reporter": false,

	// Display language override
	"locale": "en",
	"password-store": "basic",
}
"#;
    assert_eq!(
        read_argv_locale_str(original).expect("read locale"),
        Some("en".to_owned())
    );

    let updated = write_argv_locale_str(original, Some("zh-cn")).expect("update locale");
    assert!(updated.contains("// Runtime arguments for rscode"));
    assert!(updated.contains("/* Block comment preserved */"));
    assert!(updated.contains("// Display language override"));
    assert!(updated.contains("\"enable-crash-reporter\": false"));
    assert!(updated.contains("\"password-store\": \"basic\""));
    assert_eq!(
        read_argv_locale_str(&updated).expect("re-read locale"),
        Some("zh-cn".to_owned())
    );

    // No-op write returns identical text.
    let noop = write_argv_locale_str(&updated, Some("zh-cn")).expect("noop write");
    assert_eq!(noop, updated);

    // Removal preserves surrounding comments and unrelated properties.
    let removed = write_argv_locale_str(&updated, None).expect("remove locale");
    assert!(removed.contains("// Runtime arguments for rscode"));
    assert!(removed.contains("\"password-store\": \"basic\""));
    assert_eq!(read_argv_locale_str(&removed).expect("read removed"), None);

    // File-based round-trip starting from a missing file.
    let tmp = TempDir::new("argv-file");
    let path = tmp.0.join("nested").join("argv.json");
    assert_eq!(read_argv_locale(&path).expect("missing file"), None);
    write_argv_locale(&path, Some("ja")).expect("write new file");
    assert_eq!(
        read_argv_locale(&path).expect("read back"),
        Some("ja".to_owned())
    );
}

#[test]
fn official_language_packs_lists_all_sixteen_openvsx_packs() {
    let packs = official_language_packs();
    let locales: Vec<&str> = packs.iter().map(|p| p.locale).collect();
    assert_eq!(
        locales,
        vec![
            "zh-cn", "zh-tw", "ja", "ko", "de", "fr", "es", "ru", "pt-br", "it", "tr", "pl", "cs",
            "hu", "bg", "uk",
        ]
    );
    for pack in packs {
        assert!(
            pack.extension_id
                .starts_with("MS-CEINTL.vscode-language-pack-"),
            "unexpected ID {}",
            pack.extension_id
        );
        assert!(!pack.language_name.is_empty());
        assert!(!pack.localized_name.is_empty());
    }
}

#[test]
fn nls_catalog_strips_mnemonics_formats_args_and_falls_back() {
    const MI_UNDO: NlsKey = NlsKey::new("vs/editor/browser/editorExtensions", "miUndo", "Undo");
    const MI_FILE: NlsKey = NlsKey::new("vs/workbench/browser/actions", "miFile", "&&File");
    const MI_UNINSTALL: NlsKey = NlsKey::new("vs/ext", "uninstall", "Uninstall");
    const MI_MISSING: NlsKey = NlsKey::new("vs/missing", "key", "Fallback English");
    const ERR_MORE: NlsKey = NlsKey::new(
        "vs/base/common/errorMessage",
        "error.moreErrors",
        "{0} of {1} errors",
    );
    const CODE_HINT: NlsKey = NlsKey::new("vs/ctx", "hint", "Use && or ||");

    let json = r#"{
        "": ["Copyright notice"],
        "version": "1.0.0",
        "contents": {
            "vs/editor/browser/editorExtensions": {
                "miUndo": "撤消(&&U)"
            },
            "vs/workbench/browser/actions": {
                "miFile": "文件(&&F)"
            },
            "vs/ext": {
                "uninstall": "&&卸载"
            },
            "vs/base/common/errorMessage": {
                "error.moreErrors": "{0} 个(共 {1} 个错误)"
            },
            "vs/ctx": {
                "hint": "忘记在令牌之前放置 && 或 || 了吗?"
            }
        }
    }"#;

    let catalog = NlsCatalog::from_main_i18n_json("zh-cn", json).expect("parse main.i18n.json");
    assert_eq!(catalog.locale(), "zh-cn");
    assert_eq!(catalog.entry_count(), 5);
    assert!(!catalog.is_empty());
    assert!(catalog.contains("vs/editor/browser/editorExtensions", "miUndo"));

    assert_eq!(catalog.lookup_plain(MI_UNDO), "撤消");
    assert_eq!(catalog.lookup_mnemonic(MI_UNDO), ("撤消", Some('U')));

    assert_eq!(catalog.lookup_plain(MI_FILE), "文件");
    assert_eq!(catalog.lookup_mnemonic(MI_FILE), ("文件", Some('F')));

    assert_eq!(catalog.lookup_plain(MI_UNINSTALL), "卸载");
    assert_eq!(catalog.lookup_mnemonic(MI_UNINSTALL), ("卸载", Some('卸')));

    assert_eq!(catalog.lookup_plain(CODE_HINT), "忘记在令牌之前放置 && 或 || 了吗?");
    assert_eq!(
        catalog.lookup_mnemonic(CODE_HINT),
        ("忘记在令牌之前放置 && 或 || 了吗?", None)
    );

    assert_eq!(catalog.lookup_plain(MI_MISSING), "Fallback English");
    assert_eq!(
        catalog.lookup_mnemonic(MI_MISSING),
        ("Fallback English", None)
    );

    // Positional placeholder formatting without re-expanding argument text.
    assert_eq!(catalog.format_args(ERR_MORE, &["2", "5"]), "2 个(共 5 个错误)");
    assert_eq!(
        catalog.format_args(ERR_MORE, &["{1}", "5"]),
        "{1} 个(共 5 个错误)"
    );
    assert_eq!(format_template("{0} / {9} / {name}", &["ok"]), "ok / {9} / {name}");

    // Direct mnemonic parser edge cases.
    assert_eq!(parse_mnemonic("&&Save &&as"), ("Save as".to_owned(), Some('S')));
    assert_eq!(parse_mnemonic("foo && bar"), ("foo && bar".to_owned(), None));
    assert_eq!(parse_mnemonic("&&f"), ("f".to_owned(), Some('F')));
    assert_eq!(parse_mnemonic("问题(&&P)"), ("问题".to_owned(), Some('P')));
    assert_eq!(parse_mnemonic("打开(&&O)..."), ("打开...".to_owned(), Some('O')));
    assert_eq!(parse_mnemonic("命令面板(&&C)…"), ("命令面板…".to_owned(), Some('C')));
    assert_eq!(parse_mnemonic("文件（&&F）"), ("文件".to_owned(), Some('F')));

    // English fallback returns default_en and extracts mnemonic if present.
    let en = NlsCatalog::english();
    assert!(en.is_empty());
    assert_eq!(en.lookup_plain(MI_UNDO), "Undo");
    assert_eq!(en.lookup_mnemonic(MI_FILE), ("&&File", Some('F')));

    // Builder overlay updates an existing key cleanly.
    let mut builder = NlsCatalogBuilder::new("zh-cn");
    builder.insert("vs/ext", "uninstall", "&&移除");
    builder.insert("vs/ext", "uninstall", "&&卸载");
    let built = builder.build();
    assert_eq!(built.entry_count(), 1);
    assert_eq!(built.lookup_plain(MI_UNINSTALL), "卸载");
}
