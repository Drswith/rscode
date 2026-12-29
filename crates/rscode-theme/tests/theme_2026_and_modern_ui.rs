//! Integration tests for built-in Dark/Light 2026 themes, Modern UI contrast fallback derivation,
//! runtime color/token customization overlays, and pure-CPU icon rasterization.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use rscode_syntax::LanguageId;
use rscode_theme::{
    CODICON_TTF_BYTES, IconThemeProvider, ResolvedFileIcon, Rgba8,
    SETI_FONT_FAMILY, SETI_TTF_BYTES, SvgIconCache, SyntaxCapture, ThemeError, ThemeLoader,
    ThemePackage, ThemeRegistry, VsCodeIconTheme, WorkbenchColors, strip_jsonc,
};
use serde_json::json;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};
use zeno::{Command, Format, Mask, Origin, Point, Transform};

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock valid")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[derive(Default)]
struct ZenoPen {
    commands: Vec<Command>,
    signed_area_twice: f64,
    last: Point,
    start: Point,
}

impl OutlinePen for ZenoPen {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = Point::new(x, y);
        self.last = p;
        self.start = p;
        self.commands.push(Command::MoveTo(p));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = Point::new(x, y);
        self.signed_area_twice +=
            f64::from(self.last.x) * f64::from(p.y) - f64::from(p.x) * f64::from(self.last.y);
        self.last = p;
        self.commands.push(Command::LineTo(p));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let c = Point::new(cx0, cy0);
        let p = Point::new(x, y);
        self.signed_area_twice +=
            f64::from(self.last.x) * f64::from(p.y) - f64::from(p.x) * f64::from(self.last.y);
        self.last = p;
        self.commands.push(Command::QuadTo(c, p));
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let c0 = Point::new(cx0, cy0);
        let c1 = Point::new(cx1, cy1);
        let p = Point::new(x, y);
        self.signed_area_twice +=
            f64::from(self.last.x) * f64::from(p.y) - f64::from(p.x) * f64::from(self.last.y);
        self.last = p;
        self.commands.push(Command::CurveTo(c0, c1, p));
    }

    fn close(&mut self) {
        self.signed_area_twice += f64::from(self.last.x) * f64::from(self.start.y)
            - f64::from(self.start.x) * f64::from(self.last.y);
        self.last = self.start;
        self.commands.push(Command::Close);
    }
}

fn verify_glyph_rasterizes(font_bytes: &[u8], codepoint: char, label: &str) {
    let font = FontRef::new(font_bytes).expect("valid embedded TTF");
    let gid = font
        .charmap()
        .map(codepoint)
        .unwrap_or_else(|| panic!("missing glyph for {label} (U+{:04X})", codepoint as u32));
    assert_ne!(gid.to_u32(), 0, "glyph id must be non-zero for {label}");

    let outlines = font.outline_glyphs();
    let glyph = outlines
        .get(gid)
        .unwrap_or_else(|| panic!("missing outline for {label}"));

    let mut pen = ZenoPen::default();
    glyph
        .draw(
            DrawSettings::unhinted(Size::new(24.0), LocationRef::default()),
            &mut pen,
        )
        .unwrap_or_else(|e| panic!("failed to draw outline for {label}: {e:?}"));

    assert!(!pen.commands.is_empty(), "empty outline commands for {label}");
    assert!(
        pen.signed_area_twice.abs() > 1.0,
        "degenerate contour winding for {label}: area2={}",
        pen.signed_area_twice
    );

    let bounds = zeno::bounds(&pen.commands, zeno::Fill::NonZero, None);
    assert!(!bounds.is_empty(), "empty bounds for {label}");

    let transform = Transform::translation(-bounds.min.x + 2.0, -bounds.min.y + 2.0);
    let width = (bounds.width().ceil() as u32 + 4).max(1);
    let height = (bounds.height().ceil() as u32 + 4).max(1);
    let mut mask = vec![0u8; (width * height) as usize];
    Mask::new(&pen.commands)
        .format(Format::Alpha)
        .origin(Origin::TopLeft)
        .transform(Some(transform))
        .size(width, height)
        .render_into(&mut mask, None);

    let non_zero = mask.iter().filter(|&&a| a > 0).count();
    assert!(non_zero > 0, "empty rasterized alpha mask for {label}");
}

#[test]
fn parses_vscode_hex_colors_and_dark_modern_tokens() {
    assert_eq!(Rgba8::parse_vscode_hex("#181818"), Some(Rgba8::rgb(0x181818)));
    assert_eq!(Rgba8::parse_vscode_hex("#0078D4"), Some(Rgba8::rgb(0x0078D4)));
    assert_eq!(Rgba8::parse_vscode_hex("#fff"), Some(Rgba8::rgb(0xFFFFFF)));
    assert_eq!(
        Rgba8::parse_vscode_hex("#264F78CC"),
        Some(Rgba8::rgba(0x264F78CC))
    );

    let dark = WorkbenchColors::dark_modern();
    assert_eq!(dark.title_bar_bg.to_rgb_u32(), 0x181818);
    assert_eq!(dark.editor_bg.to_rgb_u32(), 0x1F1F1F);
    assert_eq!(dark.activity_bar_active_border.to_rgb_u32(), 0x0078D4);
}

#[test]
fn connected_tabs_inherit_the_header_until_explicitly_overridden() {
    for (kind, default) in [("dark", 0x252526), ("light", 0xf3f3f3)] {
        let base = ThemeLoader::load_from_jsonc("legacy", &json!({"type": kind}).to_string()).unwrap();
        assert_eq!(base.colors.connected_tabs_bg, Rgba8::rgb(default));
        let header = base.with_color_customizations(&json!({
            "editorGroupHeader.tabsBackground": "#20304080"
        }));
        assert_eq!(header.colors.connected_tabs_bg, Rgba8::rgba(0x20304080));
        let custom = header.with_color_customizations(&json!({
            "editorGroupHeader.connectedTabsBackground": "#87654300"
        }));
        assert_eq!(custom.colors.connected_tabs_bg, Rgba8::rgba(0x87654300));
        assert_eq!(custom.colors.connected_tab_hover_bg, custom.colors.connected_tabs_bg.mix(custom.colors.foreground, 0.06));
        let changed = custom.with_color_customizations(&json!({
            "editorGroupHeader.tabsBackground": "#102030"
        }));
        assert_eq!(changed.colors.connected_tabs_bg, custom.colors.connected_tabs_bg);
        let reset = changed.with_color_customizations(&json!({
            "editorGroupHeader.connectedTabsBackground": "default"
        }));
        assert_eq!(reset.colors.connected_tabs_bg, Rgba8::rgb(0x102030));
        let reset = reset.with_color_customizations(&json!({"modernUI.shellBackground": "#112233"}));
        let reset = reset.with_color_customizations(&json!({"editorGroupHeader.tabsBackground": "default"}));
        assert_eq!(reset.colors.connected_tabs_bg, Rgba8::rgb(default));
        assert_eq!(reset.colors.shell_bg, Rgba8::rgb(0x112233));
    }
    let modern = ThemePackage::dark_2026();
    let changed = modern.with_color_customizations(&json!({"editor.background": "#112233"}));
    assert_eq!(changed.colors.connected_tabs_bg, modern.colors.connected_tabs_bg);
}

#[test]
fn high_contrast_chrome_uses_the_contributed_scheme_and_contrast_border() {
    for (scheme, bg, border) in [
        ("hcDark", 0x000000, 0x6FC3DF),
        ("hcLight", 0xFFFFFF, 0x0F4A85),
    ] {
        let theme = ThemeLoader::load_from_jsonc("custom", &json!({"type": scheme}).to_string()).unwrap();
        assert!(theme.is_high_contrast());
        assert_eq!(theme.window_border(true), Some(Rgba8::rgb(border)));
        assert_eq!(theme.window_border(false), theme.window_border(true));
        let c = &theme.colors;
        assert_eq!(c.command_center.background.a, 0);
        assert_eq!(c.command_center.active_background.a, 0);
        assert_eq!(c.command_center.active_border, c.title_bar_fg);
        let selection = if scheme == "hcDark" { 0 } else { 0x0f4a851a };
        assert_eq!(theme.outlined_list_backgrounds(), (Rgba8::rgba(selection), Rgba8::rgba(selection)));
        assert_ne!(c.list_active_selection_bg.a, 0);
        assert_ne!(c.list_inactive_selection_bg.a, 0);
        assert_eq!(c.list_hover_bg.a, 26);
        for surface in [c.title_bar_bg, c.activity_bar_bg, c.side_bar_bg, c.shell_bg,
            c.status_bar_bg, c.tab_bar_bg, c.tab_inactive_bg, c.connected_tabs_bg,
            c.panel_bg, c.menu.background] {
            assert_eq!(surface, Rgba8::rgb(bg), "{scheme}");
        }
        for edge in [c.title_bar_border, c.side_bar_border, c.panel_border, c.status_bar_border,
            c.tab_border, c.menu.border, c.menu.separator_background,
            c.command_center.border, c.widget_surface.surface_border] {
            assert_eq!(edge, Rgba8::rgb(border), "{scheme}");
        }
    }
    assert!(!ThemePackage::dark_modern().is_high_contrast());
    assert_eq!(ThemePackage::dark_modern().window_border(true), None);
}

#[test]
fn high_contrast_sliders_follow_contrast_border_unless_overridden() {
    let sliders = |theme: &ThemePackage| {
        let c = &theme.colors.widget_surface;
        [
            c.scrollbar_slider_background,
            c.scrollbar_slider_hover_background,
            c.scrollbar_slider_active_background,
        ]
    };
    for (scheme, expected) in [
        ("hcDark", [0x6fc3df99, 0x6fc3dfcc, 0x6fc3dfff]),
        ("hcLight", [0x0f4a8566, 0x0f4a85cc, 0x0f4a85ff]),
    ] {
        let theme = ThemeLoader::load_from_jsonc("custom", &json!({"type": scheme}).to_string()).unwrap();
        assert_eq!(sliders(&theme), expected.map(Rgba8::rgba));
    }

    let base = ThemeLoader::load_from_jsonc("custom", r##"{
        "type":"hcDark", "colors":{"scrollbarSlider.background":"#12345600"}
    }"##).unwrap();
    let custom = base.with_color_customizations(&json!({
        "contrastBorder": "#224466aa",
        "scrollbarSlider.hoverBackground": "#aabbccdd",
        "scrollbarSlider.activeBackground": "#778899"
    }));
    assert_eq!(sliders(&custom), [0x12345600, 0xaabbccdd, 0x778899ff].map(Rgba8::rgba));
    let reset = custom.with_color_customizations(&json!({
        "scrollbarSlider.background": "default",
        "scrollbarSlider.hoverBackground": "default",
        "scrollbarSlider.activeBackground": "default"
    }));
    assert_eq!(sliders(&reset), [0x22446666, 0x22446688, 0x224466aa].map(Rgba8::rgba));
}

#[test]
fn high_contrast_frame_and_command_center_keep_independent_overrides() {
    let base = ThemeLoader::load_from_jsonc("custom", r##"{
        "type":"hcDark", "colors": {
            "window.activeBorder":"#ABCDEF",
            "commandCenter.background":"#00000080",
            "list.inactiveSelectionBackground":"#010203",
            "surface.border":"#123456"
        }
    }"##).unwrap();
    let themed = base.with_color_customizations(&json!({"contrastBorder": "#02AABB"}));
    assert_eq!(themed.window_border(true), Some(Rgba8::rgb(0xabcdef)));
    assert_eq!(themed.window_border(false), Some(Rgba8::rgb(0x02aabb)));
    assert_eq!(themed.colors.command_center.background, Rgba8::rgba(0x00000080));
    assert_eq!(themed.colors.command_center.border, Rgba8::rgb(0x02aabb));
    assert_eq!(themed.colors.widget_surface.surface_border, Rgba8::rgb(0x123456));
    assert_eq!(themed.workbench_card_border(), Rgba8::rgb(0x123456));
    assert_eq!(themed.outlined_list_backgrounds().1, Rgba8::rgb(0x010203));
    assert_eq!(themed.colors.list_inactive_selection_bg, Rgba8::rgb(0x010203));
    let reset = themed.with_color_customizations(&json!({
        "commandCenter.background":"default", "window.activeBorder":"default",
        "surface.border":"default", "list.inactiveSelectionBackground":"default"
    }));
    assert_eq!(reset.window_border(true), themed.window_border(false));
    assert_eq!(reset.colors.widget_surface.surface_border, Rgba8::rgb(0x02aabb));
    assert_eq!(reset.colors.command_center.background.a, 0);
    assert_eq!(reset.outlined_list_backgrounds().1.a, 0);
    assert_eq!(reset.colors.list_inactive_selection_bg, WorkbenchColors::vs_dark_defaults().list_inactive_selection_bg);
    let normal = ThemePackage::dark_2026().with_color_customizations(&json!({
        "modernUI.cardBorder": "#ff0000"
    }));
    assert_eq!(normal.workbench_card_border(), Rgba8::rgb(0xff0000));
}

#[test]
fn high_contrast_overlays_preserve_explicit_values_and_resolve_defaults_again() {
    let theme = ThemeLoader::load_from_jsonc("publisher.extension.custom-theme", r##"{
        "name": "Display name", "type": "hcDark", "colors": {
            "sideBar.background": "#001122", "sideBar.border": "#deadbe",
            "modernUI.shellBackground": "#222222",
            "editorGroupHeader.connectedTabsBackground": "#12345678",
            "tab.inactiveBackground": "#00000000"
        }
    }"##).unwrap();
    let overlay = theme.with_color_customizations(&json!({
        "editor.background": "#445566", "contrastBorder": "#778899",
        "statusBar.background": "#AB0000",
        "[Custom Theme]": {"statusBar.background": "default", "sideBar.background": "#334455"}
    }));
    let c = &overlay.colors;
    assert_eq!(c.status_bar_bg, Rgba8::rgb(0));
    assert_eq!(c.side_bar_bg, Rgba8::rgb(0x334455));
    assert_eq!(c.shell_bg, Rgba8::rgb(0x222222));
    assert_eq!(c.tab_bar_bg, Rgba8::rgb(0x445566));
    assert_eq!(c.tab_active_bg, c.editor_bg);
    assert_eq!(c.tab_inactive_bg, Rgba8::rgba(0));
    assert_eq!(c.connected_tabs_bg, Rgba8::rgba(0x12345678));
    assert_eq!(c.side_bar_border, Rgba8::rgb(0xdeadbe));
    assert_eq!(c.menu.border, Rgba8::rgb(0x778899));
    let reset = overlay.with_color_customizations(&json!({
        "sideBar.border": "default", "modernUI.shellBackground": "default",
        "editorGroupHeader.connectedTabsBackground": "default", "tab.inactiveBackground": "default"
    }));
    assert_eq!(reset.colors.side_bar_border, c.menu.border);
    assert_eq!(reset.colors.shell_bg, c.side_bar_bg);
    assert_eq!(reset.colors.connected_tabs_bg, c.tab_bar_bg);
    assert_eq!(reset.colors.connected_tab_hover_bg, c.tab_bar_bg.mix(c.foreground, 0.06));
    assert_eq!(reset.colors.connected_tab_active_bg, c.editor_bg);
    assert_eq!(reset.colors.tab_inactive_bg, c.tab_bar_bg);
    assert_eq!(theme.colors.side_bar_bg, Rgba8::rgb(0x001122));
}

#[test]
fn panel_background_inherits_the_resolved_editor_background() {
    for (theme_type, expected) in [
        ("dark", 0x1E1E1E),
        ("light", 0xFFFFFF),
        ("hcDark", 0x000000),
        ("hcLight", 0xFFFFFF),
    ] {
        let theme =
            ThemeLoader::load_from_jsonc("custom", &json!({ "type": theme_type }).to_string())
                .unwrap();
        assert_eq!(theme.colors.editor_bg, Rgba8::rgb(expected), "{theme_type}");
        assert_eq!(
            theme.colors.panel_bg, theme.colors.editor_bg,
            "{theme_type}"
        );
    }

    let theme =
        ThemeLoader::load_from_jsonc("custom", r##"{"colors":{"editor.background":"#000C18"}}"##)
            .unwrap();
    assert_eq!(theme.colors.panel_bg, Rgba8::rgb(0x000C18));

    let customized = theme.with_color_customizations(&json!({
        "editor.background": "#112233",
        "[custom]": { "editor.background": "#223344" }
    }));
    assert_eq!(customized.colors.panel_bg, Rgba8::rgb(0x223344));
}

#[test]
fn explicit_panel_background_survives_includes_and_editor_color_customizations() {
    let resolve = |path: &str| {
        Ok((
            path.to_owned(),
            r##"{"colors":{"editor.background":"#112233","panel.background":"#112233"}}"##
                .to_owned(),
        ))
    };
    let theme = ThemeLoader::load_with_resolver(
        "custom",
        "child.json",
        r##"{"include":"base.json","colors":{"editor.background":"#223344"}}"##,
        &resolve,
    )
    .unwrap();
    assert_eq!(theme.colors.panel_bg, Rgba8::rgb(0x112233));

    let customized = theme.with_color_customizations(&json!({ "editor.background": "#334455" }));
    assert_eq!(customized.colors.panel_bg, Rgba8::rgb(0x112233));
    let customized = theme.with_color_customizations(&json!({
        "panel.background": "#334455",
        "[custom]": { "panel.background": "#01020380" }
    }));
    assert_eq!(customized.colors.panel_bg, Rgba8::rgba(0x01020380));

    let customized = theme.with_color_customizations(&json!({
        "panel.background": "#334455",
        "[custom]": { "panel.background": "default", "editor.background": "default" }
    }));
    assert_eq!(customized.colors.panel_bg, Rgba8::rgb(0x1E1E1E));

    let reset = ThemeLoader::load_with_resolver(
        "custom",
        "child.json",
        r#"{"include":"base.json","colors":{"panel.background":"default"}}"#,
        &resolve,
    )
    .unwrap()
    .with_color_customizations(&json!({ "editor.background": "#334455" }));
    assert_eq!(reset.colors.panel_bg, Rgba8::rgb(0x334455));
}

#[test]
fn contributed_theme_uses_manifest_scheme_for_panel_background() {
    let dir = unique_temp_dir("contributed_theme_scheme");
    let path = dir.join("custom.json");
    fs::write(&path, r#"{"type":"light"}"#).unwrap();
    let theme = ThemeLoader::load_from_path_with_ui_theme(&path, "hc-black").unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert!(theme.is_dark);
    assert_eq!(theme.colors.editor_bg, Rgba8::rgb(0x000000));
    assert_eq!(theme.colors.panel_bg, theme.colors.editor_bg);
}

#[test]
fn strips_jsonc_comments_and_trailing_commas_safely() {
    let raw = r#"{
        // Line comment with "quotes"
        "url": "https://example.com//not-a-comment/*still-string*/",
        /* Block comment
           across lines */
        "items": [1, 2, ],
    }"#;
    let cleaned = strip_jsonc(raw);
    assert!(cleaned.contains(r#""url": "https://example.com//not-a-comment/*still-string*/""#));
    assert!(cleaned.contains(r#""items": [1, 2 ]"#));
}

#[test]
fn builtin_themes_include_modern_2026_and_plus_with_aliases() {
    let dark = ThemePackage::dark_modern();
    assert_eq!(dark.id, "dark-modern");
    assert_eq!(dark.label, "Dark Modern");
    assert!(dark.is_dark);
    assert_eq!(dark.colors.editor_bg, Rgba8::rgb(0x1F1F1F));
    assert_eq!(dark.colors.title_bar_bg, Rgba8::rgb(0x181818));

    let light = ThemePackage::light_modern();
    assert_eq!(light.id, "light-modern");
    assert_eq!(light.label, "Light Modern");
    assert!(!light.is_dark);
    assert_eq!(light.colors.tab_inactive_fg, Rgba8::rgb(0x616161));
    assert_eq!(light.colors.editor_bg, Rgba8::rgb(0xFFFFFF));

    // Exact Dark Modern syntax highlight assertions (inherited from dark_plus -> dark_vs).
    assert_eq!(
        dark.style_for(SyntaxCapture::from_capture_name("comment")).fg,
        Some(Rgba8::rgb(0x6A9955))
    );
    assert_eq!(
        dark.style_for(SyntaxCapture::from_capture_name("keyword")).fg,
        Some(Rgba8::rgb(0x569CD6))
    );
    assert_eq!(
        dark.style_for(SyntaxCapture::from_capture_name("keyword.control"))
            .fg,
        Some(Rgba8::rgb(0xC586C0))
    );
    assert_eq!(
        dark.style_for(SyntaxCapture::from_capture_name("function")).fg,
        Some(Rgba8::rgb(0xDCDCAA))
    );
    assert_eq!(
        dark.style_for(SyntaxCapture::from_capture_name("type")).fg,
        Some(Rgba8::rgb(0x4EC9B0))
    );
    assert_eq!(
        dark.style_for(SyntaxCapture::from_capture_name("string")).fg,
        Some(Rgba8::rgb(0xCE9178))
    );
    assert_eq!(
        dark.style_for(SyntaxCapture::from_capture_name("number")).fg,
        Some(Rgba8::rgb(0xB5CEA8))
    );
    assert_eq!(
        dark.style_for(SyntaxCapture::from_capture_name("variable")).fg,
        Some(Rgba8::rgb(0x9CDCFE))
    );
    assert_eq!(
        dark.style_for(SyntaxCapture::from_capture_name("constant")).fg,
        Some(Rgba8::rgb(0x4FC1FF))
    );

    let registry = ThemeRegistry::with_builtins();
    assert_eq!(registry.all().len(), 6);
    assert_eq!(registry.all()[0].id, "dark-modern");
    assert_eq!(registry.all()[1].id, "light-modern");
    assert_eq!(registry.all()[2].id, "dark-2026");
    assert_eq!(registry.all()[3].id, "light-2026");
    assert_eq!(registry.all()[4].id, "dark-plus");
    assert_eq!(registry.all()[5].id, "light-plus");

    // Alias resolution checks.
    assert_eq!(registry.get("Dark 2026").map(|t| t.id.as_str()), Some("dark-2026"));
    assert_eq!(registry.get("2026 Dark").map(|t| t.id.as_str()), Some("dark-2026"));
    assert_eq!(registry.get("dark-2026").map(|t| t.label.as_str()), Some("Dark 2026"));
    assert_eq!(registry.get("Light 2026").map(|t| t.id.as_str()), Some("light-2026"));
    assert_eq!(registry.get("2026 Light").map(|t| t.id.as_str()), Some("light-2026"));
    assert_eq!(registry.get("Dark+").map(|t| t.id.as_str()), Some("dark-plus"));
    assert_eq!(registry.get("Light+").map(|t| t.id.as_str()), Some("light-plus"));
}

#[test]
fn embedded_2026_dark_and_light_match_exact_vscode_1_151_1_tokens() {
    let dark_2026 = ThemePackage::dark_2026();
    assert_eq!(dark_2026.id, "dark-2026");
    assert_eq!(dark_2026.label, "Dark 2026");
    assert!(dark_2026.is_dark);

    // Exact colors verified directly from VS Code 1.151.1 `2026-dark.json`.
    assert_eq!(dark_2026.colors.editor_bg, Rgba8::rgb(0x121314));
    assert_eq!(dark_2026.colors.editor_fg, Rgba8::rgb(0xBBBEBF));
    assert_eq!(dark_2026.colors.side_bar_bg, Rgba8::rgb(0x191A1B));
    assert_eq!(dark_2026.colors.title_bar_bg, Rgba8::rgb(0x191A1B));
    assert_eq!(dark_2026.colors.activity_bar_bg, Rgba8::rgb(0x191A1B));
    assert_eq!(dark_2026.colors.panel_bg, Rgba8::rgb(0x191A1B));
    assert_eq!(dark_2026.colors.status_bar_bg, Rgba8::rgb(0x191A1B));
    assert_eq!(dark_2026.colors.connected_tabs_bg, Rgba8::rgb(0x202122));
    assert_eq!(dark_2026.colors.focus_border, Rgba8::rgba(0x3994BCB3));
    assert_eq!(dark_2026.colors.tab_active_border_top, Rgba8::rgb(0x3994BC));
    assert_eq!(dark_2026.colors.quick_input_list_focus_bg, Rgba8::rgb(0x297AA0));
    assert_eq!(dark_2026.colors.badge_bg, Rgba8::rgb(0x307E9F));
    assert_eq!(dark_2026.colors.card_border, Rgba8::rgb(0x242526));
    // `menuActivityBar.css:26`: `activityBar.activeBackground` overrides `modernActivityBarItem.activeBackground`.
    assert_eq!(
        dark_2026.colors.modern_activity_bar_active_bg,
        Rgba8::rgb(0x313233)
    );
    // `foreground` in 2026-dark.json is `#bfbfbf`, so sash grip is 40% alpha (`0x66`).
    assert_eq!(dark_2026.colors.sash_grip_fg, Rgba8::rgba(0xBFBFBF66));
    // Derived tokens are distinct from adjacent card/well surfaces.
    assert_eq!(dark_2026.colors.shell_bg, dark_2026.colors.side_bar_bg);
    assert_eq!(dark_2026.colors.shell_bg, Rgba8::rgb(0x191A1B));
    assert_ne!(dark_2026.colors.shell_bg, dark_2026.colors.editor_bg);
    assert_ne!(dark_2026.colors.tab_divider, dark_2026.colors.connected_tabs_bg);
    // Token colors from 2026-dark.json (GitHub Dark-inspired palette).
    assert_eq!(
        dark_2026.style_for(SyntaxCapture::Comment.style_id()).fg,
        Some(Rgba8::rgb(0x8B949E))
    );
    assert_eq!(
        dark_2026.style_for(SyntaxCapture::Keyword.style_id()).fg,
        Some(Rgba8::rgb(0xFF7B72))
    );
    assert_eq!(
        dark_2026.style_for(SyntaxCapture::Function.style_id()).fg,
        Some(Rgba8::rgb(0xD2A8FF))
    );
    assert_eq!(
        dark_2026.style_for(SyntaxCapture::String.style_id()).fg,
        Some(Rgba8::rgb(0xA5D6FF))
    );

    let light_2026 = ThemePackage::light_2026();
    assert_eq!(light_2026.id, "light-2026");
    assert_eq!(light_2026.label, "Light 2026");
    assert!(!light_2026.is_dark);

    // Exact colors verified directly from VS Code 1.151.1 `2026-light.json`.
    assert_eq!(light_2026.colors.editor_bg, Rgba8::rgb(0xFFFFFF));
    assert_eq!(light_2026.colors.editor_fg, Rgba8::rgb(0x202020));
    assert_eq!(light_2026.colors.side_bar_bg, Rgba8::rgb(0xFAFAFD));
    assert_eq!(light_2026.colors.connected_tabs_bg, Rgba8::rgb(0xF0F0F3));
    assert_eq!(light_2026.colors.tab_divider, Rgba8::rgb(0xCECECE));
    assert_eq!(light_2026.colors.focus_border, Rgba8::rgb(0x0069CC));
    assert_eq!(light_2026.colors.card_border, Rgba8::rgb(0xE4E5E6));
    // `menuActivityBar.css:26`: `activityBar.activeBackground` overrides `modernActivityBarItem.activeBackground`.
    assert_eq!(
        light_2026.colors.modern_activity_bar_active_bg,
        Rgba8::rgb(0xD6D6D6)
    );
    assert_eq!(light_2026.colors.sash_grip_fg, Rgba8::rgba(0x20202066));
    assert_ne!(light_2026.colors.shell_bg, light_2026.colors.editor_bg);
    assert_eq!(light_2026.colors.shell_bg, light_2026.colors.side_bar_bg);
    assert_eq!(light_2026.colors.shell_bg, Rgba8::rgb(0xFAFAFD));
    assert_eq!(
        light_2026.style_for(SyntaxCapture::String.style_id()).fg,
        Some(Rgba8::rgb(0x0A3069))
    );
}

#[test]
fn list_and_modern_tab_colors_follow_includes_and_explicit_overrides() {
    let dark = ThemePackage::dark_2026().colors;
    assert_eq!(dark.list_active_selection_fg, Rgba8::rgb(0xEDEDED));
    assert_eq!(dark.list_focus_and_selection_outline, dark.list_focus_outline);
    assert_eq!(dark.modern_editor_tab_active_fg, dark.list_inactive_selection_fg);
    assert_eq!(dark.modern_editor_tab_hover_bg, dark.list_hover_bg);
    assert_eq!(dark.connected_tab_hover_bg, Rgba8::rgb(0x2A2A2B));
    let light = ThemePackage::light_2026().colors;
    assert_eq!(light.list_focus_and_selection_outline, Rgba8::rgb(0x005FB8));
    assert_eq!(light.list_focus_outline, Rgba8::rgb(0x0069CC));
    let custom = ThemeLoader::load_from_jsonc("custom", r##"{
        "colors": {
            "list.focusOutline": "#123456",
            "modernTab.hoverBackground": "#234567",
            "modernEditorTab.hoverBackground": "#345678",
            "modernTab.activeBackground": "#456789"
        }
    }"##).unwrap().colors;
    assert_eq!(custom.list_focus_and_selection_outline, Rgba8::rgb(0x123456));
    assert_eq!(custom.modern_activity_bar_hover_bg, Rgba8::rgb(0x234567));
    assert_eq!(custom.modern_editor_tab_hover_bg, Rgba8::rgb(0x345678));
    assert_eq!(custom.connected_tab_active_bg, Rgba8::rgb(0x456789));
}

#[test]
fn derives_modern_ui_contrast_fallbacks_for_legacy_vsix_themes() {
    let cases = [
        (
            "one-dark-legacy",
            r##"{
                "name": "One Dark Legacy",
                "type": "dark",
                "colors": {
                    "foreground": "#ABB2BF",
                    "titleBar.activeBackground": "#21252B",
                    "sideBar.background": "#21252B",
                    "activityBar.background": "#282C34",
                    "editor.background": "#282C34",
                    "editor.foreground": "#ABB2BF",
                    "editorGroupHeader.tabsBackground": "#21252B"
                }
            }"##,
            true,
        ),
        (
            "hc-black-legacy",
            r##"{
                "name": "High Contrast Black Legacy",
                "type": "hcDark",
                "colors": {
                    "foreground": "#FFFFFF",
                    "titleBar.activeBackground": "#000000",
                    "sideBar.background": "#000000",
                    "activityBar.background": "#000000",
                    "editor.background": "#000000",
                    "editor.foreground": "#FFFFFF",
                    "editorGroupHeader.tabsBackground": "#000000"
                }
            }"##,
            true,
        ),
        (
            "catppuccin-latte-legacy",
            r##"{
                "name": "Catppuccin Latte Legacy",
                "type": "light",
                "colors": {
                    "foreground": "#4C4F69",
                    "titleBar.activeBackground": "#DCE0E8",
                    "sideBar.background": "#E6E9EF",
                    "activityBar.background": "#DCE0E8",
                    "editor.background": "#EFF1F5",
                    "editor.foreground": "#4C4F69",
                    "editorGroupHeader.tabsBackground": "#E6E9EF"
                }
            }"##,
            false,
        ),
    ];

    for (id, jsonc, expected_dark) in cases {
        let pkg = ThemeLoader::load_from_jsonc(id, jsonc).expect("parse legacy theme");
        assert_eq!(pkg.is_dark, expected_dark, "polarity for {id}");
        let c = &pkg.colors;

        assert_eq!(c.sash_grip_fg.a, 0x66, "sash grip alpha 40% for {id}");
        // `ADR-0012`: without explicit `modernUI.shellBackground`, `shell_bg` equals `sideBar.background`.
        assert_eq!(c.shell_bg, c.side_bar_bg, "shell_bg must equal sideBar for {id}");
        if c.side_bar_bg != c.editor_bg {
            assert_ne!(c.shell_bg, c.editor_bg, "shell_bg distinct from editor for {id}");
        }
        assert_ne!(c.card_border, c.shell_bg, "card_border distinct from shell_bg for {id}");
        assert_ne!(
            c.card_border, c.side_bar_bg,
            "card_border distinct from sideBar for {id}"
        );
        assert_ne!(
            c.tab_divider, c.connected_tabs_bg,
            "tab_divider distinct from connected tab well for {id}"
        );
        assert_ne!(
            c.modern_activity_bar_active_bg, c.activity_bar_bg,
            "active pill distinct from activity bar bg for {id}"
        );

        let border_vs_side = c.card_border.contrast_ratio(c.side_bar_bg);
        let divider_vs_well = c.tab_divider.contrast_ratio(c.connected_tabs_bg);
        let pill_vs_bar = c
            .modern_activity_bar_active_bg
            .contrast_ratio(c.activity_bar_bg);
        assert!(
            border_vs_side >= 1.10,
            "card_border contrast too low for {id}: {border_vs_side:.3}"
        );
        assert!(
            divider_vs_well >= 1.12,
            "tab_divider contrast too low for {id}: {divider_vs_well:.3}"
        );
        assert!(
            pill_vs_bar >= 1.10,
            "modern_activity_bar_active_bg contrast too low for {id}: {pill_vs_bar:.3}"
        );
        assert!(
            border_vs_side <= 4.0,
            "card_border overly harsh for {id}: {border_vs_side:.3}"
        );
    }
}

#[test]
fn applies_runtime_color_and_token_customizations_without_mutating_base() {
    let base = ThemePackage::dark_2026();
    let orig_editor_bg = base.colors.editor_bg;
    let orig_side_bar_bg = base.colors.side_bar_bg;
    let orig_comment_fg = base.style_for(SyntaxCapture::Comment.style_id()).fg;
    let orig_keyword = base.style_for(SyntaxCapture::Keyword.style_id());

    let color_overrides = json!({
        "editor.background": "#0B0D10",
        "modernUI.shellBackground": "#050607",
        "[Dark 2026]": {
            "sideBar.background": "#15171A",
            "tab.divider": "#444850"
        },
        "[Light 2026]": {
            "sideBar.background": "#FFFFFF"
        },
        "invalid.hex": "not-a-color"
    });

    let token_overrides = json!({
        "comments": "#6A737D",
        "strings": { "foreground": "#98C379", "fontStyle": "italic" },
        "[2026 Dark]": {
            "keywords": { "foreground": "#FF5577", "fontStyle": "bold italic" },
            "numbers": "#F78C6C",
            "types": "#FFCB6B",
            "functions": "#82AAFF",
            "variables": "#EEFFFF",
            "textMateRules": [
                {
                    "scope": "entity.name.function.method",
                    "settings": { "foreground": "#C792EA", "fontStyle": "underline" }
                }
            ]
        },
        "[Dark Modern]": {
            "comments": "#000000"
        }
    });

    let customized = base.with_customizations(Some(&color_overrides), Some(&token_overrides));

    // Base snapshot remains completely immutable.
    assert_eq!(base.colors.editor_bg, orig_editor_bg);
    assert_eq!(base.colors.side_bar_bg, orig_side_bar_bg);
    assert_eq!(
        base.style_for(SyntaxCapture::Comment.style_id()).fg,
        orig_comment_fg
    );
    assert_eq!(
        base.style_for(SyntaxCapture::Keyword.style_id()),
        orig_keyword
    );

    // Workbench color customizations (global + scoped via "[Dark 2026]").
    assert_eq!(customized.colors.editor_bg, Rgba8::rgb(0x0B0D10));
    assert_eq!(customized.colors.shell_bg, Rgba8::rgb(0x050607));
    assert_eq!(customized.colors.side_bar_bg, Rgba8::rgb(0x15171A));
    assert_eq!(customized.colors.tab_divider, Rgba8::rgb(0x444850));

    // Token color customizations (global + scoped via alias "[2026 Dark]").
    assert_eq!(
        customized.style_for(SyntaxCapture::Comment.style_id()).fg,
        Some(Rgba8::rgb(0x6A737D))
    );
    let str_style = customized.style_for(SyntaxCapture::String.style_id());
    assert_eq!(str_style.fg, Some(Rgba8::rgb(0x98C379)));
    assert!(str_style.italic);

    let kw_style = customized.style_for(SyntaxCapture::Keyword.style_id());
    assert_eq!(kw_style.fg, Some(Rgba8::rgb(0xFF5577)));
    assert!(kw_style.bold && kw_style.italic);
    assert_eq!(
        customized.style_for(SyntaxCapture::Number.style_id()).fg,
        Some(Rgba8::rgb(0xF78C6C))
    );
    assert_eq!(
        customized.style_for(SyntaxCapture::Type.style_id()).fg,
        Some(Rgba8::rgb(0xFFCB6B))
    );
    assert_eq!(
        customized.style_for(SyntaxCapture::Function.style_id()).fg,
        Some(Rgba8::rgb(0x82AAFF))
    );
    assert_eq!(
        customized.style_for(SyntaxCapture::Variable.style_id()).fg,
        Some(Rgba8::rgb(0xEEFFFF))
    );
    let method_style = customized.style_for(SyntaxCapture::Method.style_id());
    assert_eq!(method_style.fg, Some(Rgba8::rgb(0xC792EA)));
    assert!(method_style.underline);
}

#[test]
fn theme_loader_handles_recursive_includes_cycles_and_user_dir() {
    let dir = unique_temp_dir("rscode_theme_loader");
    fs::write(
        dir.join("base.json"),
        r##"{
            "type": "light",
            "colors": { "editor.background": "#FAFAFA", "sideBar.border": "#DCDCDC" },
            "tokenColors": [
                { "scope": "comment", "settings": { "foreground": "#777777", "fontStyle": "italic" } }
            ]
        }"##,
    )
    .unwrap();
    fs::write(
        dir.join("child.jsonc"),
        r##"{
            // Inherits light type from base
            "name": "Custom Light",
            "include": "./base.json",
            "colors": { "editor.background": "#FFFFFF", },
            "tokenColors": [
                { "scope": "keyword", "settings": { "foreground": "#0000FF", "fontStyle": "bold" } },
            ],
            "semanticTokenColors": {
                "function": "#AA00AA"
            }
        }"##,
    )
    .unwrap();

    let loaded = ThemePackage::load_from_path(&dir.join("child.jsonc")).unwrap();
    assert!(!loaded.is_dark);
    assert_eq!(loaded.label, "Custom Light");
    assert_eq!(loaded.colors.editor_bg, Rgba8::rgb(0xFFFFFF));
    assert_eq!(loaded.colors.side_bar_border, Rgba8::rgb(0xDCDCDC));
    let comment = loaded.style_for(SyntaxCapture::Comment.style_id());
    assert_eq!(comment.fg, Some(Rgba8::rgb(0x777777)));
    assert!(comment.italic);
    let keyword = loaded.style_for(SyntaxCapture::Keyword.style_id());
    assert_eq!(keyword.fg, Some(Rgba8::rgb(0x0000FF)));
    assert!(keyword.bold);
    assert_eq!(
        loaded.style_for(SyntaxCapture::Function.style_id()).fg,
        Some(Rgba8::rgb(0xAA00AA))
    );

    let mut registry = ThemeRegistry::with_builtins();
    let count = registry.load_user_themes_dir(&dir);
    assert_eq!(count, 2);
    assert!(registry.get("child").is_some());

    // Cycle detection
    fs::write(dir.join("a.json"), r#"{ "include": "./b.json" }"#).unwrap();
    fs::write(dir.join("b.json"), r#"{ "include": "./a.json" }"#).unwrap();
    assert!(matches!(
        ThemePackage::load_from_path(&dir.join("a.json")),
        Err(ThemeError::IncludeCycle(_))
    ));

    // Missing include
    fs::write(dir.join("broken.json"), r#"{ "include": "./nope.json" }"#).unwrap();
    assert!(matches!(
        ThemePackage::load_from_path(&dir.join("broken.json")),
        Err(ThemeError::IncludeNotFound(_))
    ));

    // In-memory include without resolver
    assert!(matches!(
        ThemeLoader::load_from_jsonc("mem", r#"{ "include": "./base.json" }"#),
        Err(ThemeError::MissingIncludeResolver(_))
    ));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn seti_and_codicon_fonts_rasterize_key_glyphs_via_skrifa_and_zeno() {
    let icons = VsCodeIconTheme::builtin();
    let codicon_names = [
        "files",
        "search",
        "source-control",
        "settings-gear",
        "chevron-right",
        "chevron-down",
        "close",
        "split-horizontal",
        "terminal",
        "error",
        "warning",
        "git-branch",
    ];
    for name in codicon_names {
        let ch = icons
            .codicon_char(name)
            .unwrap_or_else(|| panic!("missing codicon `{name}`"));
        verify_glyph_rasterizes(CODICON_TTF_BYTES, ch, name);
    }

    let file_cases = [
        ("main.rs", Some("rs"), LanguageId::Rust),
        ("app.ts", Some("ts"), LanguageId::TypeScript),
        ("config.json", Some("json"), LanguageId::Json),
        ("Cargo.toml", Some("toml"), LanguageId::Toml),
        ("README.md", Some("md"), LanguageId::Markdown),
    ];
    for (name, ext, lang) in file_cases {
        match icons.resolve_file_icon(name, ext, lang) {
            ResolvedFileIcon::FontGlyph {
                font_family,
                codepoint,
                ..
            } => {
                assert_eq!(
                    font_family, SETI_FONT_FAMILY,
                    "expected seti glyph for {name}"
                );
                verify_glyph_rasterizes(SETI_TTF_BYTES, codepoint, name);
            }
            other => panic!("expected FontGlyph for {name}, got {other:?}"),
        }
    }

    // Default vs-seti-icon-theme.json defines no folder icon mapping; Explorer renders twistie arrows only.
    assert_eq!(icons.resolve_folder_icon("src", false), None);
    assert_eq!(icons.resolve_folder_icon("src", true), None);
    assert!(!icons.hides_explorer_arrows());
}

#[test]
fn custom_svg_icon_theme_rasterizes_and_caches_cpu_bitmaps() {
    let dir = unique_temp_dir("rscode_svg_icons");
    fs::write(
        dir.join("rust.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
            <rect x="1" y="1" width="22" height="22" rx="4" fill="#1E1E2E"/>
            <circle cx="12" cy="12" r="7" fill="#FAB387" opacity="0.9"/>
            <path d="M9 9 H15 V11 H11 V15 H9 Z" fill="#FFFFFF"/>
        </svg>"##,
    )
    .unwrap();
    fs::write(
        dir.join("rust-light.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">
            <path d="M2 2 H14 V14 H2 Z" fill="#D20F39"/>
        </svg>"##,
    )
    .unwrap();

    let icon_theme_json = r#"{
        // Catppuccin/Material-style SVG icon theme fixture
        "iconDefinitions": {
            "rust_dark": { "iconPath": "./rust.svg" },
            "rust_light": { "iconPath": "./rust-light.svg" },
            "test_ts": { "iconPath": "./rust.svg" },
        },
        "fileExtensions": {
            "rs": "rust_dark",
            "test.ts": "test_ts",
        },
        "light": {
            "fileExtensions": {
                "rs": "rust_light",
            }
        }
    }"#;

    let mut cache = SvgIconCache::new();
    let dark_icons = VsCodeIconTheme::from_icon_theme_jsonc(
        icon_theme_json,
        Some(&dir),
        true,
        Some(&mut cache),
    )
    .unwrap();

    let first = dark_icons.resolve_file_icon("lib.rs", Some("rs"), LanguageId::Rust);
    let compound = dark_icons.resolve_file_icon("math.test.ts", Some("ts"), LanguageId::TypeScript);
    let (key_dark, key_compound) = match (first, compound) {
        (
            ResolvedFileIcon::CpuBitmap {
                cache_key: k1,
                width,
                height,
            },
            ResolvedFileIcon::CpuBitmap { cache_key: k2, .. },
        ) => {
            assert!(width > 0 && height > 0);
            (k1, k2)
        }
        other => panic!("expected CpuBitmap icons, got {other:?}"),
    };
    assert_eq!(
        key_dark, key_compound,
        "identical SVG iconPath should reuse cached bitmap key"
    );
    let bmp = cache.get(key_dark).expect("bitmap cached");
    assert!(
        bmp.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[3] > 0 && px[3] < 255),
        "expected anti-aliased edge pixels in rasterized SVG"
    );
    assert!(
        bmp.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 180 && px[1] > 120),
        "expected blended foreground pixels in multi-path SVG"
    );

    let light_icons = VsCodeIconTheme::from_icon_theme_jsonc(
        icon_theme_json,
        Some(&dir),
        false,
        Some(&mut cache),
    )
    .unwrap();
    match light_icons.resolve_file_icon("lib.rs", Some("rs"), LanguageId::Rust) {
        ResolvedFileIcon::CpuBitmap { cache_key, .. } => {
            assert_ne!(cache_key, key_dark, "light override should select rust-light.svg");
            assert!(cache.get(cache_key).is_some());
        }
        other => panic!("expected CpuBitmap for light override, got {other:?}"),
    }

    let _ = fs::remove_dir_all(&dir);
}
