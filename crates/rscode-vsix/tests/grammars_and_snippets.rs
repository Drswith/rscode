//! End-to-end tests for pure-Rust `syntect (default-fancy)` dual-track TextMate grammars
//! (Vue, Prisma, Dockerfile, WGSL, XML plist), `language-configuration.json`, and `snippets`.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ropey::Rope;
use rscode_core::snippets::{SnippetContext, apply_snippet_to_buffer, expand_snippet};
use rscode_core::{BufferId, Selection, SelectionSet, TextBuffer};
use rscode_syntax::{
    CaptureStyleId, SyntaxEngineTrack, TextMateGrammarRegistry, textmate_scope_to_capture_style_id,
};
use rscode_theme::{Rgba8, SyntaxCapture, ThemePackage};
use rscode_vsix::{
    ExtensionRegistry, load_language_configuration_path, load_snippets_path,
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

const VUE_GRAMMAR: &str = r##"{
  "name": "Vue",
  "scopeName": "text.html.vue",
  "fileTypes": ["vue"],
  "patterns": [
    { "begin": "<!--", "end": "-->", "name": "comment.block.html" },
    { "match": "</?([a-zA-Z][\\w-]*)", "captures": { "1": { "name": "entity.name.tag.vue" } } },
    { "match": "\\b(const|let|export|default)\\b", "name": "keyword.control.vue" },
    { "match": "\"[^\"]*\"", "name": "string.quoted.double.vue" },
    { "match": "\\b(lang|class|ref)\\b(?==)", "name": "entity.other.attribute-name.vue" }
  ]
}"##;

const PRISMA_GRAMMAR: &str = r##"{
  "name": "Prisma",
  "scopeName": "source.prisma",
  "fileTypes": ["prisma"],
  "patterns": [
    { "match": "//.*$", "name": "comment.line.double-slash.prisma" },
    { "match": "\\b(model|enum|datasource|generator)\\b", "name": "keyword.prisma" },
    { "match": "\\b(String|Int|Boolean|DateTime)\\b", "name": "support.type.prisma" },
    { "match": "@[a-zA-Z_][\\w.]*", "name": "entity.name.function.decorator.prisma" },
    { "match": "\"[^\"]*\"", "name": "string.quoted.double.prisma" }
  ]
}"##;

const DOCKERFILE_GRAMMAR: &str = r##"{
  "name": "Dockerfile",
  "scopeName": "source.dockerfile",
  "fileTypes": ["Dockerfile", "dockerfile"],
  "patterns": [
    { "match": "#.*$", "name": "comment.line.number-sign.dockerfile" },
    { "match": "\\b(FROM|AS|RUN|COPY|WORKDIR|CMD|ENV|EXPOSE)\\b", "name": "keyword.control.dockerfile" },
    { "match": "\"[^\"]*\"", "name": "string.quoted.double.dockerfile" },
    { "match": "\\b[0-9]+\\b", "name": "constant.numeric.dockerfile" }
  ]
}"##;

const WGSL_GRAMMAR: &str = r##"{
  "name": "WGSL",
  "scopeName": "source.wgsl",
  "fileTypes": ["wgsl"],
  "patterns": [
    { "match": "//.*$", "name": "comment.line.double-slash.wgsl" },
    { "match": "\\b(fn|let|var|struct|return|if|else)\\b", "name": "keyword.wgsl" },
    { "match": "\\b(f32|i32|u32|vec3f|vec4f)\\b", "name": "support.type.wgsl" },
    { "match": "\\b[0-9]+(\\.[0-9]+)?\\b", "name": "constant.numeric.wgsl" },
    { "match": "@(vertex|fragment|compute|builtin)\\b", "name": "entity.other.attribute-name.wgsl" }
  ]
}"##;

const INI_PLIST_GRAMMAR: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>name</key>
  <string>Custom INI</string>
  <key>scopeName</key>
  <string>source.custom-ini</string>
  <key>fileTypes</key>
  <array>
    <string>ini</string>
  </array>
  <key>patterns</key>
  <array>
    <dict>
      <key>match</key>
      <string>;.*$</string>
      <key>name</key>
      <string>comment.line.semicolon.ini</string>
    </dict>
    <dict>
      <key>match</key>
      <string>\[[^\]]+\]</string>
      <key>name</key>
      <string>entity.name.tag.ini</string>
    </dict>
  </array>
</dict>
</plist>"##;

fn assert_spans_sorted(line_highlights: &[Vec<rscode_syntax::HighlightSpan>]) {
    for (idx, spans) in line_highlights.iter().enumerate() {
        let mut prev_end = 0_usize;
        for span in spans {
            assert!(
                span.byte_range.start < span.byte_range.end,
                "line {idx}: empty span {span:?}"
            );
            assert!(
                span.byte_range.start >= prev_end,
                "line {idx}: unsorted/overlapping span {span:?} after {prev_end}"
            );
            prev_end = span.byte_range.end;
        }
    }
}

#[test]
fn syntect_dual_track_highlights_vue_prisma_dockerfile_wgsl_and_plist() {
    let mut reg = TextMateGrammarRegistry::new();
    let vue_scope = reg.load_tm_language_json(VUE_GRAMMAR).expect("vue");
    let prisma_scope = reg.load_tm_language_json(PRISMA_GRAMMAR).expect("prisma");
    let docker_scope = reg
        .load_tm_language_json_with_bindings(
            DOCKERFILE_GRAMMAR,
            &[],
            &["Dockerfile".to_owned()],
        )
        .expect("dockerfile");
    let wgsl_scope = reg.load_tm_language_json(WGSL_GRAMMAR).expect("wgsl");
    let ini_scope = reg.load_tm_language_xml(INI_PLIST_GRAMMAR).expect("ini plist");

    // Dual-track routing: built-in Rust stays on Tree-sitter; long-tail languages use syntect.
    assert_eq!(
        reg.select_track_for_path(Path::new("src/main.rs")),
        SyntaxEngineTrack::TreeSitterNative
    );
    assert_eq!(
        reg.select_track_for_path(Path::new("App.vue")),
        SyntaxEngineTrack::SyntectFancyRegex {
            scope_name: vue_scope.clone()
        }
    );
    assert_eq!(
        reg.select_track_for_path(Path::new("schema.prisma")),
        SyntaxEngineTrack::SyntectFancyRegex {
            scope_name: prisma_scope.clone()
        }
    );
    assert_eq!(
        reg.select_track_for_path(Path::new("Dockerfile")),
        SyntaxEngineTrack::SyntectFancyRegex {
            scope_name: docker_scope.clone()
        }
    );
    assert_eq!(
        reg.select_track_for_path(Path::new("shader.wgsl")),
        SyntaxEngineTrack::SyntectFancyRegex {
            scope_name: wgsl_scope.clone()
        }
    );
    assert_eq!(
        reg.select_track_for_path(Path::new("config.ini")),
        SyntaxEngineTrack::SyntectFancyRegex {
            scope_name: ini_scope.clone()
        }
    );

    let dark = ThemePackage::dark_modern();
    let cases = [
        (
            vue_scope.as_str(),
            "<!-- comment -->\n<template class=\"app\">\n  <script lang=\"ts\">export const msg = \"hi\"</script>\n</template>\n",
            &[
                SyntaxCapture::Comment,
                SyntaxCapture::Tag,
                SyntaxCapture::Attribute,
                SyntaxCapture::KeywordControl,
                SyntaxCapture::String,
            ][..],
        ),
        (
            prisma_scope.as_str(),
            "// User model\nmodel User {\n  id Int @id\n  email String @unique\n}\n",
            &[
                SyntaxCapture::Comment,
                SyntaxCapture::Keyword,
                SyntaxCapture::BuiltinType,
                SyntaxCapture::Function,
            ][..],
        ),
        (
            docker_scope.as_str(),
            "# Build image\nFROM rust:1.85 AS builder\nEXPOSE 8080\nCMD [\"app\"]\n",
            &[
                SyntaxCapture::Comment,
                SyntaxCapture::KeywordControl,
                SyntaxCapture::Number,
                SyntaxCapture::String,
            ][..],
        ),
        (
            wgsl_scope.as_str(),
            "// Fragment shader\n@fragment\nfn main() -> vec4f {\n  let alpha: f32 = 1.0;\n  return vec4f(alpha);\n}\n",
            &[
                SyntaxCapture::Comment,
                SyntaxCapture::Attribute,
                SyntaxCapture::Keyword,
                SyntaxCapture::BuiltinType,
                SyntaxCapture::Number,
            ][..],
        ),
        (
            ini_scope.as_str(),
            "; config\n[server]\nport=8080\n",
            &[SyntaxCapture::Comment, SyntaxCapture::Tag][..],
        ),
    ];

    for (scope, src, required_captures) in cases {
        let rope = Rope::from_str(src);
        let snap = reg
            .highlight_rope(BufferId(1), 1, scope, &rope)
            .expect("highlight_rope");
        assert_spans_sorted(&snap.line_highlights);
        let seen: HashSet<CaptureStyleId> = snap
            .line_highlights
            .iter()
            .flat_map(|line| line.iter().map(|s| s.style_id))
            .collect();
        for cap in required_captures {
            assert!(
                seen.contains(&cap.style_id()),
                "scope `{scope}` missing expected capture {cap:?}; seen={seen:?}"
            );
            // Confirm capture style ID maps cleanly into rscode-theme colors.
            assert!(dark.style_for(cap.style_id()).fg.is_some());
        }
    }

    assert_eq!(
        textmate_scope_to_capture_style_id("comment.block.html"),
        SyntaxCapture::Comment.style_id()
    );
    assert_eq!(
        dark.style_for(textmate_scope_to_capture_style_id("comment.block.html"))
            .fg,
        Some(Rgba8::rgb(0x6A9955))
    );
}

#[test]
fn loads_vsix_language_config_and_expands_snippets_with_multi_cursor() {
    let root = unique_temp_dir("rscode_vsix_lang_snip");
    let vsix_path = root.join("prisma-pack.vsix");

    let package_json = r#"{
        "publisher": "prisma",
        "name": "prisma-declarative",
        "version": "0.1.0",
        "contributes": {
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
            ]
        }
    }"#;

    let lang_cfg_json = r#"{
        // Prisma comment and bracket rules
        "comments": {
            "lineComment": "//",
            "blockComment": ["/*", "*/"],
        },
        "brackets": [["{", "}"], ["(", ")"]],
        "autoClosingPairs": [
            { "open": "{", "close": "}", "notIn": ["string"] },
            ["\"", "\""],
        ],
        "surroundingPairs": [["{", "}"], ["\"", "\""]]
    }"#;

    let snippets_json = r#"{
        // Model snippet
        "Prisma Model": {
            "prefix": ["model", "mdl"],
            "body": [
                "// File: ${TM_FILENAME}",
                "model ${1:User} {",
                "  id Int @id",
                "  // ref $1",
                "  $0",
                "}",
            ],
            "description": "Insert a Prisma model block"
        }
    }"#;

    let mut zip_buf = Cursor::new(Vec::new());
    {
        let mut w = ZipWriter::new(&mut zip_buf);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, body) in [
            ("extension/package.json", package_json.as_bytes()),
            ("extension/language-configuration.json", lang_cfg_json.as_bytes()),
            ("extension/syntaxes/prisma.tmLanguage.json", PRISMA_GRAMMAR.as_bytes()),
            ("extension/snippets/prisma.json", snippets_json.as_bytes()),
        ] {
            w.start_file(name, opts).expect("start_file");
            w.write_all(body).expect("write_all");
        }
        w.finish().expect("finish");
    }
    let mut file = File::create(&vsix_path).expect("create vsix");
    file.write_all(&zip_buf.into_inner()).expect("write vsix");

    let registry = ExtensionRegistry::new(root.join("exts"));
    let installed = registry.install_vsix_file(&vsix_path).expect("install");
    let ext_dir = installed.install_dir.join("extension");

    // 1. Verify language-configuration.json
    let cfg_rel = installed.contributes.languages[0]
        .configuration
        .as_deref()
        .expect("configuration path");
    let cfg = load_language_configuration_path(&ext_dir.join(cfg_rel)).expect("parse lang cfg");
    assert_eq!(cfg.comments.line_comment.as_deref(), Some("//"));
    assert_eq!(
        cfg.comments.block_comment,
        Some(("/*".to_owned(), "*/".to_owned()))
    );
    assert_eq!(cfg.brackets.len(), 2);
    assert_eq!(cfg.auto_closing_pairs.len(), 2);
    assert_eq!(cfg.auto_closing_pairs[0].not_in, vec!["string"]);
    assert_eq!(cfg.surrounding_pairs.len(), 2);

    // 2. Verify snippets/*.json loading & expansion
    let snippets = load_snippets_path(&ext_dir.join(&installed.contributes.snippets[0].path))
        .expect("load snippets");
    assert_eq!(snippets.len(), 1);
    assert_eq!(snippets[0].prefix, vec!["model", "mdl"]);
    let ctx = SnippetContext::from_path(Path::new("prisma/schema.prisma"));
    let expanded = expand_snippet(&snippets[0].body, &ctx);
    assert!(expanded.text.starts_with("// File: schema.prisma\nmodel User {\n"));
    assert_eq!(expanded.tabstops[0].index, 1);
    assert_eq!(expanded.tabstops[0].ranges.len(), 2, "linked $1 tabstops must stay paired");

    // 3. Verify multi-cursor snippet application in TextBuffer
    let mut buf = TextBuffer::from_str(BufferId(7), "\n\n");
    buf.set_selections(SelectionSet::from_selections(
        vec![Selection::caret(0), Selection::caret(2)],
        0,
    ));
    let multi = apply_snippet_to_buffer(&mut buf, "model ${1:Item} { $0 }", &ctx);
    assert!(multi.delta.changed);
    assert_eq!(buf.text(), "model Item {  }\n\nmodel Item {  }");
    assert_eq!(multi.step_selections[0].as_slice().len(), 2);

    let _ = fs::remove_dir_all(&root);
}
