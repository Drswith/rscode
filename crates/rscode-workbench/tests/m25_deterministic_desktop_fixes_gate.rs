//! Deterministic M25 (`ADR-0013` / `DRS-375`) desktop fix invariants.
//!
//! Covers:
//! - `#3` All-repo Codicon 100% existence gate (`codicon_mapping.json`, `codicon.ttf` cmap GID +
//!   outline/composite data, `vsc_ui::codicon_glyph` including all panel icons, and source-wide
//!   call-site audit including `and_then(...codicon_glyph)`).
//! - `#8` Unified desktop system UI font (`SF Pro` with `trak` on macOS) with retained
//!   `WorkbenchFontKinds`, active thread-local font activation, unified measure/draw fonts in
//!   `panel_tab_bar.rs` & Classic panel tab measurement, and platform-aware default monospace
//!   font family/size matching `$VSCODE_SRC` `fontInfo.ts:222-241` & `terminalConfiguration.ts:44`.

#[path = "m25_fixes/t2_bars.rs"]
mod t2_bars;
#[path = "m25_fixes/t1_hover.rs"]
mod t1_hover;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cpui::FontKind;
use rscode_theme::{CODICON_TTF_BYTES, IconThemeProvider, VsCodeIconTheme};
use rscode_workbench::diff_editor::DiffRenderOptions;
use rscode_workbench::vsc_ui::{active_system_font, codicon_glyph};
use rscode_workbench::{
    EDITOR_FONT_SIZE, EffectiveEditorSettings, EffectiveTerminalSettings,
    PLATFORM_DEFAULT_MONO_FONT_SIZE, TERMINAL_FONT_SIZE, WorkbenchApp, WorkbenchFontKinds,
};
use rscode_workspace::{
    DEFAULT_EDITOR_FONT_FAMILY, DEFAULT_MONO_FONT_SIZE, ResolvedSettings, find_descriptor,
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

/// Pure-Rust TrueType `cmap` + `loca`/`glyf` parser returning every codepoint mapped to a
/// non-zero glyph ID along with its raw `glyf` byte length.
fn parse_ttf_cmap(ttf: &[u8]) -> BTreeMap<u32, (u16, usize)> {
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
                            result.insert(cp, (gid, glyf_len(gid)));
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
                            result.insert(cp, (gid, glyf_len(gid)));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    result
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// Extracts quoted string literal args passed as the codicon name to `callee` at argument index
/// `arg_index` (0-based), handling multiline calls without regex dependencies.
fn extract_literal_call_args(src: &str, callee: &str, arg_index: usize) -> Vec<String> {
    let mut found = Vec::new();
    let needle = format!("{callee}(");
    let mut pos = 0;
    while let Some(rel) = src[pos..].find(&needle) {
        let call_start = pos + rel;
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

fn assert_in_codicon_glyph_and_ttf(
    name: &str,
    icons: &VsCodeIconTheme,
    ttf_cmap: &BTreeMap<u32, (u16, usize)>,
) {
    let ch = codicon_glyph(name).unwrap_or_else(|| panic!("codicon_glyph({name:?}) returned None"));
    assert_eq!(
        icons.codicon_char(name),
        Some(ch),
        "codicon_glyph({name:?}) differs from codicon_mapping.json"
    );
    let &(gid, bytes) = ttf_cmap
        .get(&u32::from(ch))
        .unwrap_or_else(|| panic!("codicon_glyph({name:?}) -> U+{:04X} missing from codicon.ttf cmap", u32::from(ch)));
    assert!(gid != 0 && bytes > 0, "codicon_glyph({name:?}) has empty glyph (gid={gid}, bytes={bytes})");
}

#[test]
fn m25_all_codicon_names_exist_in_ttf_mapping() {
    let root = workspace_root();
    let ttf_cmap = parse_ttf_cmap(CODICON_TTF_BYTES);
    assert!(
        ttf_cmap.len() >= 500,
        "expected embedded codicon.ttf to contain >= 500 cmap glyphs, got {}",
        ttf_cmap.len()
    );

    // 1. Every entry in `codicon_mapping.json` must resolve to a non-zero GID in `codicon.ttf`.
    // Only `blank` (0xec03) is permitted to have 0 outline bytes — it still must have gid != 0.
    let mapping_path = root.join("crates/rscode-theme/assets/icons/codicon_mapping.json");
    let mapping: BTreeMap<String, u32> =
        serde_json::from_str(&fs::read_to_string(&mapping_path).expect("read codicon_mapping.json"))
            .expect("parse codicon_mapping.json");
    let mut broken_mapping = Vec::new();
    for (name, &cp) in &mapping {
        match ttf_cmap.get(&cp) {
            Some(&(gid, bytes)) if gid != 0 && (bytes > 0 || (name == "blank" && cp == 0xec03)) => {}
            Some(&(gid, bytes)) => {
                broken_mapping.push(format!("{name} -> 0x{cp:x} (gid={gid}, glyf_bytes={bytes})"));
            }
            None => broken_mapping.push(format!("{name} -> 0x{cp:x} (missing from cmap)")),
        }
    }
    assert!(
        broken_mapping.is_empty(),
        "codicon_mapping.json entries invalid in codicon.ttf: {broken_mapping:?}"
    );

    // Guard `git-fetch` (ADR-0013 §2.3(1): previously 0xf101 / GID 0 tofu box).
    let git_fetch_cp = mapping["git-fetch"];
    assert_eq!(git_fetch_cp, 0xecb2, "git-fetch must match codiconsLibrary.ts (0xecb2)");
    assert!(ttf_cmap.get(&git_fetch_cp).is_some_and(|&(gid, bytes)| gid != 0 && bytes > 0));

    // 2. Scan every `.rs` file in `crates/rscode-workbench/src/` (failing loudly on I/O errors).
    let icons = VsCodeIconTheme::builtin();
    let mut rs_files = Vec::new();
    collect_rs_files(&root.join("crates/rscode-workbench/src"), &mut rs_files)
        .expect("read_dir crates/rscode-workbench/src");
    rs_files.sort();
    assert!(!rs_files.is_empty());

    let mut audited = BTreeSet::new();
    let mut missing = Vec::new();
    for file in &rs_files {
        let src = fs::read_to_string(file).expect("read rs source");
        for name in extract_literal_call_args(&src, "render_codicon", 3)
            .into_iter()
            .chain(extract_literal_call_args(&src, "codicon_char", 0))
        {
            audited.insert(name.clone());
            match icons.codicon_char(&name) {
                Some(ch) if ttf_cmap.get(&u32::from(ch)).is_some_and(|&(gid, bytes)| gid != 0 && bytes > 0) => {}
                Some(ch) => missing.push(format!(
                    "{}: `{name}` -> U+{:04X} absent/empty in codicon.ttf",
                    file.display(),
                    u32::from(ch)
                )),
                None => missing.push(format!("{}: `{name}` missing from mapping", file.display())),
            }
        }
        // Every literal passed to `codicon_glyph` or `render_codicon_or_fallback` must be in `codicon_glyph()`.
        for name in extract_literal_call_args(&src, "codicon_glyph", 0)
            .into_iter()
            .chain(extract_literal_call_args(&src, "render_codicon_or_fallback", 1))
        {
            audited.insert(name.clone());
            if codicon_glyph(&name).is_none() {
                missing.push(format!("{}: `{name}` missing from vsc_ui::codicon_glyph()", file.display()));
            } else {
                assert_in_codicon_glyph_and_ttf(&name, &icons, &ttf_cmap);
            }
        }
        // Guard `and_then(...codicon_glyph)` calls on `layout/panel.rs` (`then_some("plug")`).
        if src.contains("and_then(crate::vsc_ui::codicon_glyph)") {
            for name in extract_literal_call_args(&src, "then_some", 0) {
                if !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
                    audited.insert(name.clone());
                    if codicon_glyph(&name).is_none() {
                        missing.push(format!(
                            "{}: then_some({name:?}) passed to codicon_glyph() but missing",
                            file.display()
                        ));
                    } else {
                        assert_in_codicon_glyph_and_ttf(&name, &icons, &ttf_cmap);
                    }
                }
            }
        }
    }

    // 3. Guard EVERY ViewContainer codicon (including movable Explorer/SCM/Debug/Extensions/
    // Timeline/Preview + panel containers) parsed straight from `view_containers.rs::codicon()`.
    let vc_src = fs::read_to_string(root.join("crates/rscode-workbench/src/view_containers.rs"))
        .expect("read view_containers.rs");
    let vc_start = vc_src.find("pub const fn codicon(").expect("ViewContainerId::codicon");
    let vc_body = &vc_src[vc_start..vc_start + vc_src[vc_start..].find("\n    /// ").expect("end of codicon()")];
    let mut vc_icons = BTreeSet::new();
    let mut pos = 0;
    while let Some(rel) = vc_body[pos..].find("=> \"") {
        let s = pos + rel + 4;
        if let Some(end) = vc_body[s..].find('"') {
            vc_icons.insert(vc_body[s..s + end].to_owned());
            pos = s + end + 1;
        } else {
            break;
        }
    }
    assert!(vc_icons.len() >= 12, "expected >= 12 ViewContainer codicons, got {vc_icons:?}");
    for name in &vc_icons {
        audited.insert(name.clone());
        assert_in_codicon_glyph_and_ttf(name, &icons, &ttf_cmap);
    }

    // Guard `layout/panel.rs` `then_some(...)` icons routed across files into `panel_tab_bar::panel_label`.
    let panel_src = fs::read_to_string(root.join("crates/rscode-workbench/src/layout/panel.rs"))
        .expect("read layout/panel.rs");
    for name in extract_literal_call_args(&panel_src, "then_some", 0) {
        if !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
            audited.insert(name.clone());
            assert_in_codicon_glyph_and_ttf(&name, &icons, &ttf_cmap);
        }
    }

    // 4. Guard full `codicon_glyph` table entries (including `folder` and movable containers).
    assert_eq!(codicon_glyph("folder"), Some('\u{ea83}'));
    for name in [
        "light-bulb", "new-file", "search", "close", "symbol-method", "arrow-left", "arrow-right",
        "check", "case-sensitive", "chevron-down", "chevron-right", "folder", "clear-all",
        "collapse-all", "preserve-case", "refresh", "regex", "replace-all", "replace",
        "whole-word", "selection", "list-tree", "files", "source-control", "debug-alt",
        "extensions", "history", "open-preview", "error", "output", "debug-console", "terminal",
        "plug", "layout-panel", "layout-sidebar-left", "layout-sidebar-right",
        "layout-sidebar-right-off", "layout-panel-off", "layout-sidebar-left-off",
    ] {
        assert_in_codicon_glyph_and_ttf(name, &icons, &ttf_cmap);
    }

    assert!(
        audited.len() >= 30,
        "expected >= 30 distinct literal codicon names across workbench, got {}",
        audited.len()
    );
    assert!(missing.is_empty(), "workbench codicon audit failed:\n{}", missing.join("\n"));
}

#[test]
fn m25_desktop_fonts_unified_and_kinds_retained() {
    let (fonts, kinds) = WorkbenchApp::desktop_fonts_with_kinds();
    let (options, opt_kinds) = WorkbenchApp::window_options_with_fonts(1280, 800);
    assert_eq!(kinds, opt_kinds);
    assert_eq!(options.fonts, fonts);
    assert_eq!(active_system_font().kind, kinds.system, "desktop_fonts_with_kinds must activate system font");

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
        use cpui::FontSpec;

        let sys_idx = stack_idx(kinds.system).expect("macOS system font must be custom stack");
        assert!(sys_idx < fonts.stacks.len());
        assert_eq!(fonts.ui, vec![FontSpec::Name("SF Pro".into())]);
        assert_eq!(fonts.mono.first(), Some(&FontSpec::Name("Menlo".into())));
        let active = active_system_font();
        assert_eq!(active.kind, kinds.system);
        assert!(
            active.letter_spacing.is_finite() && active.letter_spacing < 0.0,
            "macOS SF Pro 13px AAT tracking must be active and negative, got {}",
            active.letter_spacing
        );
    }

    // Prove `set_font_kinds` is NOT a no-op by passing non-default distinct handles.
    let alt = WorkbenchFontKinds {
        codicon: FontKind::Custom(4),
        seti: FontKind::Custom(5),
        system: FontKind::Custom(6),
    };
    assert_ne!(alt, WorkbenchFontKinds::default());
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(alt);
    assert_eq!(app.font_kinds(), alt);
    assert_eq!(active_system_font().kind, alt.system);
    // Restore real desktop handles.
    app.set_font_kinds(kinds);
    assert_eq!(active_system_font().kind, kinds.system);

    // Ensure `crates/rscode/src/main.rs` wires `window_options_with_fonts` into `app.set_font_kinds`.
    let main_src = fs::read_to_string(workspace_root().join("crates/rscode/src/main.rs"))
        .expect("read crates/rscode/src/main.rs");
    assert!(main_src.contains("WorkbenchApp::window_options_with_fonts("));
    assert!(main_src.contains("app.set_font_kinds(font_kinds)"));
}

#[test]
fn m25_panel_tab_bar_uses_unified_measure_and_draw_font() {
    let root = workspace_root();
    let panel_src = fs::read_to_string(root.join("crates/rscode-workbench/src/panel_tab_bar.rs"))
        .expect("read panel_tab_bar.rs");
    let start = panel_src.find("fn panel_label(").expect("panel_label function exists");
    let rest = &panel_src[start..];
    let body = &rest[..rest.find("\npub(super) fn ").unwrap_or(rest.len())];
    assert!(!body.contains("Font::ui("), "panel_label must not mix Font::ui with system_font()");
    // Split `panel_label()` into Modern and Classic branches and verify font unity on EACH branch.
    let mod_start = body.find("} else if modern_active.is_some() {").expect("Modern branch in panel_label");
    let mod_rest = &body[mod_start..];
    let cls_rel = mod_rest.find("} else {").expect("Classic branch in panel_label");
    let modern_branch = &mod_rest[..cls_rel];
    let classic_branch = &mod_rest[cls_rel..];

    assert!(modern_branch.contains("let font = crate::vsc_ui::system_font::system_font();"));
    assert!(modern_branch.contains(".measure(font, label)"));
    for req in [".font(font.kind)", ".letter_spacing(font.letter_spacing)", ".text_size(font.size)", ".font_normal()"] {
        assert!(modern_branch.contains(req), "Modern panel_label branch missing {req}");
    }

    assert!(
        classic_branch.contains("let font = crate::vsc_ui::system_font::classic_panel_label_font();"),
        "Classic branch in panel_label must draw with shared classic_panel_label_font()"
    );
    for req in [".font(font.kind)", ".letter_spacing(font.letter_spacing)", ".text_size(font.size)", ".font_normal()"] {
        assert!(classic_branch.contains(req), "Classic panel_label branch missing {req}");
    }
    assert!(
        !classic_branch.contains(".font_semibold()"),
        "Classic panel_label weight must match shared classic_panel_label_font() (no Semibold/Normal split)"
    );

    let glass_src = fs::read_to_string(root.join("crates/rscode-workbench/src/vsc_ui/floating_menu/glass.rs"))
        .expect("read floating_menu/glass.rs");
    assert!(
        glass_src.contains("crate::vsc_ui::system_font::classic_panel_label_font()")
            && glass_src.contains("ui.font_system().measure(font, label)"),
        "Classic panel tab width must measure with the exact same shared classic_panel_label_font()"
    );
    assert!(
        !glass_src.contains("text_width(ui, label) * size / super::metrics::FONT_SIZE"),
        "Classic panel tab width must not linearly scale 13px Normal text width"
    );

    // Ensure `notifications/toasts.rs` uses the identical `font_kinds.system` 13px handle in
    // BOTH `estimate_card_height` measurement AND the message text draw call itself (scoped).
    let toasts_src = fs::read_to_string(root.join("crates/rscode-workbench/src/notifications/toasts.rs"))
        .expect("read notifications/toasts.rs");
    let est_start = toasts_src.find("pub fn estimate_card_height(").expect("estimate_card_height");
    let est_end = toasts_src[est_start..].find("\n/// Renders up to 3").expect("end of estimate_card_height");
    let est_body = &toasts_src[est_start..est_start + est_end];
    assert!(
        est_body.contains("cpui::Font::new(font_kinds.system, 13.0)"),
        "estimate_card_height must measure with Font::new(font_kinds.system, 13.0)"
    );
    let msg_start = toasts_src.find("ui.text(item.message.as_str())").expect("toast message draw");
    let msg_end = toasts_src[msg_start..].find(';').expect("end of toast message draw");
    let msg_stmt = &toasts_src[msg_start..msg_start + msg_end];
    assert!(
        msg_stmt.contains(".font(font_kinds.system)") && msg_stmt.contains(".text_size(13)"),
        "toast message draw must use matching .font(font_kinds.system).text_size(13)"
    );

    // Ensure no residual production `Font::ui(13.0)` at audited sites.
    for rel in [
        "crates/rscode-workbench/src/scm_view/repo_section.rs",
        "crates/rscode-workbench/src/quick_input/glass.rs",
        "crates/rscode-workbench/src/vsc_ui/breadcrumbs.rs",
        "crates/rscode-workbench/src/notifications/toasts.rs",
    ] {
        let src = fs::read_to_string(root.join(rel)).expect(rel);
        assert!(!src.contains("Font::ui(13.0)"), "{rel} still contains Font::ui(13.0)");
    }
}

#[test]
fn m25_platform_default_mono_font_size_matches_upstream_and_ref() {
    // Verify against physical `$VSCODE_SRC` when present (ADR-0012/ADR-0013).
    let vscode_src = std::env::var_os("VSCODE_SRC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/rscode/vscode-1.151.1"));
    let font_info_path = vscode_src.join("src/vs/editor/common/config/fontInfo.ts");
    if font_info_path.exists() {
        let fi = fs::read_to_string(&font_info_path).expect("read fontInfo.ts");
        assert!(fi.contains("platform.isMacintosh ? 12 : 14"));
        assert!(fi.contains("DEFAULT_MAC_FONT_FAMILY = 'Menlo, Monaco, \\'Courier New\\', monospace'"));
        assert!(fi.contains("DEFAULT_WINDOWS_FONT_FAMILY = 'Consolas, \\'Courier New\\', monospace'"));
        assert!(fi.contains("DEFAULT_LINUX_FONT_FAMILY = '\\'Droid Sans Mono\\', monospace'"));

        let term_cfg = fs::read_to_string(
            vscode_src.join("src/vs/workbench/contrib/terminal/common/terminalConfiguration.ts"),
        )
        .expect("read terminalConfiguration.ts");
        assert!(term_cfg.contains("defaultTerminalFontSize = isMacintosh ? 12 : 14"));
    }

    let expected_i64 = if cfg!(target_os = "macos") { 12 } else { 14 };
    let expected = expected_i64 as f32;
    let expected_family = if cfg!(target_os = "macos") {
        "Menlo, Monaco, 'Courier New', monospace"
    } else if cfg!(target_os = "windows") {
        "Consolas, 'Courier New', monospace"
    } else {
        "'Droid Sans Mono', monospace"
    };

    assert_eq!(DEFAULT_MONO_FONT_SIZE, expected_i64);
    assert_eq!(DEFAULT_EDITOR_FONT_FAMILY, expected_family);
    assert_eq!(PLATFORM_DEFAULT_MONO_FONT_SIZE, expected);
    assert_eq!(EDITOR_FONT_SIZE, expected);
    assert_eq!(TERMINAL_FONT_SIZE, expected);
    assert_eq!(DiffRenderOptions::default().font_size, expected);

    let editor_desc = find_descriptor("editor.fontSize").expect("editor.fontSize descriptor");
    let term_desc = find_descriptor("terminal.integrated.fontSize").expect("terminal fontSize descriptor");
    assert_eq!(editor_desc.default_json, expected_i64.to_string());
    assert_eq!(term_desc.default_json, expected_i64.to_string());

    let defaults = ResolvedSettings::default();
    assert_eq!(defaults.editor_font_size(None), expected_i64);
    assert_eq!(defaults.terminal_font_size(), expected_i64);
    assert_eq!(defaults.editor_font_family(), expected_family);

    let editor_def = EffectiveEditorSettings::default();
    assert_eq!(editor_def.render.font_size, expected);
    assert_eq!(editor_def.font_family, expected_family);
    assert_eq!(EffectiveEditorSettings::from_resolved(&defaults, None).render.font_size, expected);

    assert_eq!(EffectiveTerminalSettings::default().font_size, expected);
    assert_eq!(EffectiveTerminalSettings::from_resolved(&defaults).font_size, expected);

    // Explicit `"editor.fontSize": 13` override (used by frozen visual gates) still wins.
    let explicit = ResolvedSettings::from_jsonc_layers(Some(r#"{ "editor.fontSize": 13 }"#), None)
        .expect("resolve explicit settings");
    assert_eq!(EffectiveEditorSettings::from_resolved(&explicit, None).render.font_size, 13.0);
}

#[path = "m25_fixes/t3_explorer_scm.rs"]
mod t3_explorer_scm;
