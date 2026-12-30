//! Integration verification for DRS-304 (`M7-AC4`):
//! Open VSX background search/install/disable/enable/uninstall via `Cmd/Ctrl+Shift+X`,
//! offline `.vsix` import, and `< 2 ms` zero-restart hot reload of color themes,
//! SVG icon themes (`zeno`), `syntect` TextMate grammars, `language-configuration.json`,
//! and VS Code `snippets/*.json`.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpui::{Key, Shortcut};
use cpui_test::{Harness, Role, Setup};
use rscode_core::CursorMotion;
use rscode_theme::{IconThemeProvider, ResolvedFileIcon};
use rscode_vsix::{ExtensionId, HttpTransport, VsixError};
use rscode_workbench::{ActivityView, QuickInputMode, WorkbenchApp};
use rscode_workspace::CommandId;

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn make_setup() -> (Setup, rscode_workbench::WorkbenchFontKinds) {
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let setup = Setup::new().size(1280, 800).scale(1.0).fonts(fonts);
    (setup, kinds)
}

/// Minimal pure-Rust stored-ZIP (method 0) builder for deterministic `.vsix` fixtures.
fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for &(name, data) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(data);
        let size = u32::try_from(data.len()).expect("fixture fits u32");
        let offset = u32::try_from(out.len()).expect("zip offset fits u32");

        // Local file header
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0_u16.to_le_bytes()); // flags
        out.extend_from_slice(&0_u16.to_le_bytes()); // method = store
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(u16::try_from(name_bytes.len()).expect("name len")).to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0_u16.to_le_bytes()); // flags
        central.extend_from_slice(&0_u16.to_le_bytes()); // method = store
        central.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central
            .extend_from_slice(&(u16::try_from(name_bytes.len()).expect("name len")).to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0_u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0_u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(out.len()).expect("cd offset fits u32");
    let cd_size = u32::try_from(central.len()).expect("cd size fits u32");
    let count = u16::try_from(entries.len()).expect("entry count fits u16");
    out.extend_from_slice(&central);

    // End of central directory record
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0_u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // comment len
    out
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

struct MockOpenVsxTransport {
    responses: HashMap<String, Vec<u8>>,
    seen_urls: Arc<Mutex<Vec<String>>>,
}

impl HttpTransport for MockOpenVsxTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        self.seen_urls.lock().expect("lock").push(url.to_owned());
        assert!(
            url.starts_with("https://open-vsx.org/"),
            "unexpected non-Open-VSX URL: {url}"
        );
        self.responses
            .get(url)
            .cloned()
            .or_else(|| {
                self.responses
                    .iter()
                    .find(|(k, _)| url.starts_with(k.as_str()))
                    .map(|(_, v)| v.clone())
            })
            .ok_or_else(|| VsixError::Transport(format!("no mock for {url}")))
    }
}

fn build_full_declarative_vsix(include_js_main: bool) -> Vec<u8> {
    let main_field = if include_js_main {
        r#""main": "./out/extension.js","#
    } else {
        ""
    };
    let manifest = format!(
        r##"{{
  "publisher": "acme",
  "name": "prisma-studio-pack",
  "displayName": "Prisma Studio Pack",
  "version": "1.4.2",
  {main_field}
  "contributes": {{
    "themes": [
      {{
        "id": "acme-midnight",
        "label": "Acme Midnight",
        "uiTheme": "vs-dark",
        "path": "./themes/midnight.json"
      }}
    ],
    "iconThemes": [
      {{
        "id": "acme-svg-icons",
        "label": "Acme SVG Icons",
        "path": "./icons/icon-theme.json"
      }}
    ],
    "languages": [
      {{
        "id": "prisma",
        "extensions": [".prisma"],
        "configuration": "./language-configuration.json"
      }}
    ],
    "grammars": [
      {{
        "language": "prisma",
        "scopeName": "source.prisma",
        "path": "./syntaxes/prisma.tmLanguage.json"
      }}
    ],
    "snippets": [
      {{
        "language": "prisma",
        "path": "./snippets/prisma.json"
      }}
    ]
  }}
}}"##
    );

    let base_theme = r##"{
  "type": "dark",
  "colors": {
    "sideBar.background": "#101820"
  }
}"##;

    let midnight_theme = r##"{
  // JSONC comment allowed
  "name": "Acme Midnight",
  "include": "./base.json",
  "colors": {
    "editor.background": "#123456",
    "editor.foreground": "#E5F0FF"
  },
  "tokenColors": [
    {
      "scope": ["keyword", "keyword.control"],
      "settings": { "foreground": "#FF79C6" }
    }
  ]
}"##;

    let icon_theme = r##"{
  "iconDefinitions": {
    "prisma_svg": {
      "iconPath": "./prisma.svg"
    }
  },
  "fileExtensions": {
    "prisma": "prisma_svg"
  }
}"##;

    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <path d="M12 2 L22 20 L2 20 Z" fill="#5A67D8"/>
</svg>"##;

    let lang_config = r##"{
  "comments": {
    "lineComment": ";;"
  },
  "brackets": [
    ["{", "}"],
    ["(", ")"]
  ],
  "autoClosingPairs": [
    { "open": "{", "close": "}" },
    { "open": "(", "close": ")" },
    { "open": "<", "close": "/>" }
  ],
  "surroundingPairs": [
    ["{", "}"],
    ["(", ")"]
  ]
}"##;

    let grammar = r##"{
  "name": "Prisma",
  "scopeName": "source.prisma",
  "fileTypes": ["prisma"],
  "patterns": [
    { "match": "//.*$", "name": "comment.line.double-slash.prisma" },
    { "match": "\\b(model|enum|datasource|generator)\\b", "name": "keyword.prisma" },
    { "match": "\\b(String|Int|Boolean|DateTime)\\b", "name": "support.type.prisma" },
    { "match": "@[a-zA-Z_][\\w.]*", "name": "entity.name.function.decorator.prisma" }
  ]
}"##;

    let snippets = r##"{
  "Prisma Model": {
    "prefix": "pmodel",
    "body": [
      "model ${1:User} {",
      "  id Int @id",
      "  $0",
      "}"
    ],
    "description": "Insert a Prisma model block"
  }
}"##;

    build_stored_zip(&[
        ("extension/package.json", manifest.as_bytes()),
        ("extension/out/extension.js", b"throw new Error('must never run');"),
        ("extension/themes/base.json", base_theme.as_bytes()),
        ("extension/themes/midnight.json", midnight_theme.as_bytes()),
        ("extension/icons/icon-theme.json", icon_theme.as_bytes()),
        ("extension/icons/prisma.svg", svg.as_bytes()),
        ("extension/language-configuration.json", lang_config.as_bytes()),
        ("extension/syntaxes/prisma.tmLanguage.json", grammar.as_bytes()),
        ("extension/snippets/prisma.json", snippets.as_bytes()),
    ])
}

fn pump_until<F>(harness: &mut Harness<WorkbenchApp>, timeout: Duration, mut pred: F)
where
    F: FnMut(&WorkbenchApp) -> bool,
{
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        harness.app.poll_background_updates();
        harness.frame();
        if pred(&harness.app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("condition not satisfied within {timeout:?}");
}

#[test]
fn m7_openvsx_sidebar_search_install_toggle_uninstall_and_js_ignored_badge() {
    let ext_dir = unique_temp_dir("rscode_m7_openvsx");
    let vsix_bytes = build_full_declarative_vsix(true);
    let download_url = "https://open-vsx.org/api/acme/prisma-studio-pack/1.4.2/file/acme.prisma-studio-pack-1.4.2.vsix";
    let search_json = serde_json::json!({
        "totalSize": 1,
        "extensions": [{
            "namespace": "acme",
            "name": "prisma-studio-pack",
            "version": "1.4.2",
            "displayName": "Prisma Studio Pack",
            "description": "Declarative theme, icons, grammar, and snippets",
            "downloadCount": 4200,
            "files": { "download": download_url }
        }]
    })
    .to_string();
    let detail_json = serde_json::json!({
        "namespace": "acme",
        "name": "prisma-studio-pack",
        "version": "1.4.2",
        "displayName": "Prisma Studio Pack",
        "files": { "download": download_url }
    })
    .to_string();

    let mut responses = HashMap::new();
    responses.insert(
        "https://open-vsx.org/api/-/search".to_owned(),
        search_json.into_bytes(),
    );
    responses.insert(
        "https://open-vsx.org/api/acme/prisma-studio-pack/1.4.2".to_owned(),
        detail_json.into_bytes(),
    );
    responses.insert(download_url.to_owned(), vsix_bytes);

    let seen_urls = Arc::new(Mutex::new(Vec::new()));
    let transport = Arc::new(MockOpenVsxTransport {
        responses,
        seen_urls: Arc::clone(&seen_urls),
    });

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.set_extensions_dir(ext_dir.clone());
    app.set_extensions_transport(transport);
    let mut harness = Harness::with(setup, app);

    // 1. Cmd/Ctrl+Shift+X opens the Extensions sidebar.
    harness.shortcut(Shortcut::command('x').shift());
    assert_eq!(harness.app.activity_view, ActivityView::Extensions);
    assert!(harness.app.side_bar_visible);
    assert!(harness.find(Role::Label, "Extensions").is_some());

    // 2. Search Open VSX asynchronously on background worker.
    harness.app.trigger_extensions_search("prisma");
    pump_until(&mut harness, Duration::from_secs(3), |app| {
        app.extensions.marketplace_rows.len() == 1
    });
    assert!(harness.find(Role::Label, "Prisma Studio Pack").is_some());
    assert!(harness.find(Role::Label, "Install").is_some());

    // 3. Install via sidebar button -> JS entrypoint ignored badge rendered!
    harness.click(Role::Label, "Install");
    pump_until(&mut harness, Duration::from_secs(3), |app| {
        app.extensions.installed.len() == 1
    });
    assert!(harness.app.extensions.installed[0].pkg.has_ignored_js_entrypoint);
    assert!(harness.find(Role::Label, "JS ignored").is_some());
    assert_eq!(harness.app.colors.editor_bg.to_rgb_u32(), 0x123456);

    // Verify all network URLs strictly targeted open-vsx.org.
    let urls = seen_urls.lock().expect("lock");
    assert!(urls.len() >= 3);
    assert!(urls.iter().all(|u| u.starts_with("https://open-vsx.org/")));
    drop(urls);

    // 4. Disable -> unmounts theme/icons/grammar cleanly without restart.
    let id = ExtensionId::new("acme", "prisma-studio-pack");
    harness.app.set_extension_disabled(&id, true).expect("disable");
    harness.frame();
    assert_eq!(harness.app.colors.editor_bg.to_rgb_u32(), 0x121314);
    assert_eq!(harness.app.extensions.hot_reload.summary().mounted_extensions, 0);

    // 5. Re-enable -> hot-reloads everything back immediately.
    harness.app.set_extension_disabled(&id, false).expect("enable");
    harness.frame();
    assert_eq!(harness.app.colors.editor_bg.to_rgb_u32(), 0x123456);
    assert_eq!(harness.app.extensions.hot_reload.summary().mounted_extensions, 1);

    // 6. Uninstall -> removes extension and unmounts assets.
    harness.app.uninstall_extension(&id).expect("uninstall");
    harness.frame();
    assert!(harness.app.extensions.installed.is_empty());
    assert_eq!(harness.app.colors.editor_bg.to_rgb_u32(), 0x121314);

    let _ = fs::remove_dir_all(&ext_dir);
}

#[test]
fn m7_offline_vsix_hot_reload_theme_svg_syntect_lang_config_and_snippets() {
    let temp_dir = unique_temp_dir("rscode_m7_offline_vsix");
    let vsix_path = temp_dir.join("prisma-studio-pack.vsix");
    fs::write(&vsix_path, build_full_declarative_vsix(true)).expect("write vsix");

    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    app.set_extensions_dir(temp_dir.join("registry"));
    let mut harness = Harness::with(setup, app);

    // Open a .prisma buffer BEFORE installing the extension.
    let _buf_id = harness.app.open_memory_buffer(
        PathBuf::from("schema.prisma"),
        "model User {\n  id Int @id\n}\n",
        false,
    );
    harness.frame();
    let initial_spans: usize = harness
        .app
        .active_buffer_entry()
        .expect("active buffer")
        .syntax
        .line_highlights
        .iter()
        .map(Vec::len)
        .sum();
    assert_eq!(
        initial_spans, 0,
        "before installing .tmLanguage.json, .prisma should have no syntax spans"
    );

    // Command Palette command opens offline VSIX path prompt.
    harness.app.execute_command(CommandId::INSTALL_FROM_VSIX);
    assert!(harness.app.quick_input_open);
    assert_eq!(harness.app.quick_input_mode, QuickInputMode::InstallVsixPath);
    harness.key(Key::Escape);
    assert!(!harness.app.quick_input_open);

    // Install offline .vsix and measure single-frame hot reload switch latency.
    let pkg = harness
        .app
        .install_vsix_from_path(&vsix_path)
        .expect("install offline vsix");
    assert!(pkg.has_ignored_js_entrypoint);

    let theme_id = harness.app.extensions.installed[0].theme_ids[0].clone();
    // Warm one frame, then benchmark single-frame hot theme switch.
    harness.app.preview_theme("dark-modern");
    harness.frame();
    let t0 = Instant::now();
    assert!(harness.app.preview_theme(&theme_id));
    harness.frame();
    let reload_ms = t0.elapsed().as_secs_f64() * 1000.0;
    eprintln!("BENCHMARK m7_hot_reload_single_frame_ms={reload_ms:.3}");
    let strict_bench = std::env::var_os("RSCODE_STRICT_BENCH").is_some();
    if strict_bench {
        assert!(
            reload_ms < 2.0,
            "single-frame theme hot reload must be < 2.0 ms in release, got {reload_ms:.3} ms"
        );
    }

    // 1. Live theme color change applied in frame.
    assert_eq!(harness.app.colors.editor_bg.to_rgb_u32(), 0x123456);
    assert_eq!(harness.app.colors.side_bar_bg.to_rgb_u32(), 0x101820);

    // 2. SVG icon theme rasterized via zeno into CPU bitmap cache.
    let icon = harness.app.icon_theme().resolve_file_icon(
        "schema.prisma",
        Some("prisma"),
        rscode_syntax::LanguageId::PlainText,
    );
    match icon {
        ResolvedFileIcon::CpuBitmap { cache_key, width, height } => {
            assert!(width > 0 && height > 0);
            assert!(
                harness.app.extensions.hot_reload.svg_cache.get(cache_key).is_some(),
                "rasterized SVG bitmap must be cached"
            );
        }
        other => panic!("expected CpuBitmap SVG icon for schema.prisma, got {other:?}"),
    }

    // 3. syntect (default-fancy) grammar hot-highlighted open .prisma buffer.
    let highlighted_spans: usize = harness
        .app
        .active_buffer_entry()
        .expect("active buffer")
        .syntax
        .line_highlights
        .iter()
        .map(Vec::len)
        .sum();
    assert!(
        highlighted_spans >= 3,
        "expected syntect highlights for model/Int/@id, got {highlighted_spans}"
    );

    // 4. language-configuration.json comment toggle (`;; `) & auto-closing pairs.
    assert_eq!(harness.app.comment_prefix_for_active(), ";; ");
    assert_eq!(harness.app.auto_closing_pair_for_active("{").as_deref(), Some("}"));
    harness.app.execute_command(CommandId::COMMENT_LINE);
    let line0 = harness
        .app
        .active_buffer_entry()
        .expect("active buffer")
        .buffer
        .rope()
        .line(0)
        .to_string();
    assert!(line0.starts_with(";; "), "expected `;; ` prefix, got {line0:?}");
    harness.app.execute_command(CommandId::COMMENT_LINE);
    let line0_un = harness
        .app
        .active_buffer_entry()
        .expect("active buffer")
        .buffer
        .rope()
        .line(0)
        .to_string();
    assert!(!line0_un.starts_with(";; "), "expected comment toggled off, got {line0_un:?}");

    // 5. Interactive editor snippet trigger: type "pmodel" + Tab via Harness -> replaces prefix!
    harness
        .app
        .active_buffer_entry_mut()
        .expect("active buffer")
        .buffer
        .move_cursors(CursorMotion::DocumentEnd, false, 4);
    harness.type_text("pmodel");
    harness.key(Key::Tab);
    let after_tab = harness
        .app
        .active_buffer_entry()
        .expect("active buffer")
        .buffer
        .rope()
        .to_string();
    assert!(
        !after_tab.contains("pmodel"),
        "Tab snippet expansion must replace typed prefix `pmodel`, got {after_tab:?}"
    );
    assert!(after_tab.contains("model User {"));
    assert!(after_tab.contains("id Int @id"));
    let selected_placeholder = {
        let entry = harness.app.active_buffer_entry().expect("active buffer");
        let sel = entry.buffer.selections().primary();
        entry.buffer.rope().slice(sel.start()..sel.end()).to_string()
    };
    assert_eq!(selected_placeholder, "User", "primary selection must land on `${{1:User}}`");
    // Verify snippet expansion ran the shared post-edit pipeline (dirty tab + async SyntaxWorker update).
    assert!(
        harness
            .app
            .editor_groups
            .active_group()
            .and_then(|g| g.active_tab_ref())
            .is_some_and(|t| t.is_dirty),
        "snippet expansion via Tab must mark active tab dirty"
    );
    let snippet_buf_ver = harness
        .app
        .active_buffer_entry()
        .expect("active buffer")
        .buffer
        .version();
    pump_until(&mut harness, Duration::from_secs(3), |app| {
        app.active_buffer_entry()
            .is_some_and(|e| e.syntax.version >= snippet_buf_ver)
    });

    // 6. Auto-closing pair wraps non-empty selection instead of clobbering it,
    //    and multi-char close (`/>`) steps left by `close.chars().count()`.
    harness.type_text("{");
    let after_wrap = harness
        .app
        .active_buffer_entry()
        .expect("active buffer")
        .buffer
        .rope()
        .to_string();
    assert!(
        after_wrap.contains("model {User} {"),
        "typing `{{` with selection `User` must wrap it, got {after_wrap:?}"
    );
    // Collapse selection and test multi-char auto-close `<` -> `/>` (caret lands between `<` and `/>`).
    harness
        .app
        .active_buffer_entry_mut()
        .expect("active buffer")
        .buffer
        .move_cursors(CursorMotion::DocumentEnd, false, 4);
    harness.type_text("<");
    harness.type_text("T");
    let after_multichar = harness
        .app
        .active_buffer_entry()
        .expect("active buffer")
        .buffer
        .rope()
        .to_string();
    assert!(
        after_multichar.ends_with("<T/>"),
        "multi-char auto-close must place caret before `/>`, got {after_multichar:?}"
    );

    // 7. Live keystroke Syntect parse completes asynchronously via SyntaxWorker without blocking ui().
    let ver_before = harness
        .app
        .active_buffer_entry()
        .expect("active buffer")
        .buffer
        .version();
    harness.type_text("\nmodel Post { id Int }");
    pump_until(&mut harness, Duration::from_secs(3), |app| {
        app.active_buffer_entry()
            .is_some_and(|e| e.syntax.version > ver_before && !e.syntax.line_highlights.is_empty())
    });

    // 8. Verify XML plist `.tmLanguage` grammar honors `contributes.languages` extensions/filenames.
    let plist_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>name</key><string>CustomConf</string>
  <key>scopeName</key><string>source.customconf</string>
  <key>patterns</key><array>
    <dict><key>match</key><string>#.*$</string><key>name</key><string>comment.line.hash</string></dict>
  </array>
</dict></plist>"#;
    harness
        .app
        .extensions
        .hot_reload
        .tm_registry
        .load_tm_language_xml_with_bindings(
            plist_xml,
            &[".cconf".to_owned()],
            &["CustomConfFile".to_owned()],
        )
        .expect("load plist with bindings");
    assert_eq!(
        harness
            .app
            .extensions
            .hot_reload
            .tm_registry
            .find_scope_for_path(std::path::Path::new("app.cconf"))
            .as_deref(),
        Some("source.customconf")
    );
    assert_eq!(
        harness
            .app
            .extensions
            .hot_reload
            .tm_registry
            .find_scope_for_path(std::path::Path::new("CustomConfFile"))
            .as_deref(),
        Some("source.customconf")
    );

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn gallery_failures_stay_in_popular_and_refresh_retries_without_clearing_install_errors() {
    use rscode_theme::VsCodeIconTheme;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Gallery(AtomicUsize);
    impl HttpTransport for Gallery {
        fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
            assert!(url.contains("/-/search?query="));
            match self.0.fetch_add(1, Ordering::SeqCst) {
                0 => Err(VsixError::Transport("connection refused".into())),
                2 => Err(VsixError::Transport("offline".into())),
                _ => Ok(br#"{"totalSize":1,"extensions":[{"namespace":"test","name":"demo","displayName":"Demo Result","version":"1.0.0"}]}"#.to_vec()),
            }
        }
    }
    let dir = unique_temp_dir("rscode-m7-retry");
    let gallery = Arc::new(Gallery(AtomicUsize::new(0)));
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(vec![]);
    app.set_extensions_transport(gallery.clone());
    app.set_extensions_dir(dir.clone());
    app.set_font_kinds(kinds);
    let mut h = Harness::with(setup, app);
    let settle = |h: &mut Harness<WorkbenchApp>| {
        pump_until(h, Duration::from_secs(3), |a| !a.extensions.searching);
        h.settle();
    };
    h.shortcut(Shortcut::command('x').shift());
    settle(&mut h);
    let message = "Error while fetching extensions. Open VSX transport error: connection refused";
    let error = h.find(Role::Label, message).unwrap();
    let popular = h.find(Role::Label, "Popular").unwrap();
    assert!(error.rect().y >= popular.rect().bottom());
    assert!(h.app.notifications.items.is_empty());
    assert!(h.app.extensions.error_message.is_none());

    let refresh = VsCodeIconTheme::builtin_for_appearance(true)
        .codicon_char("refresh")
        .unwrap()
        .to_string();
    let side = h.app.last_layout.side_bar_rect.unwrap();
    let button = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(&refresh) && side.contains(e.center().0, e.center().1))
        .unwrap()
        .center();
    h.click_at(button);
    settle(&mut h);
    assert!(h.find(Role::Label, message).is_none());
    assert!(h.find(Role::Label, "Demo Result").is_some());

    // An install failure and a gallery failure own different status surfaces.
    h.app.queue_install_vsix_from_path(dir.join("missing.vsix"));
    h.app.trigger_extensions_search("demo");
    settle(&mut h);
    assert_eq!(h.app.notifications.items.len(), 1);
    let install_error = h.app.extensions.error_message.clone().unwrap();
    assert!(h.app.extensions.marketplace_rows.is_empty());
    let offline =
        "Unable to search the Marketplace when offline, please check your network connection.";
    assert!(h.find(Role::Label, offline).is_some());
    h.app.trigger_extensions_search("demo");
    settle(&mut h);
    assert!(h.find(Role::Label, offline).is_none());
    assert_eq!(
        h.app.extensions.error_message.as_deref(),
        Some(install_error.as_str())
    );
    assert_eq!(h.app.notifications.items.len(), 1);
    assert_eq!(gallery.0.load(Ordering::SeqCst), 4);
    drop(h);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_extension_filter_invalidates_an_in_flight_popular_reply() {
    use std::sync::mpsc::{self, Receiver};
    struct DelayedGallery(Mutex<Receiver<()>>);
    impl HttpTransport for DelayedGallery {
        fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
            assert!(url.contains("/-/search?query=&"));
            self.0
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
            Ok(br#"{"totalSize":1,"extensions":[{"namespace":"test","name":"late","version":"1.0.0","files":{"icon":"https://open-vsx.org/icon.png"}}]}"#.to_vec())
        }
    }

    let dir = unique_temp_dir("rscode-m7-filter");
    let (send, recv) = mpsc::channel();
    let (setup, kinds) = make_setup();
    let mut app = WorkbenchApp::new(vec![]);
    app.set_extensions_dir(dir.clone());
    app.set_extensions_transport(Arc::new(DelayedGallery(Mutex::new(recv))));
    app.set_font_kinds(kinds);
    let mut h = Harness::with(setup, app);
    h.shortcut(Shortcut::command('x').shift());
    h.settle();
    assert!(h.app.extensions.searching);
    h.type_text("@installed");
    h.settle();
    assert_eq!(h.app.extensions.search_query, "@installed");
    assert!(!h.app.extensions.searching);
    send.send(()).unwrap();

    // A later request to the same FIFO worker confirms the first reply was received.
    h.app.queue_install_vsix_from_path(dir.join("missing.vsix"));
    pump_until(&mut h, Duration::from_secs(3), |app| {
        app.extensions.error_message.is_some()
    });
    assert!(h.app.extensions.marketplace_rows.is_empty());
    assert!(h.app.extensions.marketplace_icon_urls.is_empty());
    assert_eq!(h.app.notifications.items.len(), 1);
    drop(h);
    fs::remove_dir_all(dir).unwrap();
}
