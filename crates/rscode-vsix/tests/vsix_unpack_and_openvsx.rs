//! Integration tests for zero-JS declarative `.vsix` unpacking, security guards, and Open VSX client.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use rscode_theme::{
    IconThemeProvider, ResolvedFileIcon, Rgba8, SvgIconCache, SyntaxCapture, ThemePackage,
    VsCodeIconTheme,
};
use rscode_vsix::{
    ArchiveLimits, ExtensionId, ExtensionRegistry, HttpTransport, OpenVsxClient, VsixError,
    extract_vsix_reader, validate_entry_path, validate_open_vsx_url,
};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn build_zip(entries: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut buf);
        for (name, data, method) in entries {
            let options = SimpleFileOptions::default().compression_method(*method);
            writer.start_file(*name, options).expect("start_file");
            writer.write_all(data).expect("write_all");
        }
        writer.finish().expect("finish zip");
    }
    buf.into_inner()
}

fn synthesize_rich_vsix_bytes() -> Vec<u8> {
    let package_json = r##"{
        // JSONC comment in extension manifest
        "publisher": "acme",
        "name": "catppuccin-material-pack",
        "version": "1.2.3",
        "displayName": "Catppuccin Material Pack",
        "main": "./out/extension.js",
        "browser": "./out/web-extension.js",
        "contributes": {
            "themes": [
                {
                    "id": "catppuccin-mocha",
                    "label": "Catppuccin Mocha",
                    "uiTheme": "vs-dark",
                    "path": "./themes/mocha.jsonc"
                }
            ],
            "iconThemes": [
                {
                    "id": "material-svg",
                    "label": "Material SVG",
                    "path": "./icons/icon-theme.json"
                }
            ],
            "productIconThemes": [
                {
                    "id": "minimal-product",
                    "label": "Minimal Product",
                    "path": "./icons/product.json"
                }
            ],
            "languages": [
                {
                    "id": "prisma",
                    "extensions": [".prisma"],
                    "configuration": "./language-configuration.json"
                }
            ],
            "grammars": [
                {
                    "language": "prisma",
                    "scopeName": "source.prisma",
                    "path": "./syntaxes/prisma.tmLanguage.json"
                }
            ],
            "snippets": [
                {
                    "language": "prisma",
                    "path": "./snippets/prisma.json"
                }
            ],
            "keybindings": [
                {
                    "command": "editor.action.commentLine",
                    "key": "ctrl+/",
                    "mac": "cmd+/"
                }
            ],
        },
    }"##;

    let base_theme = r##"{
        "type": "dark",
        "colors": {
            "editor.background": "#1E1E2E",
            "editor.foreground": "#CDD6F4",
            "sideBar.background": "#181825"
        },
        "tokenColors": [
            { "scope": "comment", "settings": { "foreground": "#6C7086", "fontStyle": "italic" } }
        ]
    }"##;

    let mocha_theme = r##"{
        "name": "Catppuccin Mocha",
        "include": "./base.json",
        "colors": {
            "activityBar.activeBorder": "#CBA6F7",
        },
        "tokenColors": [
            { "scope": "keyword", "settings": { "foreground": "#CBA6F7", "fontStyle": "bold" } },
            { "scope": "string", "settings": { "foreground": "#A6E3A1" } },
        ]
    }"##;

    let icon_theme = r##"{
        "iconDefinitions": {
            "rust_svg": { "iconPath": "./rust.svg" },
            "folder_svg": { "iconPath": "./folder.svg" }
        },
        "fileExtensions": {
            "rs": "rust_svg"
        },
        "folder": "folder_svg"
    }"##;

    let rust_svg = r##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
        <circle cx="12" cy="12" r="9" fill="#DE5833"/>
    </svg>"##;
    let folder_svg = r##"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg">
        <rect x="2" y="5" width="20" height="14" rx="2" fill="#89B4FA"/>
    </svg>"##;

    let fake_js = b"module.exports.activate = function() { throw new Error('MUST NEVER RUN'); };";

    build_zip(&[
        ("extension/package.json", package_json.as_bytes(), CompressionMethod::Deflated),
        ("extension/out/extension.js", fake_js, CompressionMethod::Deflated),
        ("extension/out/web-extension.js", fake_js, CompressionMethod::Deflated),
        ("extension/themes/base.json", base_theme.as_bytes(), CompressionMethod::Deflated),
        ("extension/themes/mocha.jsonc", mocha_theme.as_bytes(), CompressionMethod::Deflated),
        ("extension/icons/icon-theme.json", icon_theme.as_bytes(), CompressionMethod::Deflated),
        ("extension/icons/rust.svg", rust_svg.as_bytes(), CompressionMethod::Deflated),
        ("extension/icons/folder.svg", folder_svg.as_bytes(), CompressionMethod::Deflated),
    ])
}

#[test]
fn unpacks_theme_with_include_material_svg_icons_and_ignores_js_entrypoint() {
    let root = unique_temp_dir("rscode_vsix_rich");
    let vsix_path = root.join("catppuccin.vsix");
    let vsix_bytes = synthesize_rich_vsix_bytes();
    {
        let mut f = File::create(&vsix_path).expect("create vsix");
        f.write_all(&vsix_bytes).expect("write vsix");
    }

    let registry = ExtensionRegistry::new(root.join("extensions"));
    let installed = registry.install_vsix_file(&vsix_path).expect("install vsix");

    assert_eq!(installed.id, ExtensionId::new("acme", "catppuccin-material-pack"));
    assert_eq!(installed.version, "1.2.3");
    assert_eq!(installed.display_name, "Catppuccin Material Pack");
    assert!(
        installed.has_ignored_js_entrypoint,
        "JS main/browser entrypoints must be recorded as ignored"
    );
    assert_eq!(installed.contributes.themes.len(), 1);
    assert_eq!(installed.contributes.icon_themes.len(), 1);
    assert_eq!(installed.contributes.product_icon_themes.len(), 1);
    assert_eq!(installed.contributes.languages.len(), 1);
    assert_eq!(installed.contributes.grammars.len(), 1);
    assert_eq!(installed.contributes.snippets.len(), 1);
    assert_eq!(installed.contributes.keybindings.len(), 1);

    // Load contributed theme via rscode-theme with recursive `"include": "./base.json"`.
    let ext_dir = installed.install_dir.join("extension");
    let theme_path = ext_dir.join(&installed.contributes.themes[0].path);
    let theme = ThemePackage::load_from_path(&theme_path).expect("load contributed theme");
    assert!(theme.is_dark);
    assert_eq!(theme.colors.editor_bg, Rgba8::rgb(0x1E1E2E));
    assert_eq!(theme.colors.side_bar_bg, Rgba8::rgb(0x181825));
    assert_eq!(theme.colors.activity_bar_active_border, Rgba8::rgb(0xCBA6F7));
    assert_eq!(
        theme.style_for(SyntaxCapture::Comment.style_id()).fg,
        Some(Rgba8::rgb(0x6C7086))
    );
    assert!(theme.style_for(SyntaxCapture::Comment.style_id()).italic);
    assert_eq!(
        theme.style_for(SyntaxCapture::Keyword.style_id()).fg,
        Some(Rgba8::rgb(0xCBA6F7))
    );
    assert!(theme.style_for(SyntaxCapture::Keyword.style_id()).bold);
    assert_eq!(
        theme.style_for(SyntaxCapture::String.style_id()).fg,
        Some(Rgba8::rgb(0xA6E3A1))
    );

    // Load Material-style SVG icon theme and verify pure-CPU zeno rasterization.
    let icon_path = ext_dir.join(&installed.contributes.icon_themes[0].path);
    let icon_base = icon_path.parent().expect("icon dir");
    let icon_json = fs::read_to_string(&icon_path).expect("read icon theme");
    let mut svg_cache = SvgIconCache::new();
    let icon_theme = VsCodeIconTheme::from_icon_theme_jsonc(
        &icon_json,
        Some(icon_base),
        true,
        Some(&mut svg_cache),
    )
    .expect("parse icon theme");

    let rs_icon = icon_theme.resolve_file_icon("main.rs", Some("rs"), rscode_syntax::LanguageId::Rust);
    match rs_icon {
        ResolvedFileIcon::CpuBitmap {
            cache_key,
            width,
            height,
        } => {
            assert_eq!((width, height), (32, 32));
            let bitmap = svg_cache.get(cache_key).expect("bitmap cached");
            let opaque_px = bitmap.rgba.as_chunks::<4>().0.iter().filter(|px| px[3] > 0).count();
            assert!(opaque_px > 50, "expected rasterized circle SVG pixels, got {opaque_px}");
        }
        other => panic!("expected CpuBitmap for rust.svg, got {other:?}"),
    }

    // Verify registry lifecycle: list, disable, re-enable, uninstall.
    let all = registry.list_installed().expect("list_installed");
    assert_eq!(all.len(), 1);
    assert_eq!(registry.list_enabled().expect("list_enabled").len(), 1);

    registry.set_disabled(&installed.id, true).expect("disable");
    assert!(registry.is_disabled(&installed.id));
    assert_eq!(registry.list_installed().expect("list_installed").len(), 1);
    assert!(registry.list_enabled().expect("list_enabled").is_empty());

    registry.set_disabled(&installed.id, false).expect("enable");
    assert!(!registry.is_disabled(&installed.id));
    assert_eq!(registry.list_enabled().expect("list_enabled").len(), 1);

    registry.uninstall(&installed.id).expect("uninstall");
    assert!(registry.list_installed().expect("list_installed").is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rejects_zip_slip_traversal_paths_and_symlinks() {
    for bad in [
        "../escape.txt",
        "extension/../../etc/passwd",
        "/etc/passwd",
        "extension\\evil.txt",
        "C:/Windows/System32/evil.dll",
        "extension/null\0byte",
    ] {
        let err = validate_entry_path(bad).expect_err(&format!("must reject {bad:?}"));
        assert!(matches!(err, VsixError::UnsafePath(_)), "got {err:?} for {bad:?}");
    }

    let root = unique_temp_dir("rscode_vsix_slip");
    let evil_zip = build_zip(&[(
        "extension/../../outside.txt",
        b"owned",
        CompressionMethod::Stored,
    )]);
    let err = extract_vsix_reader(Cursor::new(evil_zip), &root.join("out"), ArchiveLimits::default())
        .expect_err("zip-slip archive must be rejected");
    assert!(matches!(err, VsixError::UnsafePath(_)));
    assert!(!root.join("outside.txt").exists());
    assert!(!root.join("out").exists());

    // Symlink entry check via ZipWriter::add_symlink.
    let mut symlink_buf = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut symlink_buf);
        let opts = SimpleFileOptions::default();
        writer
            .add_symlink("extension/link", "/etc/passwd", opts)
            .expect("add symlink");
        writer.finish().expect("finish");
    }
    let sym_err = extract_vsix_reader(
        Cursor::new(symlink_buf.into_inner()),
        &root.join("sym_out"),
        ArchiveLimits::default(),
    )
    .expect_err("symlink entry must be rejected");
    assert!(matches!(sym_err, VsixError::UnsafePath(_)));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rejects_zip_bomb_limits() {
    let root = unique_temp_dir("rscode_vsix_bomb");
    let highly_compressible = vec![b'A'; 64 * 1024];
    let zip_bytes = build_zip(&[(
        "extension/big.txt",
        &highly_compressible,
        CompressionMethod::Deflated,
    )]);

    let ratio_err = extract_vsix_reader(
        Cursor::new(&zip_bytes),
        &root.join("ratio"),
        ArchiveLimits {
            max_compression_ratio: 10,
            ..ArchiveLimits::default()
        },
    )
    .expect_err("excessive compression ratio must fail");
    assert!(matches!(ratio_err, VsixError::ZipBomb(_)));

    let size_err = extract_vsix_reader(
        Cursor::new(&zip_bytes),
        &root.join("size"),
        ArchiveLimits {
            max_file_bytes: 1024,
            ..ArchiveLimits::default()
        },
    )
    .expect_err("file size cap must fail");
    assert!(matches!(size_err, VsixError::ZipBomb(_)));

    let count_zip = build_zip(&[
        ("extension/a.txt", b"a", CompressionMethod::Stored),
        ("extension/b.txt", b"b", CompressionMethod::Stored),
    ]);
    let count_err = extract_vsix_reader(
        Cursor::new(count_zip),
        &root.join("count"),
        ArchiveLimits {
            max_entries: 1,
            ..ArchiveLimits::default()
        },
    )
    .expect_err("entry count cap must fail");
    assert!(matches!(count_err, VsixError::ZipBomb(_)));

    let _ = fs::remove_dir_all(&root);
}

#[derive(Clone)]
struct MockTransport {
    responses: HashMap<String, Vec<u8>>,
    recorded_urls: Arc<Mutex<Vec<String>>>,
}

impl HttpTransport for MockTransport {
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>, VsixError> {
        self.recorded_urls.lock().expect("lock").push(url.to_owned());
        self.responses
            .get(url)
            .cloned()
            .ok_or_else(|| VsixError::Transport(format!("unexpected URL: {url}")))
    }
}

#[test]
fn open_vsx_client_searches_downloads_and_blocks_visualstudio_marketplace() {
    let vsix_bytes = synthesize_rich_vsix_bytes();
    let download_url =
        "https://open-vsx.org/api/acme/catppuccin-material-pack/1.2.3/file/acme.catppuccin-material-pack-1.2.3.vsix";
    let search_url = "https://open-vsx.org/api/-/search?query=catppuccin%20mocha&size=10";
    let detail_url = "https://open-vsx.org/api/acme/catppuccin-material-pack";

    let search_json = serde_json::json!({
        "totalSize": 1,
        "extensions": [{
            "namespace": "acme",
            "name": "catppuccin-material-pack",
            "version": "1.2.3",
            "displayName": "Catppuccin Material Pack",
            "downloadCount": 4200,
            "files": { "download": download_url }
        }]
    })
    .to_string();
    let detail_json = serde_json::json!({
        "namespace": "acme",
        "name": "catppuccin-material-pack",
        "version": "1.2.3",
        "files": { "download": download_url }
    })
    .to_string();

    let mut responses = HashMap::new();
    responses.insert(search_url.to_owned(), search_json.into_bytes());
    responses.insert(detail_url.to_owned(), detail_json.into_bytes());
    responses.insert(download_url.to_owned(), vsix_bytes.clone());

    let recorded = Arc::new(Mutex::new(Vec::new()));
    let client = OpenVsxClient::with_transport(MockTransport {
        responses,
        recorded_urls: Arc::clone(&recorded),
    });

    let hits = client.search("catppuccin mocha", 10).expect("search ok");
    assert_eq!(hits.total_size, 1);
    assert_eq!(hits.extensions[0].name, "catppuccin-material-pack");

    let detail = client
        .extension_detail("acme", "catppuccin-material-pack", None)
        .expect("detail ok");
    assert_eq!(detail.download_url(), Some(download_url));

    let downloaded = client.download_vsix(download_url).expect("download ok");
    assert_eq!(downloaded, vsix_bytes);

    // Explicit ADR-0002 Marketplace & non-OpenVSX domain rejection tests.
    for forbidden in [
        "https://marketplace.visualstudio.com/_apis/public/gallery/extensionquery",
        "https://publisher.gallery.vsassets.io/_apis/public/gallery",
        "https://visualstudio.com/extensions",
        "http://open-vsx.org/api/-/search?query=test",
        "https://evil-open-vsx.org/api/-/search",
        "https://open-vsx.org.evil.example/api/-/search",
        "https://user@open-vsx.org/api/-/search",
    ] {
        assert!(
            matches!(validate_open_vsx_url(forbidden), Err(VsixError::ForbiddenHost(_))),
            "expected ForbiddenHost for {forbidden}"
        );
        assert!(
            matches!(client.download_vsix(forbidden), Err(VsixError::ForbiddenHost(_))),
            "download_vsix must reject {forbidden}"
        );
    }
    assert!(validate_open_vsx_url("https://open-vsx.org/api/-/search?query=rust").is_ok());
    assert!(validate_open_vsx_url("https://cdn.open-vsx.org/ext.vsix").is_ok());
}

#[test]
fn vsix_extracts_safe_icon_and_rejects_icon_traversal() {
    let dest = unique_temp_dir("rscode_vsix_icon_ok");
    let png_1x1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
        0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
        0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
        0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99,
        0x3D, 0x1D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let good_manifest = r#"{
        "publisher": "acme",
        "name": "icon-demo",
        "version": "1.0.0",
        "description": "Demo icon extension",
        "icon": "./images/icon.png"
    }"#;
    let good_zip = build_zip(&[
        ("extension/package.json", good_manifest.as_bytes(), CompressionMethod::Stored),
        ("extension/images/icon.png", png_1x1, CompressionMethod::Stored),
    ]);
    let pkg = extract_vsix_reader(Cursor::new(good_zip), &dest, ArchiveLimits::default())
        .expect("extract icon vsix");
    let cached = pkg.install_dir.join(rscode_vsix::ICON_CACHE_SUBDIR).join("icon.png");
    assert!(cached.is_file(), "icon must be cached during unpack");
    let (fmt, bytes) = rscode_vsix::read_extension_icon(&pkg.install_dir).expect("read cached icon");
    assert_eq!(fmt, rscode_vsix::ExtensionIconFormat::Png);
    assert_eq!(bytes, png_1x1);
    assert_eq!(
        rscode_vsix::read_extension_description(&pkg.install_dir).as_deref(),
        Some("Demo icon extension")
    );

    // Path traversal inside package.json `"icon"` must be rejected.
    let bad_manifest = r#"{
        "publisher": "evil",
        "name": "bad-icon",
        "version": "1.0.0",
        "icon": "../../secret.png"
    }"#;
    let bad_zip = build_zip(&[(
        "extension/package.json",
        bad_manifest.as_bytes(),
        CompressionMethod::Stored,
    )]);
    let bad_dest = unique_temp_dir("rscode_vsix_icon_bad");
    let err = extract_vsix_reader(Cursor::new(bad_zip), &bad_dest, ArchiveLimits::default())
        .expect_err("traversal icon must be rejected");
    assert!(matches!(err, VsixError::UnsafePath(_)), "got {err:?}");

    let _ = fs::remove_dir_all(&dest);
    let _ = fs::remove_dir_all(&bad_dest);
}

#[test]
fn openvsx_icon_url_validation_and_disk_cache() {
    use rscode_vsix::{OpenVsxExtensionSummary, validate_open_vsx_icon_url};

    assert!(validate_open_vsx_icon_url("https://open-vsx.org/api/a/b/1.0/file/icon.png").is_ok());
    assert!(validate_open_vsx_icon_url("https://openvsxorg.blob.core.windows.net/icon.svg").is_ok());
    assert!(validate_open_vsx_icon_url("http://127.0.0.1:8080/icon.png").is_ok());
    assert!(validate_open_vsx_icon_url("http://localhost:9000/icon.svg").is_ok());
    for bad in [
        "https://marketplace.visualstudio.com/icon.png",
        "https://publisher.gallery.vsassets.io/icon.png",
        "https://evil.example/icon.png",
        "http://open-vsx.org/icon.png",
        "https://user@open-vsx.org/icon.png",
    ] {
        assert!(
            matches!(validate_open_vsx_icon_url(bad), Err(VsixError::ForbiddenHost(_))),
            "expected ForbiddenHost for {bad}"
        );
    }

    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#00F"/></svg>"##;
    let icon_url = "https://open-vsx.org/api/acme/demo/1.0.0/file/icon.svg";
    let mut responses = HashMap::new();
    responses.insert(icon_url.to_owned(), svg.to_vec());
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let client = OpenVsxClient::with_transport(MockTransport {
        responses,
        recorded_urls: Arc::clone(&recorded),
    });

    let summary = OpenVsxExtensionSummary {
        namespace: "acme".to_owned(),
        name: "demo".to_owned(),
        version: "1.0.0".to_owned(),
        files: HashMap::from([("icon".to_owned(), icon_url.to_owned())]),
        ..Default::default()
    };
    assert_eq!(summary.icon_url(), Some(icon_url));

    let cache_dir = unique_temp_dir("rscode_openvsx_icon_cache");
    let first = client
        .fetch_and_cache_icon(icon_url, &cache_dir, "acme.demo")
        .expect("fetch icon");
    assert!(first.is_file());
    assert_eq!(recorded.lock().unwrap().len(), 1);
    let second = client
        .fetch_and_cache_icon(icon_url, &cache_dir, "acme.demo")
        .expect("reuse cached icon");
    assert_eq!(first, second);
    assert_eq!(recorded.lock().unwrap().len(), 1, "cached icon must not refetch");
    let _ = fs::remove_dir_all(&cache_dir);
}
