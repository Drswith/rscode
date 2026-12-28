//! Editor group breadcrumbs strip, active tab viewport dispatch, and external conflict banner.

#[path = "breadcrumb_picker.rs"]
pub mod breadcrumb_picker;

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use cpui::{Rect, Sizing, Style, Ui};
use rscode_core::BufferId;

use super::{GroupEvents, GroupRenderCtx};
use crate::diff_editor::{self, DiffHeaderAction};
use crate::editor_groups::{EditorGroup, TabKind};
use crate::extensions::{ExtensionsAction, detail as ext_detail};
use crate::keybindings_editor::{
    KeybindingsEditorAction, KeybindingsEditorState, render as keybindings_render,
};
use crate::preview::PreviewState;
use crate::settings_editor::{SettingsEditorAction, SettingsEditorState, render as settings_render};
use crate::vsc_ui::{
    VscBreadcrumbSegment, VscBreadcrumbs, VscButton, VscButtonKind, codicon_glyph,
};
use crate::{
    ConflictBannerAction, DIFF_CANVAS_TAG_BASE, file_icon_for_path, hash_editor_revision,
    render_codicon, to_cpui_color,
};

fn enclosing_symbol(
    symbols: &[rscode_syntax::SymbolBreadcrumb],
    line: u32,
) -> Option<&rscode_syntax::SymbolBreadcrumb> {
    let upper = symbols.partition_point(|s| *s.line_range.start() <= line);
    symbols[upper.saturating_sub(256)..upper]
        .iter()
        .filter(|s| s.line_range.contains(&line))
        .min_by_key(|s| s.line_range.end().saturating_sub(*s.line_range.start()))
}

#[test]
fn outline_gap_has_no_active_symbol() {
    let symbols = [rscode_syntax::SymbolBreadcrumb {
        name: "first".into(),
        kind_codicon: "symbol-function",
        line_range: 1..=3,
    }];
    assert_eq!(enclosing_symbol(&symbols, 3), Some(&symbols[0]));
    assert_eq!(enclosing_symbol(&symbols, 4), None);
}

pub(super) fn render_breadcrumbs(ui: &mut Ui<'_>, group: &EditorGroup, ctx: &GroupRenderCtx<'_>) {
    let is_modern = ctx.shell_metrics.is_modern();
    let border = to_cpui_color(ctx.theme.colors.tab_border);

    ui.container(Style::column().w_fill().h(22).px(if is_modern { 1 } else { 0 }).overflow_hidden())
        .children(|ui| {
            if let Some(tab) = group.active_tab_ref() {
                let path_seg_count = tab.rel_path.components().count();
                let len = tab.breadcrumbs.len();
                let mut segs = [VscBreadcrumbSegment::path(""); 16];
                let count = len.min(segs.len());
                let (file_glyph, file_color) = match file_icon_for_path(
                    ctx.icons,
                    &tab.rel_path,
                    tab.language,
                ) {
                    rscode_theme::ResolvedFileIcon::FontGlyph {
                        font_family,
                        codepoint,
                        color,
                    } if font_family.eq_ignore_ascii_case("seti") => {
                        (Some(codepoint), Some(to_cpui_color(color)))
                    }
                    _ => (None, None),
                };
                let symbol_glyph = codicon_glyph("symbol-method");
                let symbols = ctx.path_to_buffer.get(&tab.rel_path)
                    .and_then(|id| ctx.buffers.get(id))
                    .filter(|_| tab.kind == TabKind::Text)
                    .map_or(&[][..], |entry| entry.syntax.symbols.as_slice());
                let active_sym = enclosing_symbol(symbols, tab.cursor_line.saturating_sub(1));
                let active_sym_glyph = active_sym
                    .and_then(|s| resolve_symbol_codicon(s.kind_codicon))
                    .or(symbol_glyph);
                let active_sym_color = active_sym
                    .map(|s| to_cpui_color(ctx.theme.colors.symbol_icon_fg(s.kind_codicon)));
                for (i, seg_label) in tab.breadcrumbs.iter().take(count).enumerate() {
                    let is_symbol = tab.kind == TabKind::Text
                        && i + 1 == len
                        && len > path_seg_count
                        && path_seg_count > 0;
                    let is_file = tab.kind == TabKind::Text
                        && ((len > path_seg_count && i + 1 == path_seg_count)
                            || (len == path_seg_count && i + 1 == len));
                    segs[i] = if is_symbol {
                        VscBreadcrumbSegment::symbol(
                            seg_label.as_str(),
                            active_sym_glyph,
                            active_sym_color,
                        )
                    } else if is_file {
                        VscBreadcrumbSegment::file(seg_label.as_str(), file_glyph, file_color)
                    } else {
                        VscBreadcrumbSegment::path(seg_label.as_str())
                    };
                }
                let mut total_len = count;
                if tab.kind == TabKind::Text
                    && len == path_seg_count
                    && path_seg_count > 0
                    && total_len < segs.len()
                    && !symbols.is_empty()
                {
                    // breadcrumbsModel.ts:125 and breadcrumbsControl.ts:93 keep the outline
                    // picker reachable between symbols without claiming the first is active.
                    segs[total_len] = match active_sym {
                        Some(sym) => VscBreadcrumbSegment::symbol(
                            sym.name.as_str(), active_sym_glyph, active_sym_color,
                        ),
                        None => VscBreadcrumbSegment::path("…"),
                    };
                    total_len += 1;
                }
                let selected = breadcrumb_picker::selected_segment(group.id, tab.id);
                let out = VscBreadcrumbs::show_selected(ui, &segs[..total_len], selected, |ui, item| {
                    crate::vsc_ui::tabs::resource_hover(
                        ui, item, super::TabPath(ctx.workspace_root, &tab.rel_path), ctx.tab_hover_delay,
                        None, |ui, bounds| breadcrumb_glass(ui, bounds, ctx, tab),
                    );
                });
                if let Some(clicked_idx) = out.clicked_index {
                    let is_sym = breadcrumb_picker::is_symbol_segment_idx(
                        tab.kind,
                        total_len,
                        path_seg_count,
                        clicked_idx,
                    );
                    breadcrumb_picker::toggle_for_segment(
                        group.id,
                        tab.id,
                        clicked_idx,
                        (out.clicked_rect, ui.pointer()),
                        &tab.rel_path,
                        is_sym.then_some(tab.cursor_line),
                        ctx,
                    );
                    ui.request_repaint();
                }
            } else {
                // Keep empty editor area clean (`editor.background`, zero fake "No open editor" strip).
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(if is_modern { 22 } else { 21 })
                        .bg(to_cpui_color(ctx.theme.colors.editor_bg)),
                );
            }
            if !is_modern {
                ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});
            }
        });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_group_body(
    ui: &mut Ui<'_>,
    group: &EditorGroup,
    is_group_active: bool,
    ctx: &GroupRenderCtx<'_>,
    preview: &mut PreviewState,
    settings_editor: &mut SettingsEditorState,
    keybindings_editor: &mut KeybindingsEditorState,
    ext_detail_tabs: &mut HashMap<u64, ext_detail::ExtensionDetailState>,
    ext_empty_images: &HashMap<PathBuf, crate::preview::markdown::PreviewImageEntry>,
    events: &mut GroupEvents,
    canvas_responses: &mut Vec<(u64, u64, cpui::Response)>,
    diff_canvas_responses: &mut Vec<(u64, u64, u64, cpui::Response)>,
    diff_header_actions: &mut Vec<(u64, DiffHeaderAction)>,
    conflict_banner_actions: &mut Vec<(BufferId, ConflictBannerAction)>,
) {
    let tab_inactive_fg = to_cpui_color(ctx.theme.colors.tab_inactive_fg);
    if let Some(tab) = group.active_tab_ref()
        && tab.kind == TabKind::SettingsEditor
    {
        let act = settings_render::render_settings_editor(
            ui, settings_editor, ctx.theme, ctx.nls, ctx.icons, ctx.font_kinds, ctx.keymap, ctx.when_ctx,
        );
        if act != SettingsEditorAction::None {
            events.settings_editor_action = act;
        }
    } else if let Some(tab) = group.active_tab_ref()
        && tab.kind == TabKind::KeybindingsEditor
    {
        let act = keybindings_render::render_keybindings_editor(
            ui, keybindings_editor, ctx.keymap, ctx.commands, ctx.theme, ctx.nls, ctx.icons, ctx.font_kinds,
        );
        if act != KeybindingsEditorAction::None {
            events.keybindings_editor_action = act;
        }
    } else if let Some(tab) = group.active_tab_ref()
        && let TabKind::ExtensionDetail { detail_id } = tab.kind
        && let Some(detail_state) = ext_detail_tabs.get_mut(&detail_id)
    {
        let act = ext_detail::render_extension_detail_tab(
            ui, detail_state, ext_empty_images, ctx.theme, ctx.icons, ctx.font_kinds,
        );
        if act != ExtensionsAction::None {
            events.extension_detail_action = act;
        }
    } else if let Some(tab) = group.active_tab_ref()
        && matches!(tab.kind, TabKind::MarkdownPreview | TabKind::SvgPreview)
    {
        preview.render_tab(ui, &tab.rel_path, tab.kind, ctx.workspace_root, ctx.theme);
    } else if let Some(tab) = group.active_tab_ref()
        && let TabKind::Diff { diff_id } = tab.kind
        && let Some(diff_state) = ctx.diff_tabs.get(&diff_id)
    {
        let h_act = diff_editor::render_diff_header(ui, diff_state, ctx.theme, ctx.icons, ctx.font_kinds);
        if h_act != DiffHeaderAction::None {
            diff_header_actions.push((diff_id, h_act));
        }
        let (right_ver, right_caret_head) = ctx
            .path_to_buffer
            .get(&diff_state.rel_path)
            .and_then(|id| ctx.buffers.get(id))
            .map_or((0, 0), |e| (e.buffer.version(), e.buffer.selections().primary().head));
        let mut h = DefaultHasher::new();
        diff_state.id.hash(&mut h);
        diff_state.left_version.hash(&mut h);
        diff_state.right_override_version.hash(&mut h);
        right_ver.hash(&mut h);
        right_caret_head.hash(&mut h);
        diff_state.inline_mode.hash(&mut h);
        diff_state.active_hunk.hash(&mut h);
        diff_state.aligned.rows.len().hash(&mut h);
        diff_state.scroll_x.to_bits().hash(&mut h);
        diff_state.scroll_y.to_bits().hash(&mut h);
        (ctx.diff_focused || ctx.focus_diff_pending).hash(&mut h);
        ctx.theme.id.hash(&mut h);
        diff_state.last_rect.w.to_bits().hash(&mut h);
        diff_state.last_rect.h.to_bits().hash(&mut h);
        ctx.settings_revision.hash(&mut h);
        if ctx.diff_focused {
            ctx.blink_visible.hash(&mut h);
        }
        let resp = ui
            .custom_area(DIFF_CANVAS_TAG_BASE + group.id as u32, Sizing::FILL, Sizing::FILL)
            .opaque()
            .revision(h.finish())
            .track_pointer()
            .response();
        diff_canvas_responses.push((group.id, tab.id, diff_id, resp));
    } else if let Some(tab) = group.active_tab_ref()
        && let Some(&buf_id) = ctx.path_to_buffer.get(&tab.rel_path)
        && let Some(entry) = ctx.buffers.get(&buf_id)
    {
        if entry.external_conflict.is_some() {
            render_external_conflict_banner(ui, buf_id, ctx, conflict_banner_actions);
        }
        let view = ctx.tab_views.get(&tab.id);
        let (scroll_x, scroll_y, last_rect) =
            view.map_or((0.0, 0.0, Rect::default()), |v| (v.scroll_x, v.scroll_y, v.last_rect));
        let folded = view.map_or(ctx.empty_folds, |v| &v.folded_lines);
        let input_preedit = ui.input().preedit.as_str();
        let input_preedit_cursor = ui.input().preedit_cursor.filter(|&(s, e)| {
            s <= e && input_preedit.is_char_boundary(s) && input_preedit.is_char_boundary(e)
        });
        let rev = hash_editor_revision(
            entry,
            is_group_active,
            ctx.editor_focused || ctx.focus_editor_pending,
            if is_group_active { ctx.blink_visible } else { true },
            scroll_x,
            scroll_y,
            input_preedit,
            input_preedit_cursor,
            ctx.find_matches.map(|m| m.len()),
            ctx.active_find_match,
            folded,
            ctx.diagnostics_revision,
            ctx.inlay_hints_revision,
            ctx.debug_gutter_revision,
            ctx.settings_revision,
            &ctx.theme.id,
            last_rect.w,
            last_rect.h,
        );
        let mut rev = rev;
        let preview = breadcrumb_picker::symbol_preview(group.id, tab.id);
        let modal = settings_editor.modal_open || keybindings_editor.modal_open;
        let covered = modal
            || ctx.when_ctx.contains(rscode_workspace::WhenContext::QUICK_INPUT_OPEN)
            || crate::vsc_ui::floating_menu::active_menu_rect().is_some()
            || breadcrumb_picker::is_breadcrumb_picker_open();
        let pointer = ui.pointer().filter(|_| !covered);
        let minimap = crate::editor_canvas::minimap::update_pointer(last_rect, pointer);
        let editor_focus = crate::focus_zone::current_focus_zone() == crate::focus_zone::FocusZone::Editor
            && (ctx.editor_focused || ctx.focus_editor_pending);
        let overlay = crate::editor_canvas::overlays::update(
            ui, canvas_responses.is_empty(), group.id, tab.id, view, entry,
            is_group_active && !modal && (editor_focus || preview.is_some()),
            is_group_active && ctx.find_matches.is_some(), modal, covered, ctx.leaf_count > 1,
        );
        if minimap || overlay.opacity > 0.0 || overlay.bulb || overlay.covered {
            let mut hash = DefaultHasher::new();
            rev.hash(&mut hash);
            overlay.covered.hash(&mut hash);
            overlay.bulb.hash(&mut hash);
            overlay.opacity.to_bits().hash(&mut hash);
            if minimap || overlay.opacity > 0.0 {
                pointer.map(|(x, y)| (x.to_bits(), y.to_bits())).hash(&mut hash);
            }
            rev = hash.finish();
        }
        let rev = preview
            .map_or(rev, |(start, end)| rev ^ (u64::from(start) << 32) ^ u64::from(end));
        // editorBorder.css uses border-box, with a shared left seam in compact mode.
        let frame = match ctx.shell_metrics.mode {
            crate::shell_metrics::ShellMode::ModernDefault => Style::column().fill().px(1),
            crate::shell_metrics::ShellMode::ModernCompact => Style::column().fill().pr(1),
            crate::shell_metrics::ShellMode::Classic => Style::column().fill(),
        };
        let resp = ui.container(frame).children(|ui| {
            ui.custom_area(group.id as u32, Sizing::FILL, Sizing::FILL)
                .opaque()
                .revision(rev)
                .ime()
                .track_pointer()
                .response()
        });
        canvas_responses.push((group.id, tab.id, resp));
    } else {
        ui.container(Style::column().fill().center().gap(8).overflow_hidden())
            .children(|ui| {
                ui.text("rscode")
                    .text_size(24)
                    .font_semibold()
                    .truncate()
                    .text_color(tab_inactive_fg);
                ui.text("Press Cmd+P to open a file")
                    .text_sm()
                    .truncate()
                    .text_color(tab_inactive_fg);
                if ctx.leaf_count > 1
                    && VscButton::show(ui, "Close Group", VscButtonKind::Secondary, true).clicked()
                {
                    events.close_group = Some(group.id);
                }
            });
    }

    if let Some(tab) = group.active_tab_ref()
        && let Some(act) = breadcrumb_picker::render_if_open(ui, group.id, tab.id, ctx)
    {
        events.tab_context_action = Some((group.id, group.active_tab, act));
    }
}

/// Resolves symbol codicons missing from `vsc_ui/palette.rs` using exact upstream
/// `Code - OSS 1.151.1` `codiconsLibrary.ts` codepoints.
fn resolve_symbol_codicon(kind_codicon: &str) -> Option<char> {
    codicon_glyph(kind_codicon).or(match kind_codicon {
        "symbol-namespace" => char::from_u32(0xEA8B),
        "symbol-method" | "symbol-function" => char::from_u32(0xEA8C),
        "symbol-struct" => char::from_u32(0xEA91),
        "symbol-enum" => char::from_u32(0xEA95),
        "symbol-class" => char::from_u32(0xEB5B),
        "symbol-constant" => char::from_u32(0xEB5D),
        "symbol-enum-member" => char::from_u32(0xEB5E),
        "symbol-interface" => char::from_u32(0xEB61),
        "symbol-property" => char::from_u32(0xEB65),
        _ => None,
    })
}

fn render_external_conflict_banner(
    ui: &mut Ui<'_>,
    buf_id: BufferId,
    ctx: &GroupRenderCtx<'_>,
    actions: &mut Vec<(BufferId, ConflictBannerAction)>,
) {
    let warn_fg = to_cpui_color(ctx.theme.colors.editor_warning_fg);
    let fg = to_cpui_color(ctx.theme.colors.editor_fg);
    ui.container(
        Style::row()
            .w_fill()
            .h(30)
            .px(12)
            .gap(8)
            .items_center()
            .justify_between()
            .bg(warn_fg.alpha(0.16))
            .border(1, warn_fg.alpha(0.45)),
    )
    .children(|ui| {
        ui.row().gap(6).items_center().children(|ui| {
            render_codicon(ui, ctx.icons, ctx.font_kinds, "warning", "⚠", 13.0, warn_fg);
            ui.text("File changed on disk.")
                .text_size(11)
                .font_semibold()
                .text_color(fg);
        });
        ui.row().gap(6).items_center().children(|ui| {
            if VscButton::show(ui, "Compare Diff", VscButtonKind::Secondary, true).clicked() {
                actions.push((buf_id, ConflictBannerAction::CompareDiff));
            }
            if VscButton::show(ui, "Overwrite (Save)", VscButtonKind::Secondary, true).clicked() {
                actions.push((buf_id, ConflictBannerAction::OverwriteSave));
            }
            if VscButton::show(ui, "Reload from Disk", VscButtonKind::Secondary, true).clicked() {
                actions.push((buf_id, ConflictBannerAction::ReloadFromDisk));
            }
        });
    });
}

// frostedGlass.css:12,59–63,156–174 and layoutService.ts:64–68. Filter the
// editor under the breadcrumb, then apply the hover tint inside its padding box.
fn breadcrumb_glass(
    ui: &mut Ui<'_>,
    bounds: Rect,
    ctx: &GroupRenderCtx<'_>,
    tab: &crate::editor_groups::EditorTab,
) -> Option<cpui::Bitmap> {
    use crate::editor_canvas::{EDITOR_FONT_SIZE, EDITOR_TAB_WIDTH, EditorLayout, char_cell_width};
    use crate::vsc_ui::{CORNER_RADIUS_LARGE, STROKE_THICKNESS};

    let view = ctx.tab_views.get(&tab.id)?;
    let entry = ctx.buffers.get(ctx.path_to_buffer.get(&tab.rel_path)?)?;
    let canvas = view.last_rect;
    if !view.folded_lines.is_empty() || bounds.intersect(canvas) != bounds {
        return None;
    }
    let (w, h) = (bounds.w as usize, bounds.h as usize);
    let radius = CORNER_RADIUS_LARGE - STROKE_THICKNESS;
    if bounds.w < 2.0 * radius || bounds.h < 2.0 * radius {
        return None;
    }
    let c = &ctx.theme.colors;
    let buf = &entry.buffer;
    let caret = buf.selections().primary();
    let current = caret.is_caret().then(|| buf.char_to_point(caret.head).line);
    let tab_width = entry.indent_override.map_or(EDITOR_TAB_WIDTH, |(_, n)| n.max(1));
    let font = ui.font_system().metrics(cpui::Font::mono(EDITOR_FONT_SIZE));
    let layout = EditorLayout::compute(buf.line_count(), font.cell);
    let x0 = canvas.x - bounds.x + layout.code_origin_x - view.scroll_x;
    let y0 = canvas.y - bounds.y + layout.pad_top - view.scroll_y;
    let tint = c.widget_surface.editor_hover_widget_background;
    let key = (
        "breadcrumb-glass", tab.id, buf.version(), current, tab_width, ctx.settings_revision,
        [w, h], [x0, y0, font.cell, font.x_height].map(f32::to_bits),
        [tint, c.editor_bg, c.editor_fg, c.editor_line_highlight_bg],
    );
    ui.local(key, || {
        const SIGMA: f32 = 12.0;
        const REACH: i32 = (3.0 * SIGMA) as i32;
        let kernel = std::array::from_fn::<_, { (2 * REACH + 1) as usize }, _>(|i| {
            (-0.5 * ((i as i32 - REACH) as f32 / SIGMA).powi(2)).exp()
        });
        let sum = kernel.iter().sum::<f32>();
        let weight = |d: f32| {
            kernel.get((d.round() as i32 + REACH) as usize).copied().unwrap_or_default() / sum
        };
        let mut ink = vec![0.0; w * h];
        let mut highlight = vec![0.0; h];
        let mut row = vec![0.0; w];
        let first = (view.scroll_y / layout.line_h).floor().max(0.0) as u32;
        for line in first..buf.line_count() {
            let top = y0 + line as f32 * layout.line_h;
            if top >= bounds.h + REACH as f32 {
                break;
            }
            if current == Some(line) {
                for (j, value) in highlight.iter_mut().enumerate() {
                    *value = (0..layout.line_h as usize).map(|i| weight(j as f32 - top - i as f32)).sum();
                }
            }
            // As in Quick Input, sample the text at cell centers with blockRenderChar
            // coverage (minimapCharRenderer.ts:111) over the font's x-height.
            row.fill(0.0);
            let mut col = 0;
            for ch in buf.rope().line(line as usize).chars() {
                let cells = char_cell_width(ch, col, tab_width);
                let width = cells as f32 * layout.cell_w;
                let center = x0 + col as f32 * layout.cell_w + width * 0.5;
                if center > bounds.w + REACH as f32 {
                    break;
                }
                col += cells;
                if ch.is_whitespace() {
                    continue;
                }
                let start = (center - REACH as f32).max(0.0) as usize;
                let end = (center + REACH as f32).ceil() as usize;
                for (i, coverage) in row.iter_mut().enumerate().take(end).skip(start) {
                    *coverage += width * font.x_height * 0.5 * weight(i as f32 + 0.5 - center);
                }
            }
            for (j, dst) in ink.chunks_exact_mut(w).enumerate() {
                let dy = weight(j as f32 + 0.5 - top - layout.line_h * 0.5);
                for (value, area) in dst.iter_mut().zip(&row) {
                    *value += area * dy;
                }
            }
        }
        let mut rgba = Vec::with_capacity(w * h * 4);
        let active = c.editor_line_highlight_bg.composite_over(c.editor_bg);
        for (y, row) in ink.chunks_exact(w).enumerate() {
            let surface = c.editor_bg.mix(active, highlight[y]);
            for (x, &density) in row.iter().enumerate() {
                let base = surface.mix(c.editor_fg, density);
                let color = base.mix(tint.opaque(), tint.alpha_f32() * 0.8);
                let alpha = padding_coverage(x, y, w, h, radius);
                rgba.extend([color.r, color.g, color.b, (alpha * 255.0).round() as u8]);
            }
        }
        cpui::Bitmap::from_rgba(w as u32, h as u32, rgba)
    })
}

// Same rounded padding-box rasterization as vsc_ui/tooltip/glass.rs.
// Integrate the unit tent over the signed distance to the rounded rectangle.
fn padding_coverage(x: usize, y: usize, w: usize, h: usize, radius: f32) -> f32 {
    let dx = radius - (x.min(w - 1 - x) as f32 + 0.5);
    let dy = radius - (y.min(h - 1 - y) as f32 + 0.5);
    let inside = radius - dx.max(0.).hypot(dy.max(0.));
    let tail = (1. - inside.abs()).max(0.).powi(2) * 0.5;
    if inside >= 0. { 1. - tail } else { tail }
}

#[test]
fn breadcrumb_glass_clips_all_four_corners_equally() {
    let radius = crate::vsc_ui::CORNER_RADIUS_LARGE - crate::vsc_ui::STROKE_THICKNESS;
    let coverage = |x, y| padding_coverage(x, y, 48, 23, radius);
    assert_eq!(coverage(0, 0), coverage(47, 22));
    assert_eq!(coverage(0, 0), coverage(0, 22));
    assert_eq!(coverage(0, 0), coverage(47, 0));
    assert!(coverage(0, 0) < coverage(24, 0));
    assert_eq!(coverage(24, 11), 1.);
}

#[test]
fn clicking_outline_ellipsis_between_symbols_opens_picker() {
    use crate::WorkbenchApp;
    use cpui_test::{Harness, Role, Setup};

    let mut fonts = cpui_test::fonts();
    let mut app = WorkbenchApp::new(Vec::new());
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    app.open_memory_buffer(
        "src/example.ts".into(),
        "export function start() {}\n\nexport function finish() {}\n",
        false,
    );
    app.goto_line_in_active_tab(2, Some(1));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    let item = h.find(Role::Label, "…").expect("outline between symbols");
    h.click_at(item.center());
    h.settle();
    assert!(h.find(Role::Label, "start").is_some());
    assert!(h.find(Role::Label, "finish").is_some());
    h.key(cpui::Key::Escape);
    h.settle();
    assert!(h.find(Role::Label, "finish").is_none());
}
