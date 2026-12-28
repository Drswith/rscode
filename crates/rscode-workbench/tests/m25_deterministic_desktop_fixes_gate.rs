//! Deterministic M25 (`ADR-0013` / `DRS-375`) desktop fix invariants.
//!
//! Covers:
//! - `#3` All-repo Codicon 100% existence gate (`codicon_mapping.json`, `codicon.ttf` cmap +
//!   non-empty `glyf` contours, `vsc_ui::codicon_glyph`, and source-wide call-site audit).
//! - `#8` Unified desktop system UI font (`SF Pro` on macOS) with retained `WorkbenchFontKinds`,
//!   zero `measure(SF Pro)` vs `draw(Font::ui)` split in `panel_tab_bar.rs`, and platform default
//!   monospace font/size aligned with `specs/vscode-1.151.1-ref/ref-core-settings.json`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use cpui::{FontKind, FontSpec};
use rscode_theme::{CODICON_TTF_BYTES, IconThemeProvider, VsCodeIconTheme};
use rscode_workbench::vsc_ui::codicon_glyph;
use rscode_workbench::{
    EffectiveEditorSettings, EffectiveTerminalSettings, PLATFORM_DEFAULT_MONO_FONT_SIZE,
    WorkbenchApp,
};
use rscode_workspace::ResolvedSettings;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

/// Pure-Rust TrueType `cmap` + `loca`/`glyf` parser returning every codepoint backed by a
/// non-zero glyph ID and non-empty outline/composite data in `codicon.ttf`.
fn parse_ttf_nonempty_codepoints(ttf: &[u8]) -> BTreeMap<u32, (u16, usize)> {
    let u16_at = |off: usize| -> u16 { u16::from_be_bytes([ttf[off], ttf[off + 1]]) };
    let i16_at = |off: usize| -> i16 { i16::from_be_bytes([ttf[off], ttf[off + 1]]) };
    let u32_at = |off: usize| -> u32 {
        u32::from_be_bytes([ttf[off], ttf[off + 1], ttf[off + 2], ttf[off + 3]])
    };

    let num_tables = usize::from(u16_at(4));
    let mut tables = HashMap::new();
    for i in 0..num_tables {
        let base = 12 + i * 16;
        let tag = std::str::from_utf8(&ttf[base..base + 4]).unwrap_or_default();
        let offset = u32_at(base + 8) as usize;
        let length = u32_at(base + 12) as usize;
        tables.insert(tag, (offset, length));
    }
    let (cmap_off, _) = tables["cmap"];
    let (head_off, _) = tables["head"];
    let (loca_off, _) = tables["loca"];
    let idx_to_loc_fmt = u16_at(head_off + 50);

    let glyf_len = |gid: u16| -> usize {
        let g = usize::from(gid);
        if idx_to_loc_fmt == 0 {
            let a = usize::from(u16_at(loca_off + g * 2)) * 2;
            let b = usize::from(u16_at(loca_off + (g + 1) * 2)) * 2;
            b.saturating_sub(a)
        } else {
            let a = u32_at(loca_off + g * 4) as usize;
            let b = u32_at(loca_off + (g + 1) * 4) as usize;
            b.saturating_sub(a)
        }
    };

    let mut result = BTreeMap::new();
    let num_sub = usize::from(u16_at(cmap_off + 2));
    for i in 0..num_sub {
        let sub_off = u32_at(cmap_off + 4 + i * 8 + 4) as usize;
        let off = cmap_off + sub_off;
        match u16_at(off) {
            4 => {
                let seg_count = usize::from(u16_at(off + 6)) / 2;
                let ends_off = off + 14;
                let starts_off = ends_off + seg_count * 2 + 2;
                let deltas_off = starts_off + seg_count * 2;
                let ranges_off = deltas_off + seg_count * 2;
                for s_idx in 0..seg_count {
                    let start = u32::from(u16_at(starts_off + s_idx * 2));
                    let end = u32::from(u16_at(ends_off + s_idx * 2));
                    if start == 0xFFFF {
                        continue;
                    }
                    let delta = i32::from(i16_at(deltas_off + s_idx * 2));
                    let range = usize::from(u16_at(ranges_off + s_idx * 2));
                    for cp in start..=end {
                        let gid = if range == 0 {
                            ((cp as i32 + delta) & 0xFFFF) as u16
                        } else {
                            let gpos = ranges_off + s_idx * 2 + range + ((cp - start) as usize) * 2;
                            let raw = u16_at(gpos);
                            if raw == 0 {
                                0
                            } else {
                                ((i32::from(raw) + delta) & 0xFFFF) as u16
                            }
                        };
                        if gid != 0 {
                            let bytes = glyf_len(gid);
                            if bytes > 0 {
                                result.insert(cp, (gid, bytes));
                            }
                        }
                    }
                }
            }
            12 => {
                let num_groups = u32_at(off + 12) as usize;
                for g in 0..num_groups {
                    let base = off + 16 + g * 12;
                    let start = u32_at(base);
                    let end = u32_at(base + 4);
                    let start_gid = u32_at(base + 8);
                    for cp in start..=end {
                        let gid = u16::try_from(start_gid + (cp - start)).unwrap_or(0);
                        if gid != 0 {
                            let bytes = glyf_len(gid);
                            if bytes > 0 {
                                result.insert(cp, (gid, bytes));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    result
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Extracts quoted string literal args passed as the codicon name to `callee` at argument index
/// `arg_index` (0-based), handling multiline calls cleanly without regex dependencies.
fn extract_literal_call_args(src: &str, callee: &str, arg_index: usize) -> Vec<String> {
    let mut found = Vec::new();
    let needle = format!("{callee}(");
    let mut pos = 0;
    while let Some(rel) = src[pos..].find(&needle) {
        let call_start = pos + rel;
        // Avoid matching suffix identifiers (e.g., `foo_render_codicon`).
        if call_start > 0 {
            let prev = src.as_bytes()[call_start - 1];
            if prev.is_ascii_alphanumeric() || prev == b'_' {
                pos = call_start + needle.len();
                continue;
            }
        }
        let open = call_start + needle.len();
        let bytes = src.as_bytes();
        let mut depth = 0i32;
        let mut cur_arg = 0usize;
        let mut arg_start = open;
        let mut i = open;
        while i < bytes.len() {
            match bytes[i] {
                b'"' => {
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == b'\\' {
                            i += 2;
                            continue;
                        }
                        if bytes[i] == b'"' {
                            break;
                        }
                        i += 1;
                    }
                }
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    if depth == 0 && bytes[i] == b')' {
                        if cur_arg == arg_index {
                            let arg = src[arg_start..i].trim();
                            if let Some(lit) = arg.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
                            {
                                found.push(lit.to_owned());
                            }
                        }
                        break;
                    }
                    depth -= 1;
                }
                b',' if depth == 0 => {
                    if cur_arg == arg_index {
                        let arg = src[arg_start..i].trim();
                        if let Some(lit) = arg.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                            found.push(lit.to_owned());
                        }
                        break;
                    }
                    cur_arg += 1;
                    arg_start = i + 1;
                }
                _ => {}
            }
            i += 1;
        }
        pos = open;
    }
    found
}

#[test]
fn m25_all_codicon_names_exist_in_ttf_mapping() {
    let root = workspace_root();
    let ttf_codepoints = parse_ttf_nonempty_codepoints(CODICON_TTF_BYTES);
    assert!(
        ttf_codepoints.len() >= 500,
        "expected embedded codicon.ttf to contain >= 500 glyphs, got {}",
        ttf_codepoints.len()
    );

    // 1. Every entry in `codicon_mapping.json` must map to a real non-empty glyph in `codicon.ttf`.
    let mapping_path = root.join("crates/rscode-theme/assets/icons/codicon_mapping.json");
    let mapping: BTreeMap<String, u32> =
        serde_json::from_str(&fs::read_to_string(&mapping_path).expect("read codicon_mapping.json"))
            .expect("parse codicon_mapping.json");
    let mut broken_mapping = Vec::new();
    for (name, &cp) in &mapping {
        if !ttf_codepoints.contains_key(&cp) {
            if name == "blank" && cp == 0xec03 {
                // `blank` is intentionally an empty spacer glyph (non-zero GID, 0 contour bytes).
                continue;
            }
            broken_mapping.push(format!("{name} -> 0x{cp:x}"));
        }
    }
    assert!(
        broken_mapping.is_empty(),
        "codicon_mapping.json entries missing from codicon.ttf: {broken_mapping:?}"
    );

    // Explicitly guard `git-fetch` (ADR-0013 §2.3(1): previously 0xf101 / GID 0 tofu box).
    let git_fetch_cp = mapping["git-fetch"];
    assert_eq!(git_fetch_cp, 0xecb2, "git-fetch must match codiconsLibrary.ts (0xecb2)");
    assert!(ttf_codepoints.contains_key(&git_fetch_cp));

    // 2. Scan every `.rs` file in `crates/rscode-workbench/src/` for literal codicon call sites.
    let icons = VsCodeIconTheme::builtin();
    let mut rs_files = Vec::new();
    collect_rs_files(&root.join("crates/rscode-workbench/src"), &mut rs_files);
    rs_files.sort();
    assert!(!rs_files.is_empty());

    let mut audited = BTreeSet::new();
    let mut missing = Vec::new();
    for file in &rs_files {
        let src = fs::read_to_string(file).expect("read rs source");
        let calls = [
            extract_literal_call_args(&src, "render_codicon", 3),
            extract_literal_call_args(&src, "codicon_glyph", 0),
            extract_literal_call_args(&src, "codicon_char", 0),
            extract_literal_call_args(&src, "render_codicon_or_fallback", 1),
        ];
        for name in calls.into_iter().flatten() {
            audited.insert(name.clone());
            match icons.codicon_char(&name) {
                Some(ch) if ttf_codepoints.contains_key(&u32::from(ch)) => {}
                Some(ch) => missing.push(format!(
                    "{}: `{name}` -> U+{:04X} absent from codicon.ttf",
                    file.display(),
                    u32::from(ch)
                )),
                None => missing.push(format!("{}: `{name}` missing from mapping", file.display())),
            }
        }
    }

    // 3. Also guard `codicon_glyph` table entries (including `folder` used by breadcrumb_picker).
    assert_eq!(codicon_glyph("folder"), Some('\u{ea83}'));
    for name in [
        "light-bulb",
        "new-file",
        "search",
        "close",
        "symbol-method",
        "arrow-left",
        "arrow-right",
        "check",
        "case-sensitive",
        "chevron-down",
        "chevron-right",
        "folder",
        "clear-all",
        "collapse-all",
        "preserve-case",
        "refresh",
        "regex",
        "replace-all",
        "replace",
        "whole-word",
        "selection",
        "list-tree",
        "layout-panel",
        "layout-sidebar-left",
        "layout-sidebar-right",
        "layout-sidebar-right-off",
        "layout-panel-off",
        "layout-sidebar-left-off",
    ] {
        let ch = codicon_glyph(name).unwrap_or_else(|| panic!("codicon_glyph({name:?}) is None"));
        assert_eq!(icons.codicon_char(name), Some(ch), "codicon_glyph mismatch for `{name}`");
        assert!(
            ttf_codepoints.contains_key(&u32::from(ch)),
            "codicon_glyph({name:?}) not in codicon.ttf"
        );
    }

    assert!(
        audited.len() >= 30,
        "expected >= 30 distinct literal codicon names across workbench, got {}",
        audited.len()
    );
    assert!(
        missing.is_empty(),
        "workbench codicon audit failed:\n{}",
        missing.join("\n")
    );
}

#[test]
fn m25_desktop_fonts_unified_and_kinds_retained() {
    let (fonts, kinds) = WorkbenchApp::desktop_fonts_with_kinds();
    let (options, opt_kinds) = WorkbenchApp::window_options_with_fonts(1280, 800);

    assert_eq!(kinds, opt_kinds);
    assert_eq!(options.fonts, fonts);

    let stack_idx = |k: FontKind| match k {
        FontKind::Custom(i) => Some(usize::from(i)),
        _ => None,
    };
    let codicon_idx = stack_idx(kinds.codicon).expect("codicon must be a registered custom stack");
    let seti_idx = stack_idx(kinds.seti).expect("seti must be a registered custom stack");
    assert_ne!(codicon_idx, seti_idx);
    assert!(codicon_idx < fonts.stacks.len());
    assert!(seti_idx < fonts.stacks.len());

    #[cfg(target_os = "macos")]
    {
        let sys_idx = stack_idx(kinds.system).expect("macOS system font must be custom stack");
        assert!(sys_idx < fonts.stacks.len());
        assert_eq!(fonts.ui, vec![FontSpec::Name("SF Pro".into())]);
        assert_eq!(fonts.mono.first(), Some(&FontSpec::Name("Menlo".into())));
    }

    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(kinds);
    assert_eq!(app.font_kinds(), kinds);
}

#[test]
fn m25_panel_tab_bar_uses_unified_measure_and_draw_font() {
    let path = workspace_root().join("crates/rscode-workbench/src/panel_tab_bar.rs");
    let src = fs::read_to_string(&path).expect("read panel_tab_bar.rs");
    let start = src
        .find("fn panel_label(")
        .expect("panel_label function exists");
    let rest = &src[start..];
    let body = &rest[..rest.find("\npub(super) fn ").unwrap_or(rest.len())];
    assert!(
        !body.contains("Font::ui("),
        "panel_label must not mix Font::ui with system_font() measurement"
    );
    assert!(
        body.contains("system_font()"),
        "panel_label must measure and draw with system_font()"
    );
    assert!(
        body.contains(".font(font.kind)") && body.contains(".letter_spacing(font.letter_spacing)"),
        "panel_label must draw with the exact Font kind and letter_spacing it measured"
    );
}

#[test]
fn m25_platform_default_mono_font_size_matches_ref_core_settings() {
    let ref_path = workspace_root().join("specs/vscode-1.151.1-ref/ref-core-settings.json");
    let raw = fs::read_to_string(&ref_path).expect("read ref-core-settings.json");
    let json: serde_json::Value = serde_json::from_str(&raw).expect("parse ref-core-settings.json");
    let entries = json
        .get("settings")
        .and_then(|v| v.as_array())
        .expect("ref-core-settings settings array");
    let chat_editor_fs = entries
        .iter()
        .find(|e| e.get("key").and_then(|k| k.as_str()) == Some("chat.editor.fontSize"))
        .and_then(|e| e.get("default"))
        .and_then(|d| d.as_str())
        .expect("chat.editor.fontSize default");
    assert_eq!(
        chat_editor_fs, "Wt?12:14",
        "expected upstream macOS=12 / non-macOS=14 default expression"
    );

    let expected = if cfg!(target_os = "macos") {
        12.0
    } else {
        14.0
    };
    assert_eq!(PLATFORM_DEFAULT_MONO_FONT_SIZE, expected);

    let defaults = ResolvedSettings::default();
    let editor = EffectiveEditorSettings::from_resolved(&defaults, None);
    assert_eq!(editor.render.font_size, expected);
    assert_eq!(
        editor.font_family,
        "Menlo, Monaco, 'Courier New', monospace"
    );

    let terminal = EffectiveTerminalSettings::default();
    assert_eq!(terminal.font_size, expected);
    assert_eq!(
        EffectiveTerminalSettings::from_resolved(&defaults).font_size,
        expected
    );

    // Explicit `editor.fontSize: 13` override (used by frozen visual gates) still wins.
    let explicit = ResolvedSettings::from_jsonc_layers(
        Some(r#"{ "editor.fontSize": 13 }"#),
        None,
    )
    .expect("resolve explicit settings");
    assert_eq!(
        EffectiveEditorSettings::from_resolved(&explicit, None)
            .render
            .font_size,
        13.0
    );
}
