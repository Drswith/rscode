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
use crate::model::enclosing_symbol;
use crate::editor_groups::{EditorGroup, EditorTab, TabKind};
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

const MAX_SEGMENTS: usize = 16;

// breadcrumbsControl.ts:483 counts the outline picker between symbols as a non-file element.
fn outline_index(tab: &EditorTab, paths: usize, has_outline: bool) -> Option<usize> {
    let len = tab.breadcrumbs.len();
    if tab.kind != TabKind::Text || paths == 0 {
        return None;
    }
    if len > paths && len <= MAX_SEGMENTS {
        return Some(len - 1);
    }
    (len == paths && len < MAX_SEGMENTS && has_outline).then_some(len)
}

impl crate::menus::MenuWhenEnv {
    pub(crate) fn set_breadcrumbs(&mut self, tab: Option<&EditorTab>, entry: Option<&crate::BufferEntry>) {
        self.breadcrumbs_possible = tab.is_some_and(|t| !t.breadcrumbs.is_empty());
        self.breadcrumbs_visible = self.breadcrumbs_possible;
        self.breadcrumbs_has_symbols = tab.is_some_and(|t| {
            let has_outline = entry.is_some_and(|e| !e.syntax.symbols.is_empty());
            outline_index(t, t.rel_path.components().count(), has_outline).is_some()
        });
    }
}

pub(crate) fn render_breadcrumbs(ui: &mut Ui<'_>, group: &EditorGroup, ctx: &GroupRenderCtx<'_>) {
    if !matches!(group.active_tab_ref().map(|tab| tab.kind), Some(TabKind::Diff { .. })) {
        breadcrumb_strip(ui, group, ctx);
    }
}

fn breadcrumb_strip(ui: &mut Ui<'_>, group: &EditorGroup, ctx: &GroupRenderCtx<'_>) {
    let is_modern = ctx.shell_metrics.is_modern();
    let border = to_cpui_color(ctx.theme.colors.tab_border);

    ui.container(Style::column().w_fill().h(crate::vsc_ui::BREADCRUMBS_HEIGHT).px(if is_modern { 1 } else { 0 }).overflow_hidden())
        .children(|ui| {
            if let Some(tab) = group.active_tab_ref() {
                let path_seg_count = tab.rel_path.components().count();
                let len = tab.breadcrumbs.len();
                let mut segs = [VscBreadcrumbSegment::path(""); MAX_SEGMENTS];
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
                let outline = outline_index(tab, path_seg_count, !symbols.is_empty());
                let active_sym = enclosing_symbol(symbols, tab.cursor_line.saturating_sub(1));
                let active_sym_glyph = active_sym
                    .and_then(|s| resolve_symbol_codicon(s.kind_codicon))
                    .or(symbol_glyph);
                let active_sym_color = active_sym
                    .map(|s| to_cpui_color(ctx.theme.colors.symbol_icon_fg(s.kind_codicon)));
                for (i, seg_label) in tab.breadcrumbs.iter().take(count).enumerate() {
                    let is_file = tab.kind == TabKind::Text
                        && ((len > path_seg_count && i + 1 == path_seg_count)
                            || (len == path_seg_count && i + 1 == len));
                    segs[i] = if outline == Some(i) {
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
                if outline == Some(count) {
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
                let out = VscBreadcrumbs::show_selected(ui, &segs[..total_len], selected, |ui, item, idx| {
                    // breadcrumbsControl.ts: FileItem uses the resource of this
                    // segment, not the full file path for all parent folders.
                    if idx >= path_seg_count {
                        if let Some(sym) = active_sym {
                            let kind = sym.kind_codicon.strip_prefix("symbol-").unwrap_or(sym.kind_codicon);
                            crate::vsc_ui::VscHoverTooltip::show_attached(
                                ui, item, format_args!("{} ({})", sym.name, kind), None::<&str>, cpui::Side::Bottom,
                            );
                        }
                        return;
                    }
                    let path = tab.rel_path.ancestors().nth(path_seg_count - idx - 1).unwrap_or(&tab.rel_path);
                    let renderer = if ctx.glass_opacity.is_some() && tab.kind == TabKind::Text {
                        breadcrumb_renderer(ui, item.hovered())
                    } else {
                        None
                    };
                    crate::vsc_ui::tabs::resource_hover(
                        ui, item, crate::tooltip::ResourcePath(ctx.workspace_root, path), ctx.tab_hover_delay,
                        None, |ui, bounds| breadcrumb_glass(
                            ui, bounds, ctx, group.id, tab.id, &mut renderer?.borrow_mut(),
                        ),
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
        ui.container(Style::row().w_fill().h(22).items_center().overflow_hidden()).children(|ui| {
            breadcrumb_strip(ui, group, ctx);
            let act = diff_editor::render_diff_header(ui, diff_state, ctx.theme, ctx.icons, ctx.font_kinds);
            if act != DiffHeaderAction::None {
                diff_header_actions.push((diff_id, act));
            }
        });
        let live = ctx
            .path_to_buffer
            .get(&diff_state.rel_path)
            .and_then(|id| ctx.buffers.get(id));
        let (right_ver, right_caret_head) = live
            .map_or((0, 0), |e| (e.buffer.version(), e.buffer.selections().primary().head));
        let mut h = DefaultHasher::new();
        diff_state.id.hash(&mut h);
        diff_state.left_version.hash(&mut h);
        diff_state.right_override_version.hash(&mut h);
        right_ver.hash(&mut h);
        right_caret_head.hash(&mut h);
        diff_state.inline_mode.hash(&mut h);
        diff_state.split_ratio.to_bits().hash(&mut h);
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
        // Reserve the find view zone once for both panes, retaining the same canvas key.
        let zone = if is_group_active { ctx.find_zone_height } else { 0.0 };
        ui.container(Style::row().w_fill().h(zone));
        let canvas = |ui: &mut Ui<'_>| ui
            .custom_area(DIFF_CANVAS_TAG_BASE + group.id as u32, Sizing::FILL, Sizing::FILL)
            .opaque()
            .revision(h.finish())
            .track_pointer()
            .response();
        let resp = if diff_state.source == diff_editor::DiffSource::WorkingTree
            && diff_state.right_rope_override.is_none()
            && let Some(entry) = live
        {
            ui.container(Style::stack().fill().overflow_hidden()).children(|ui| {
                let resp = canvas(ui);
                // Keep the canvas mounted when switching modes so the next hit has a live rect.
                if !diff_state.inline_mode {
                    let act = diff_editor::gutter::render(ui, &resp, diff_state, entry, ctx, events);
                    if act != DiffHeaderAction::None {
                        diff_header_actions.push((diff_id, act));
                    }
                }
                resp
            })
        } else {
            canvas(ui)
        };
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
        let find_revision = ctx.find_matches.as_ref().filter(|_| is_group_active)
            .map(|m| crate::editor_canvas::overlays::find_revision(ui, m));
        let input_preedit = ui.input().preedit.as_str();
        let input_preedit_cursor = ui.input().preedit_cursor.filter(|&(s, e)| {
            s <= e && input_preedit.is_char_boundary(s) && input_preedit.is_char_boundary(e)
        });
        let rev = hash_editor_revision(
            entry,
            is_group_active,
            is_group_active && (ctx.editor_focused || ctx.focus_editor_pending),
            ctx.blink_visible,
            scroll_x,
            scroll_y,
            input_preedit,
            input_preedit_cursor,
            find_revision,
            ctx.active_find_match,
            folded,
            ctx.diagnostics_revision,
            ctx.inlay_hints_revision,
            ctx.debug.gutter_revision,
            ctx.settings_revision,
            &ctx.theme.id,
            last_rect.w,
            last_rect.h,
        );
        let mut rev = rev;
        let preview = breadcrumb_picker::symbol_preview(group.id, tab.id, view);
        let modal = settings_editor.modal_open || keybindings_editor.modal_open;
        let covered = modal
            || ctx.when_ctx.contains(rscode_workspace::WhenContext::QUICK_INPUT_OPEN)
            || crate::vsc_ui::floating_menu::active_menu_rect().is_some()
            || breadcrumb_picker::is_breadcrumb_picker_open();
        let pointer = ui.pointer().filter(|_| !covered);
        let settings = ctx.lang_settings.get(&entry.language).unwrap_or(ctx.default_settings);
        let opts = &settings.render;
        let cell_w = crate::editor_canvas::minimap::editor_cell_width(
            ui.font_system().metrics(cpui::Font::mono(opts.font_size)).cell, opts.font_size,
        );
        let layout = crate::editor_canvas::EditorLayout::compute_with_metrics(
            entry.buffer.line_count(), cell_w, opts.line_height, opts.line_numbers,
        );
        let minimap = crate::editor_canvas::minimap::update_pointer(
            last_rect, layout.minimap_width(last_rect.w, opts), pointer,
        );
        let editor_focus = crate::focus_zone::current_focus_zone() == crate::focus_zone::FocusZone::Editor
            && (ctx.editor_focused || ctx.focus_editor_pending);
        let edge_hover = opts.word_wrap == crate::editor_canvas::WordWrapMode::Off
            && entry.buffer.line_count() > 1
            && pointer.is_some_and(|(x, y)| {
                crate::editor_canvas::scrollbar::at_edge(last_rect, ctx.shell_metrics, ui.window_size().0, x, y)
            });
        let overlay = crate::editor_canvas::overlays::update(
            ui, canvas_responses.is_empty(), group.id, tab.id, view, entry,
            settings, ctx.theme,
            is_group_active && !modal && (editor_focus || preview.is_some()),
            is_group_active && ctx.find_matches.is_some(), modal, covered, edge_hover, ctx.leaf_count > 1,
        );
        if minimap || overlay.opacity > 0.0 || overlay.bulb || overlay.covered || overlay.decorations.is_some() {
            let mut hash = DefaultHasher::new();
            rev.hash(&mut hash);
            overlay.decorations.is_some().hash(&mut hash);
            overlay.covered.hash(&mut hash);
            overlay.bulb.hash(&mut hash);
            overlay.opacity.to_bits().hash(&mut hash);
            if minimap || overlay.opacity > 0.0 {
                pointer
                    .filter(|&(x, y)| minimap || crate::editor_canvas::overlays::on_scrollbar_track(last_rect, x, y))
                    .map(|(x, y)| (x.to_bits(), y.to_bits()))
                    .hash(&mut hash);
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

// cpui needs a font preload to create an offscreen target. Start it during
// the hover delay, then share the live editor's font system for painting.
fn breadcrumb_renderer(
    ui: &mut Ui<'_>,
    hovered: bool,
) -> Option<std::rc::Rc<std::cell::RefCell<cpui_render::Renderer>>> {
    use cpui_render::{FontPreload, Renderer};
    let wake = ui.waker();
    ui.local_mut("breadcrumb-renderer", || (None, None), |(pending, ready)| {
        if hovered && pending.is_none() && ready.is_none() {
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            std::thread::spawn(move || {
                if let Ok(fonts) = FontPreload::new(&cpui::FontSet::default())
                    && tx.send(fonts).is_ok()
                {
                    wake.wake();
                }
            });
            *pending = Some(rx);
        }
        if let Some(fonts) = pending.as_ref().and_then(|rx| rx.try_recv().ok()) {
            let renderer = Renderer::offscreen_with_preload(1., 1., 1., cpui::Color::hex(0), fonts);
            *ready = Some(std::rc::Rc::new(std::cell::RefCell::new(renderer)));
            *pending = None;
        }
        ready.clone()
    })
}

// frostedGlass.css:12,59–63,156–174. Filter the editor before tinting the padding box.
fn breadcrumb_glass(
    ui: &mut Ui<'_>,
    bounds: Rect,
    ctx: &GroupRenderCtx<'_>,
    group_id: u64,
    tab_id: u64,
    renderer: &mut cpui_render::Renderer,
) -> Option<cpui::Bitmap> {
    use crate::vsc_ui::{CORNER_RADIUS_LARGE, STROKE_THICKNESS, tooltip::glass};

    let opacity = ctx.glass_opacity?;
    let snap = ctx.paint_snapshots.get(&(group_id as u32)).filter(|s| s.tab_id == tab_id)?;
    let view = ctx.tab_views.get(&tab_id)?;
    let entry = ctx.buffers.get(&snap.buffer_id)?;
    let canvas = snap.last_rect;
    let radius = CORNER_RADIUS_LARGE - STROKE_THICKNESS;
    if bounds.intersect(canvas) != bounds || bounds.w < 2. * radius || bounds.h < 2. * radius {
        return None;
    }
    // Cache both caret phases under one revision so blinking never evicts the other image.
    let revision = hash_editor_revision(
        entry, snap.is_group_active, snap.is_editor_focused, false,
        snap.scroll_x, snap.scroll_y, &snap.preedit, snap.preedit_cursor.clone().map(|r| (r.start, r.end)),
        snap.find_matches.as_ref().map(|m| crate::editor_canvas::overlays::find_revision(ui, m)),
        snap.active_find_match, &view.folded_lines,
        ctx.diagnostics_revision, ctx.inlay_hints_revision, ctx.debug.gutter_revision,
        ctx.settings_revision, &ctx.theme.id, canvas.w, canvas.h,
    );
    let (w, h) = (bounds.w as usize, bounds.h as usize);
    let (dx, dy) = (canvas.x - bounds.x, canvas.y - bounds.y);
    let c = &ctx.theme.colors;
    let tint = c.widget_surface.editor_hover_widget_background;
    let fonts = ui.font_system().clone();
    let key = (
        "breadcrumb-glass", tab_id, revision, fonts.revision(), w, h,
        [dx, dy, opacity].map(f32::to_bits), tint, c.editor_bg,
    );
    let paint = || {
        let mut kernel = glass::kernel();
        let sum = kernel.iter().sum::<f32>();
        for weight in &mut kernel {
            *weight /= sum;
        }
        let pad = (kernel.len() / 2) as f32;
        let rect = Rect::new(dx + pad, dy + pad, canvas.w, canvas.h);
        let opts = &ctx.lang_settings.get(&entry.language).unwrap_or(ctx.default_settings).render;
        renderer.set_font_system(fonts);
        let image = renderer.draw_transparent(bounds.w + 2. * pad, bounds.h + 2. * pad, |frame| {
            frame.rect(frame.bounds(), to_cpui_color(c.editor_bg));
            crate::editor_canvas::paint_editor_viewport_with_options(
                frame, rect, &entry.buffer, &entry.syntax, &entry.gutter_diff, &[],
                rscode_lsp::PositionEncoding::Utf16, &view.folded_lines, ctx.theme, snap, opts,
                &mut Vec::new(), &mut Vec::new(), &mut cpui_render::Path::new(),
            );
        });
        let blurred = blur_editor(&image, &kernel);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for (i, base) in blurred.into_iter().enumerate() {
            let color = base.mix(tint.opaque(), tint.alpha_f32() * opacity);
            let alpha = glass::rounded_coverage(i % w, i / w, w, h, radius);
            rgba.extend([color.r, color.g, color.b, (alpha * 255.).round() as u8]);
        }
        cpui::Bitmap::from_rgba(w as u32, h as u32, rgba)
    };
    ui.local_mut(key, || [None, None], |phases| {
        let layer = &mut phases[usize::from(snap.blink_visible)];
        if layer.is_none() {
            *layer = paint();
        }
        layer.clone()
    })
}

fn blur_editor(image: &cpui_render::Snapshot, kernel: &[f32]) -> Vec<rscode_theme::Rgba8> {
    use rscode_theme::Rgba8;
    let stride = image.width as usize;
    let w = stride + 1 - kernel.len();
    let h = image.height as usize + 1 - kernel.len();
    let mut rows = Vec::with_capacity(w * image.height as usize);
    for row in image.pixels.chunks_exact(stride) {
        for window in row.windows(kernel.len()) {
            let mut rgb = [0.; 3];
            for (&pixel, &weight) in window.iter().zip(kernel) {
                let [_, r, g, b] = pixel.to_be_bytes();
                rgb[0] += f32::from(r) * weight;
                rgb[1] += f32::from(g) * weight;
                rgb[2] += f32::from(b) * weight;
            }
            rows.push(rgb);
        }
    }
    let mut out = Vec::with_capacity(w * h);
    for i in 0..w * h {
        let mut rgb = [0.; 3];
        for (pixel, weight) in rows[i..].iter().step_by(w).zip(kernel) {
            rgb[0] += pixel[0] * weight;
            rgb[1] += pixel[1] * weight;
            rgb[2] += pixel[2] * weight;
        }
        let [r, g, b] = rgb.map(|v| v.round() as u8);
        out.push(Rgba8 { r, g, b, a: 255 });
    }
    out
}

#[test]
fn editor_blur_preserves_color_and_filters_both_axes() {
    let mut image = cpui_render::Snapshot { width: 5, height: 5, pixels: vec![0xff0000ff; 25] };
    image.pixels[12] = 0xffff0000;
    let pixels = blur_editor(&image, &[0.25, 0.5, 0.25]);
    assert_eq!(pixels.len(), 9);
    assert_eq!(pixels[4], rscode_theme::Rgba8::rgb(0x4000bf));
    assert_eq!(pixels[0], rscode_theme::Rgba8::rgb(0x1000ef));
    assert_eq!(pixels[1], pixels[3]);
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
