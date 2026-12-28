use crate::{
    IconThemeProvider, Arc, BTreeSet, Bitmap, BufferId, CODICON_FONT_FAMILY, Color, FontKind,
    HashMap, Key, KeyCode, KeyMods, KeyStroke, KeyToken, LanguageId, LineDiffMark, Mods, Path,
    Rect, RenderColor, ResolvedFileIcon, Rgba8, SETI_FONT_FAMILY, Shortcut, SyntaxSnapshot,
    TextBuffer, Theme, Ui, VsCodeIconTheme, WorkbenchColors, input_edit_from_points, vsc_ui,
};

/// Custom `FontKind` slots registered for embedded Codicon and Seti icon fonts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkbenchFontKinds {
    /// Font kind rendering `codicon.ttf` glyphs.
    pub codicon: FontKind,
    /// Font kind rendering `seti.ttf` glyphs.
    pub seti: FontKind,
    /// Platform UI typeface for system text.
    pub system: FontKind,
}

impl Default for WorkbenchFontKinds {
    fn default() -> Self {
        Self {
            codicon: FontKind::Custom(0),
            seti: FontKind::Custom(1),
            system: if cfg!(target_os = "macos") { FontKind::Custom(2) } else { FontKind::Ui },
        }
    }
}

/// Active primary sidebar viewlet aligned with VS Code Activity Bar items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActivityView {
    /// File Explorer (`Cmd/Ctrl+Shift+E`).
    #[default]
    Explorer,
    /// Global Project Search (`Cmd/Ctrl+Shift+F`).
    Search,
    /// Git Source Control (`Ctrl+Shift+G`).
    SourceControl,
    /// Open VSX & offline `.vsix` Extensions (`Cmd/Ctrl+Shift+X`).
    Extensions,
    /// Run & Debug DAP panel (`Cmd/Ctrl+Shift+D`).
    Debug,
}

/// Active bottom panel tab aligned with VS Code panel tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelTab {
    /// Diagnostics problems view.
    Problems,
    /// Log output view.
    Output,
    /// Interactive DAP Debug Console REPL (`M8-AC3`).
    DebugConsole,
    /// Integrated pure-CPU terminal view.
    #[default]
    Terminal,
}

/// Open document record pairing a `TextBuffer` with its latest background `SyntaxSnapshot`.
pub struct BufferEntry {
    /// Headless rope-backed editable buffer.
    pub buffer: TextBuffer,
    /// Resolved language grammar identifier.
    pub language: LanguageId,
    /// Latest immutable Tree-sitter snapshot for highlighting, folds, and symbols.
    pub syntax: Arc<SyntaxSnapshot>,
    /// Cached gutter line-diff marks against the buffer's saved baseline.
    pub gutter_diff: Vec<(u32, LineDiffMark)>,
    /// Buffer version at which `gutter_diff` was last computed.
    gutter_diff_version: u64,
    /// Whether `gutter_diff` was computed while dirty.
    gutter_diff_was_dirty: bool,
    /// Cached breadcrumbs key `(syntax_version, cursor_line_0based)`.
    breadcrumbs_cache_key: Option<(u64, u32)>,
    /// Cached breadcrumbs matching `breadcrumbs_cache_key`.
    breadcrumbs_cache: Vec<String>,
    /// Pending external on-disk modification conflict (`(disk_bytes, disk_mtime)`).
    pub(super) external_conflict: Option<(Vec<u8>, Option<std::time::SystemTime>)>,
    /// Optional per-buffer indentation override `(insert_spaces, tab_size)` from Status Bar picker.
    pub(crate) indent_override: Option<(bool, u32)>,
}

impl BufferEntry {
    pub(super) fn new(buffer: TextBuffer, language: LanguageId, syntax: Arc<SyntaxSnapshot>) -> Self {
        let ver = buffer.version();
        let dirty = buffer.is_dirty();
        Self {
            buffer,
            language,
            syntax,
            gutter_diff: Vec::new(),
            gutter_diff_version: ver,
            gutter_diff_was_dirty: dirty,
            breadcrumbs_cache_key: None,
            breadcrumbs_cache: Vec::new(),
            external_conflict: None,
            indent_override: None,
        }
    }

    pub(super) fn cached_breadcrumbs(&mut self, rel_path: &Path, cursor_line_0based: u32) -> &[String] {
        let key = (self.syntax.version, cursor_line_0based);
        if self.breadcrumbs_cache_key != Some(key) {
            self.breadcrumbs_cache =
                build_breadcrumbs_for_path(rel_path, &self.syntax, cursor_line_0based);
            self.breadcrumbs_cache_key = Some(key);
        }
        &self.breadcrumbs_cache
    }

    pub(super) fn refresh_gutter_diff(&mut self) {
        let dirty = self.buffer.is_dirty();
        let ver = self.buffer.version();
        if !dirty {
            if self.gutter_diff_was_dirty || !self.gutter_diff.is_empty() {
                self.gutter_diff.clear();
            }
            self.gutter_diff_version = ver;
            self.gutter_diff_was_dirty = false;
            return;
        }
        if self.gutter_diff_was_dirty && self.gutter_diff_version == ver {
            return;
        }
        self.gutter_diff = self.buffer.compute_gutter_diff();
        self.gutter_diff_version = ver;
        self.gutter_diff_was_dirty = true;
    }
}

/// Per-tab viewport state kept out of `EditorTab` so `EditorTab` stays `Eq`.
#[derive(Clone, Debug, Default)]
pub struct TabViewState {
    /// Horizontal scroll offset in logical pixels.
    pub scroll_x: f32,
    /// Vertical scroll offset in logical pixels.
    pub scroll_y: f32,
    /// Zero-based start lines of currently collapsed fold ranges.
    pub folded_lines: BTreeSet<u32>,
    /// Drag selection anchor while primary mouse button is held.
    pub drag_anchor: Option<usize>,
    /// Cached previous-frame canvas rect in window coordinates.
    pub last_rect: Rect,
}

/// Converts an `Rgba8` theme token into a `cpui::Color`.
#[must_use]
pub fn to_cpui_color(c: Rgba8) -> Color {
    Color::hex(c.to_rgb_u32()).alpha(c.alpha_f32())
}

/// Converts an `Rgba8` theme token into a low-level `cpui_render::Color` (`0xAARRGGBB`).
#[must_use]
pub fn to_render_color(c: Rgba8) -> RenderColor {
    to_cpui_color(c)
}

pub(crate) fn transparent() -> Color {
    Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }
}

/// Maps `WorkbenchColors` directly into a `cpui::Theme` with `motion: 0.0` for zero-flicker
/// single-frame theme switching.
#[must_use]
pub fn cpui_theme_from_workbench(colors: &WorkbenchColors, is_dark: bool) -> Theme {
    vsc_ui::cpui_theme_from_workbench(colors, is_dark)
}

/// Converts a platform-neutral `KeyStroke` into a `cpui::Shortcut`.
#[must_use]
pub fn to_cpui_shortcut(stroke: KeyStroke) -> Shortcut {
    let key_code = match stroke.key {
        KeyToken::Char(c) => KeyCode::Char(c),
        KeyToken::F(1) => KeyCode::Named(Key::F1),
        KeyToken::F(2) => KeyCode::Named(Key::F2),
        KeyToken::F(3) => KeyCode::Named(Key::F3),
        KeyToken::F(4) => KeyCode::Named(Key::F4),
        KeyToken::F(5) => KeyCode::Named(Key::F5),
        KeyToken::F(6) => KeyCode::Named(Key::F6),
        KeyToken::F(7) => KeyCode::Named(Key::F7),
        KeyToken::F(8) => KeyCode::Named(Key::F8),
        KeyToken::F(9) => KeyCode::Named(Key::F9),
        KeyToken::F(10) => KeyCode::Named(Key::F10),
        KeyToken::F(11) => KeyCode::Named(Key::F11),
        KeyToken::F(_) => KeyCode::Named(Key::F12),
        KeyToken::Enter => KeyCode::Named(Key::Enter),
        KeyToken::Escape => KeyCode::Named(Key::Escape),
        KeyToken::Tab => KeyCode::Named(Key::Tab),
        KeyToken::Space => KeyCode::Named(Key::Space),
        KeyToken::Backspace => KeyCode::Named(Key::Backspace),
        KeyToken::Delete => KeyCode::Named(Key::Delete),
        KeyToken::Up => KeyCode::Named(Key::Up),
        KeyToken::Down => KeyCode::Named(Key::Down),
        KeyToken::Left => KeyCode::Named(Key::Left),
        KeyToken::Right => KeyCode::Named(Key::Right),
        KeyToken::Home => KeyCode::Named(Key::Home),
        KeyToken::End => KeyCode::Named(Key::End),
        KeyToken::PageUp => KeyCode::Named(Key::PageUp),
        KeyToken::PageDown => KeyCode::Named(Key::PageDown),
    };
    let mut mods = Mods::default();
    mods.cmd = stroke.mods.contains(KeyMods::CMD);
    mods.ctrl = stroke.mods.contains(KeyMods::CTRL);
    mods.alt = stroke.mods.contains(KeyMods::ALT);
    mods.shift = stroke.mods.contains(KeyMods::SHIFT);
    Shortcut {
        mods,
        key: key_code,
    }
}

pub(crate) fn render_codicon(
    ui: &mut Ui<'_>,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    name: &str,
    fallback: &str,
    size: f32,
    color: Color,
) {
    let glyph = icons.codicon_char(name);
    debug_assert!(glyph.is_some(), "missing codicon `{name}` in codicon.ttf mapping");
    if let Some(ch) = glyph {
        ui.text(ch)
            .font(font_kinds.codicon)
            .text_size(size)
            .text_color(color);
    } else {
        ui.text(fallback).text_size(size).text_color(color);
    }
}

pub(crate) fn render_resolved_icon(
    ui: &mut Ui<'_>,
    icon: ResolvedFileIcon,
    font_kinds: WorkbenchFontKinds,
    bitmaps: &HashMap<u32, Bitmap>,
    size: f32,
) {
    match icon {
        ResolvedFileIcon::FontGlyph {
            font_family,
            codepoint,
            color,
        } => {
            let kind = if font_family == SETI_FONT_FAMILY {
                font_kinds.seti
            } else if font_family == CODICON_FONT_FAMILY {
                font_kinds.codicon
            } else {
                FontKind::Ui
            };
            let glyph_size = if font_family == SETI_FONT_FAMILY {
                size + 2.0
            } else {
                size
            };
            ui.text(codepoint)
                .font(kind)
                .text_size(glyph_size)
                .text_color(to_cpui_color(color));
        }
        ResolvedFileIcon::CpuBitmap {
            cache_key,
            width,
            height,
        } => {
            if let Some(bmp) = bitmaps.get(&cache_key) {
                ui.image(bmp).size(f32::from(width), f32::from(height));
            }
        }
    }
}

/// Renders a resolved file/folder icon inside a fixed-width (`slot_w × slot_h`) container and
/// returns that container's layout [`cpui::Rect`].
///
/// Seti glyphs (`seti.ttf`) all share `lsb = 0` while a subset of glyphs (`_lock`, `_default`,
/// etc.) carry extra right sidebearing (`adv = 1200` vs `1000`); left-aligning them inside the
/// fixed `slot_w` box keeps both the slot `center_x` (`0.0px` diff) AND visible glyph ink aligned.
/// Codicons and rasterized bitmaps are centered strictly inside the fixed slot.
pub(crate) fn render_resolved_icon_slot(
    ui: &mut Ui<'_>,
    icon: ResolvedFileIcon,
    font_kinds: WorkbenchFontKinds,
    bitmaps: &HashMap<u32, Bitmap>,
    size: f32,
    slot_w: f32,
    slot_h: f32,
) -> cpui::Rect {
    let is_seti = matches!(
        icon,
        ResolvedFileIcon::FontGlyph {
            font_family: SETI_FONT_FAMILY,
            ..
        }
    );
    let style = if is_seti {
        cpui::Style::row().size(slot_w, slot_h).items_center().justify_start()
    } else {
        cpui::Style::row().size(slot_w, slot_h).center()
    };
    let (_, resp) = ui.container(style).children_with_response(|ui| {
        render_resolved_icon(ui, icon, font_kinds, bitmaps, size);
    });
    resp.rect()
}

pub(crate) fn file_icon_for_path(
    icons: &VsCodeIconTheme,
    rel_path: &Path,
    lang: LanguageId,
) -> ResolvedFileIcon {
    let name = rel_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let ext = rel_path.extension().and_then(|e| e.to_str());
    icons.resolve_file_icon(name, ext, lang)
}

pub(super) fn empty_syntax_snapshot(buffer_id: BufferId, version: u64, language: LanguageId) -> SyntaxSnapshot {
    SyntaxSnapshot {
        buffer_id,
        version,
        language,
        line_highlights: Vec::new(),
        folds: Vec::new(),
        symbols: Vec::new(),
    }
}

pub(super) fn build_breadcrumbs_for_path(
    rel_path: &Path,
    syntax: &SyntaxSnapshot,
    cursor_line_0based: u32,
) -> Vec<String> {
    let mut crumbs: Vec<String> = rel_path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .collect();
    // `syntax.symbols` is sorted by ascending start line (DFS pre-order).
    // Limit the backward scan from the cursor start boundary so 100k-symbol files stay O(log N).
    let upper = syntax
        .symbols
        .partition_point(|s| *s.line_range.start() <= cursor_line_0based);
    let lower = upper.saturating_sub(256);
    if let Some(sym) = syntax.symbols[lower..upper]
        .iter()
        .filter(|s| s.line_range.contains(&cursor_line_0based))
        .min_by_key(|s| s.line_range.end().saturating_sub(*s.line_range.start()))
    {
        crumbs.push(sym.name.clone());
    }
    crumbs
}

pub(super) fn ts_edit_to_input_edit(delta: &rscode_core::TreeSitterEditDelta) -> rscode_syntax::InputEdit {
    input_edit_from_points(
        delta.start_byte,
        delta.old_end_byte,
        delta.new_end_byte,
        delta.start_point,
        delta.old_end_point,
        delta.new_end_point,
    )
}
