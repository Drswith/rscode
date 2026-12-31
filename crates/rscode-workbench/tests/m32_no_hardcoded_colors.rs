//! ADR-0014 §2.2 — scan production Rust, including code following inline test modules.
use regex::Regex;
use std::{fs, path::Path, sync::LazyLock};

fn production(src: &str) -> String {
    // Ignore delimiters inside comments, strings and char literals when balancing test items.
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r####"(?s)//[^\n]*|/\*.*?\*/|r###".*?"###|r##".*?"##|r#".*?"#|"(?:\\.|[^"\\])*"|'[{};]'|#\s*\[\s*(?:test|cfg\s*\(\s*test\s*\))\s*\]|[{};]"####
        ).unwrap()
    });
    let mut out = String::new();
    let mut pos = 0;
    let mut skip = false;
    let mut depth = 0;
    for token in TOKENS.find_iter(src) {
        if !skip {
            out.push_str(&src[pos..token.start()]);
        }
        pos = token.end();
        match token.as_str() {
            "{" if skip => depth += 1,
            "}" if skip => {
                depth -= 1;
                skip = depth != 0;
            }
            ";" if skip && depth == 0 => skip = false,
            "{" | "}" | ";" if !skip => out.push_str(token.as_str()),
            attr if attr.starts_with('#') => skip = true,
            literal if !skip && literal.starts_with('"') => out.push_str(literal),
            _ => {}
        }
    }
    if !skip {
        out.push_str(&src[pos..]);
    }
    out
}

#[test]
fn no_literal_ui_colors() {
    let raw = Regex::new(concat!(
        r"\b(?:Color|Rgba8)\s*::\s*(?:hex|rgba?|new|from_rgba?)\s*\(\s*(?:if\b|[0-9])",
        r"|\b(?:Color|Rgba8)\s*\{\s*r:\s*\d",
        r##"|"#[\da-fA-F]{6}(?:[\da-fA-F]{2})?""##,
    ))
    .unwrap();
    let external = Regex::new(r"(?m)^\s*#\[cfg\(test\)\]\s*mod\s+(\w+)\s*;").unwrap();
    let mut test_modules = Vec::new();
    let mut sources = Vec::new();
    let sample = production(
        "#[cfg(test)] mod t { fn x(){ Color::hex(1); } } // Color::rgb(0)\nfn draw(){ Rgba8::rgba(0xff001122); }",
    );
    assert_eq!(raw.find_iter(&sample).count(), 1);
    let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let source = fs::read_to_string(&path).unwrap();
            let base = if path.ends_with("mod.rs") || path.ends_with("lib.rs") {
                dir.clone()
            } else {
                path.with_extension("")
            };
            for module in external.captures_iter(&source) {
                test_modules.push(base.join(&module[1]));
            }
            sources.push((path, source));
        }
    }
    for (path, source) in sources {
        if test_modules
            .iter()
            .any(|module| path.starts_with(module) || path == module.with_extension("rs"))
        {
            continue;
        }
        let mut code = production(&source);
        // Transparent fills, black modal shadows and a white alpha-only glyph raster.
        code = code
            .replace("Color::hex(0x000000).alpha(0.0)", "")
            .replace("Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }", "");
        if path.ends_with("group_modal.rs") {
            for shadow in [
                ".shadow(10, 4, Color::hex(0x000000).alpha(0.35))",
                ".shadow(16, 6, Color::hex(0x000000).alpha(0.45))",
            ] {
                code = code.replace(shadow, "");
            }
        }
        if path.ends_with("editor_canvas/decorations.rs") {
            code = code.replacen("cpui::Color::hex(0xffffff)", "", 1);
        }
        if let Some(m) = raw.find(&code) {
            panic!("raw color in {path:?}: {}", m.as_str());
        }
    }
}
