//! Interactive `BreadcrumbPickerOverlay` for folder/file sibling navigation and outline symbol
//! jumping (`ADR-0009` Decision B / `DRS-347`).
//!
//! Zero heap allocations on settled frames: checks a `Cell<bool>` fast path when closed.
//! The picker reads the same indexed snapshot as the Explorer, even for collapsed directories.
//! Source: workbench/browser/parts/editor/breadcrumbsPicker.ts (FileRenderer).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use cpui::{Color, CursorIcon, FontKind, Key, Place, Rect, Style, Ui};
use rscode_syntax::LanguageId;
use rscode_theme::ResolvedFileIcon;

use crate::editor_groups::TabKind;
use crate::group_view::GroupRenderCtx;
use crate::menus::TabContextAction;
use crate::outline_view::tree::nodes_from_syntax;
use crate::vsc_ui::{
    STROKE_THICKNESS, VscHoverTooltip, VscPalette, VscScrollArea, active_codicon_font, active_seti_font,
    codicon_glyph,
};
use crate::{file_icon_for_path, to_cpui_color};

/// Picker mode opened by clicking a breadcrumb segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BreadcrumbPickerMode {
    /// Sibling directory and file browser rooted at `dir_rel`.
    Files {
        /// Workspace-relative directory currently listed.
        dir_rel: PathBuf,
    },
    /// Outline symbol tree for the active editor tab.
    Symbols,
}

/// Single selectable row displayed inside [`BreadcrumbPickerOverlay`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BreadcrumbPickerRow {
    /// Sibling directory row (clicking drills into the directory).
    Directory {
        /// Folder basename.
        name: String,
        /// Workspace-relative path.
        rel_path: PathBuf,
    },
    /// Sibling file row (clicking opens/switches buffer).
    File {
        /// File basename.
        name: String,
        /// Workspace-relative path.
        rel_path: PathBuf,
        /// Detected language ID for Seti icon resolution.
        language: LanguageId,
    },
    /// Outline symbol row (clicking jumps cursor/scroll to `line_1`).
    Symbol {
        /// Symbol display name.
        name: String,
        /// Codicon icon name (e.g. `"symbol-struct"`, `"symbol-function"`).
        kind_codicon: &'static str,
        /// Nesting depth in the symbol tree.
        depth: u16,
        /// 1-based target line number.
        line_1: u32,
        end_line: u32,
    },
}

#[derive(Clone, Debug)]
struct BreadcrumbPickerState {
    group_id: u64,
    tab_id: u64,
    segment_idx: usize,
    anchor: (f32, f32),
    arrow_x: f32,
    pointer: Option<(f32, f32)>,
    mode: BreadcrumbPickerMode,
    rows: Vec<BreadcrumbPickerRow>,
    selected_idx: Option<usize>,
    last_rect: Option<Rect>,
    opened_this_frame: bool,
}

thread_local! {
    static PICKER_OPEN: Cell<bool> = const { Cell::new(false) };
    static PICKER_STATE: RefCell<Option<BreadcrumbPickerState>> = const { RefCell::new(None) };
}

/// Returns `true` if a `BreadcrumbPickerOverlay` is currently open (zero alloc).
#[inline]
#[must_use]
pub fn is_breadcrumb_picker_open() -> bool {
    PICKER_OPEN.with(Cell::get)
}

pub(crate) fn dismiss() -> bool {
    PICKER_STATE.with_borrow_mut(|s| *s = None);
    PICKER_OPEN.replace(false)
}

pub(super) fn selected_segment(group: u64, tab: u64) -> Option<usize> {
    PICKER_STATE.with_borrow(|s| {
        let st = s.as_ref()?;
        (st.group_id == group && st.tab_id == tab).then_some(st.segment_idx)
    })
}

pub(crate) fn symbol_preview(group: u64, tab: u64, view: Option<&crate::TabViewState>) -> Option<(u32, u32)> {
    if let Some(line) = view.and_then(|v| v.preview_line) {
        return Some((line, line));
    }
    PICKER_STATE.with_borrow(|s| {
        let st = s.as_ref()?;
        if st.group_id != group || st.tab_id != tab {
            return None;
        }
        match st.rows.get(st.selected_idx?)? {
            BreadcrumbPickerRow::Symbol { line_1, end_line, .. } => Some((*line_1, *end_line)),
            _ => None,
        }
    })
}

pub(super) fn toggle_for_segment(
    group_id: u64,
    tab_id: u64,
    clicked_idx: usize,
    (item, pointer): (Rect, Option<(f32, f32)>),
    rel_path: &Path,
    symbol_line: Option<u32>,
    ctx: &GroupRenderCtx<'_>,
) {
    let same_open = PICKER_STATE.with(|s| {
        s.borrow()
            .as_ref()
            .is_some_and(|st| st.group_id == group_id && st.tab_id == tab_id && st.segment_idx == clicked_idx)
    });
    if same_open {
        dismiss();
        return;
    }

    let (mode, rows) = if symbol_line.is_some() {
        let rows = collect_symbol_rows(rel_path, ctx);
        (BreadcrumbPickerMode::Symbols, rows)
    } else {
        let dir_rel = segment_dir_rel(rel_path, clicked_idx);
        let rows = collect_sibling_rows(ctx, &dir_rel);
        (BreadcrumbPickerMode::Files { dir_rel }, rows)
    };

    let selected_idx = if let Some(line) = symbol_line {
        // breadcrumbsPicker.ts only focuses an element when the cursor is inside a symbol.
        rows.iter().enumerate().filter_map(|(i, row)| match row {
            BreadcrumbPickerRow::Symbol { line_1, end_line, .. }
                if (*line_1..=*end_line).contains(&line) => Some((end_line - line_1, i)),
            _ => None,
        }).min().map(|(_, i)| i)
    } else {
        let active_name = rel_path.file_name().and_then(|n| n.to_str());
        rows.iter()
            .position(|r| match r {
                BreadcrumbPickerRow::File { name, .. } => Some(name.as_str()) == active_name,
                _ => false,
            })
            .or(Some(0))
    };

    let anchor = (item.x, item.y + item.h);
    PICKER_STATE.with(|s| {
        *s.borrow_mut() = Some(BreadcrumbPickerState {
            group_id,
            tab_id,
            segment_idx: clicked_idx,
            anchor,
            arrow_x: pointer.map_or(item.x + item.w * 0.3, |(x, _)| x),
            pointer,
            mode,
            rows,
            selected_idx,
            last_rect: None,
            opened_this_frame: true,
        });
    });
    PICKER_OPEN.with(|c| c.set(true));
}

/// Renders the active `BreadcrumbPickerOverlay` (if open for `group_id`) and returns any
/// activated [`TabContextAction`] to dispatch through `events.tab_context_action`.
pub(crate) fn render_if_open(
    ui: &mut Ui<'_>,
    group_id: u64,
    tab_id: u64,
    ctx: &GroupRenderCtx<'_>,
) -> Option<TabContextAction> {
    if !is_breadcrumb_picker_open() {
        return None;
    }

    let owner = PICKER_STATE.with_borrow(|s| s.as_ref().map(|st| (st.group_id, st.tab_id)));
    if owner != Some((group_id, tab_id)) {
        if owner.is_some_and(|(group, _)| group == group_id) {
            dismiss();
        }
        return None;
    }

    let mut close = false;
    let mut drill_dir: Option<PathBuf> = None;
    let mut activated_file: Option<PathBuf> = None;
    let mut activated_line: Option<u32> = None;

    PICKER_STATE.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(state) = guard.as_mut() else {
            return;
        };

        if !state.opened_this_frame && ui.input().pressed {
            let inside = ui
                .pointer()
                .is_some_and(|(px, py)| state.last_rect.is_some_and(|r| r.contains(px, py)));
            if !inside {
                close = true;
                return;
            }
        }
        state.opened_this_frame = false;

        if ui.take_key(Key::Escape) {
            close = true;
            return;
        }
        let previous = state.selected_idx;
        if !state.rows.is_empty() {
            if ui.take_key(Key::Down) {
                state.selected_idx = Some(previous.map_or(0, |i| (i + 1) % state.rows.len()));
            }
            if ui.take_key(Key::Up) {
                let n = state.rows.len();
                state.selected_idx = Some((previous.unwrap_or(0) + n - 1) % n);
            }
            if ui.take_key(Key::Enter)
                && let Some(row) = state.selected_idx.and_then(|i| state.rows.get(i))
            {
                match row {
                    BreadcrumbPickerRow::Directory { rel_path, .. } => {
                        drill_dir = Some(rel_path.clone());
                    }
                    BreadcrumbPickerRow::File { rel_path, .. } => {
                        activated_file = Some(rel_path.clone());
                        close = true;
                    }
                    BreadcrumbPickerRow::Symbol { line_1, .. } => {
                        activated_line = Some(*line_1);
                        close = true;
                    }
                }
            }
        }

        let pal = VscPalette::current();
        let (win_w, win_h) = ui.window_size();
        // breadcrumbsControl.ts getAnchor and breadcrumbsPicker.ts _layout.
        let inner_w = (win_w - 8.0).max(0.0);
        let popup_w = (inner_w / 4.17).max(240.0).min(inner_w);
        let x = state.anchor.0.min(inner_w - popup_w).max(0.0);
        const ARROW: f32 = 8.0;
        let arrow_left = (state.arrow_x - x).clamp(0.0, (popup_w - 2.0 * ARROW).max(0.0));
        // contextview.ts getAnchorRect gives a point anchor a 2px height.
        let y = state.anchor.1 + ARROW + 2.0;
        let row_h = 22.0;
        let max_h = (win_h * 0.7).min(300.0).min(win_h - y - 30.0);
        let tree_h = (state.rows.len().max(1) as f32 * row_h).min((max_h - 16.0).max(row_h));
        let popup_h = tree_h + 4.0;
        // breadcrumbsPicker.ts uses a focused workbench tree. Modern themes share
        // list.focusBackground with list.activeSelectionBackground.
        let sel_bg = if pal.modern_ui {
            to_cpui_color(ctx.theme.colors.list_active_selection_bg)
        } else {
            crate::transparent()
        };
        let (_, resp) = ui
            .overlay(Place::At(x, y))
            .w(popup_w + 2.0)
            .h(popup_h)
            .px(1.0)
            .pt(3.0)
            .pb(1.0)
            .bg(pal.editor_widget_bg)
            .border(STROKE_THICKNESS, to_cpui_color(ctx.theme.colors.widget_border))
            .rounded(3.0)
            .shadow(12, 0, pal.widget_shadow.alpha(0.14))
            .children_with_response(|ui| {
                // breadcrumbsPicker.ts uses the bottom triangle of a transparent CSS border.
                for dy in 0..ARROW as i32 {
                    let d = dy as f32;
                    ui.container(Style::row().absolute().left(arrow_left + ARROW - d)
                        .top(d - ARROW).size(2.0 * d + 1.0, 1.0).bg(pal.editor_widget_bg));
                }
                if state.rows.is_empty() {
                    let msg = match state.mode {
                        BreadcrumbPickerMode::Symbols => "No symbols found",
                        BreadcrumbPickerMode::Files { .. } => "No files found",
                    };
                    ui.container(Style::row().w_fill().h(row_h).px(8.0).items_center())
                        .children(|ui| {
                            ui.text(msg).text_size(12.0).text_color(pal.muted_fg);
                        });
                    return;
                }
                VscScrollArea::new().fill().children(ui, |ui| {
                    ui.column().w_fill().children(|ui| {
                        for (idx, row) in state.rows.iter().enumerate() {
                            let is_sel = Some(idx) == state.selected_idx;
                            let fg = to_cpui_color(ctx.theme.colors.foreground);
                            let row_border = if is_sel {
                                to_cpui_color(ctx.theme.colors.list_focus_outline)
                            } else {
                                crate::transparent()
                            };
                            let (_, row_resp) = ui
                                .container(
                                    Style::row()
                                        .w_fill()
                                        .h(row_h)
                                        .pl(8.0)
                                        .pr(6.0)
                                        .gap(6.0)
                                        .rounded(if pal.modern_ui { 4.0 } else { 0.0 })
                                        .border(STROKE_THICKNESS, row_border)
                                        .items_center()
                                        .bg(if is_sel { sel_bg } else { crate::transparent() }),
                                )
                                .hover(|s| if is_sel { s } else { s.bg(pal.hover_bg) })
                                .children_with_response(|ui| {
                                    render_picker_row_content(
                                        ui,
                                        row,
                                        fg,
                                        if is_sel { fg } else { pal.icon_fg },
                                        is_sel,
                                        ctx,
                                    );
                                });
                            match row {
                                BreadcrumbPickerRow::File { rel_path, .. } |
                                BreadcrumbPickerRow::Directory { rel_path, .. } => {
                                    VscHoverTooltip::show_picker_row(ui, &row_resp, crate::tooltip::ResourceLabel {
                                        index: ctx.workspace_index, path: rel_path, diagnostics: ctx.decorations,
                                        is_dir: matches!(row, BreadcrumbPickerRow::Directory { .. }),
                                    });
                                }
                                BreadcrumbPickerRow::Symbol { name, .. } =>
                                    crate::vsc_ui::action::bind(ui, &row_resp, "", name),
                            }
                            if row_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if row_resp.secondary_clicked()
                                || (row_resp.hovered() && state.pointer != ui.pointer()
                                    && matches!(row, BreadcrumbPickerRow::Symbol { .. }))
                            {
                                state.selected_idx = Some(idx);
                            }
                            if row_resp.clicked() {
                                match row {
                                    BreadcrumbPickerRow::Directory { rel_path, .. } => {
                                        drill_dir = Some(rel_path.clone());
                                    }
                                    BreadcrumbPickerRow::File { rel_path, .. } => {
                                        activated_file = Some(rel_path.clone());
                                        close = true;
                                    }
                                    BreadcrumbPickerRow::Symbol { line_1, .. } => {
                                        activated_line = Some(*line_1);
                                        close = true;
                                    }
                                }
                            }
                        }
                    });
                });
            });
        if state.selected_idx != previous {
            ui.request_repaint();
        }
        state.pointer = ui.pointer();
        state.last_rect = Some(resp.rect());
    });

    if let Some(dir_rel) = drill_dir {
        let next_rows = collect_sibling_rows(ctx, &dir_rel);
        PICKER_STATE.with(|s| {
            if let Some(st) = s.borrow_mut().as_mut() {
                st.mode = BreadcrumbPickerMode::Files { dir_rel };
                st.rows = next_rows;
                st.selected_idx = Some(0);
            }
        });
        ui.request_repaint();
    }

    if close {
        dismiss();
        ui.request_repaint();
    }

    if let Some(rel_path) = activated_file {
        return Some(TabContextAction::OpenBreadcrumbFile(rel_path));
    }
    if let Some(line_1) = activated_line {
        return Some(TabContextAction::JumpBreadcrumbLine(line_1));
    }
    None
}

fn render_picker_row_content(
    ui: &mut Ui<'_>,
    row: &BreadcrumbPickerRow,
    fg: Color,
    muted: Color,
    selected: bool,
    ctx: &GroupRenderCtx<'_>,
) {
    let icons = ctx.icons;
    let font_kinds = ctx.font_kinds;
    let codicon_font = active_codicon_font();
    let seti_font = active_seti_font();
    match row {
        BreadcrumbPickerRow::Directory { name, .. } => {
            if let Some(ch) = codicon_glyph("chevron-right")
                && codicon_font != FontKind::Ui
            {
                ui.text(ch).font(codicon_font).text_size(13.0).text_color(muted);
            } else {
                ui.text("▸").text_size(12.0).text_color(muted);
            }
            ui.text(name.as_str()).text_size(13.0).truncate().text_color(fg);
        }
        BreadcrumbPickerRow::File { name, rel_path, language } => {
            match file_icon_for_path(icons, rel_path, *language) {
                ResolvedFileIcon::FontGlyph {
                    font_family,
                    codepoint,
                    color,
                } if font_family.eq_ignore_ascii_case("seti") && seti_font != FontKind::Ui => {
                    ui.text(codepoint)
                        .font(seti_font)
                        .text_size(14.0)
                        .text_color(to_cpui_color(color));
                }
                _ => {
                    crate::render_codicon(ui, icons, font_kinds, "file", "", 13.0, muted);
                }
            }
            let badge = ctx.workspace_index.and_then(|ix|
                crate::explorer::tree::git_status_badge(ix.git_status_for(rel_path), ctx.theme));
            let color = if selected { fg } else { badge.map_or(fg, |(_, color)| color) };
            ui.container(Style::row().fill().items_center()).children(|ui| {
                ui.text(name.as_str()).text_size(13.0).truncate().text_color(color);
            });
            if let Some((letter, _)) = badge {
                ui.text(letter).text_size(11).font_medium().text_color(color);
            }
        }
        BreadcrumbPickerRow::Symbol {
            name,
            kind_codicon,
            depth,
            ..
        } => {
            if *depth > 0 {
                ui.container(Style::row().w(f32::from(*depth) * 10.0).h(1.0))
                    .children(|_| {});
            }
            crate::render_codicon(ui, icons, font_kinds, "chevron-right", "›", 16.0, muted);
            // list.css: focused tree rows inherit the foreground for symbol icons.
            let sym_color = if selected { fg } else { to_cpui_color(ctx.theme.colors.symbol_icon_fg(kind_codicon)) };
            crate::render_codicon(ui, icons, font_kinds, kind_codicon, "", 16.0, sym_color);
            ui.container(Style::row().w_fill().items_center()).children(|ui| {
                ui.text(name.as_str()).text_size(13.0).truncate().text_color(fg);
            });
        }
    }
}

fn segment_dir_rel(rel_path: &Path, clicked_idx: usize) -> PathBuf {
    let comps: Vec<_> = rel_path.components().collect();
    if comps.is_empty() {
        return PathBuf::new();
    }
    let last_idx = comps.len() - 1;
    let take_n = if clicked_idx >= last_idx {
        // Clicked the file segment -> show its parent directory siblings.
        last_idx
    } else {
        // Clicked a folder segment -> show that folder's contents.
        clicked_idx + 1
    };
    let mut out = PathBuf::new();
    for c in comps.into_iter().take(take_n) {
        out.push(c.as_os_str());
    }
    out
}

fn collect_sibling_rows(ctx: &GroupRenderCtx<'_>, dir_rel: &Path) -> Vec<BreadcrumbPickerRow> {
    let mut dirs: Vec<BreadcrumbPickerRow> = Vec::new();
    let mut files: Vec<BreadcrumbPickerRow> = Vec::new();

    if let Some(index) = ctx.workspace_index {
        for (name, path, is_dir) in index.children(dir_rel) {
            if name.starts_with('.') { continue; }
            let name = name.to_owned();
            let rel_path = path.to_path_buf();
            if is_dir {
                dirs.push(BreadcrumbPickerRow::Directory { name, rel_path });
            } else {
                let language = LanguageId::from_path(&rel_path);
                files.push(BreadcrumbPickerRow::File { name, rel_path, language });
            }
        }
    } else {
        // Seeded/in-memory fallback when no workspace root directory is attached.
        let mut seen_dirs = std::collections::BTreeSet::new();
        for p in ctx.path_to_buffer.keys() {
            let Ok(rest) = p.strip_prefix(dir_rel) else {
                continue;
            };
            let mut it = rest.components();
            let Some(first) = it.next() else {
                continue;
            };
            let name = first.as_os_str().to_string_lossy().into_owned();
            if it.next().is_some() {
                if seen_dirs.insert(name.clone()) {
                    dirs.push(BreadcrumbPickerRow::Directory {
                        rel_path: dir_rel.join(&name),
                        name,
                    });
                }
            } else {
                files.push(BreadcrumbPickerRow::File {
                    language: LanguageId::from_path(p),
                    rel_path: p.clone(),
                    name,
                });
            }
        }
    }

    dirs.sort_by_key(|a| row_name(a).to_ascii_lowercase());
    files.sort_by_key(|a| row_name(a).to_ascii_lowercase());
    dirs.extend(files);
    dirs
}

fn row_name(row: &BreadcrumbPickerRow) -> &str {
    match row {
        BreadcrumbPickerRow::Directory { name, .. }
        | BreadcrumbPickerRow::File { name, .. }
        | BreadcrumbPickerRow::Symbol { name, .. } => name.as_str(),
    }
}

fn collect_symbol_rows(rel_path: &Path, ctx: &GroupRenderCtx<'_>) -> Vec<BreadcrumbPickerRow> {
    let mut rows = Vec::new();
    let Some(&buf_id) = ctx.path_to_buffer.get(rel_path) else {
        return rows;
    };
    let Some(entry) = ctx.buffers.get(&buf_id) else {
        return rows;
    };
    let nodes = nodes_from_syntax(&entry.syntax.symbols);
    fn push_nodes(
        nodes: &[crate::outline_view::tree::OutlineNode],
        depth: u16,
        out: &mut Vec<BreadcrumbPickerRow>,
    ) {
        for n in nodes {
            out.push(BreadcrumbPickerRow::Symbol {
                name: n.name.clone(),
                kind_codicon: n.kind_codicon,
                depth,
                line_1: n.start_line,
                end_line: n.end_line,
            });
            if !n.children.is_empty() {
                push_nodes(&n.children, depth + 1, out);
            }
        }
    }
    push_nodes(&nodes, 0, &mut rows);
    rows
}

/// Helper distinguishing whether a clicked breadcrumb index is a symbol segment.
#[inline]
#[must_use]
pub(super) fn is_symbol_segment_idx(
    tab_kind: TabKind,
    total_len: usize,
    path_seg_count: usize,
    idx: usize,
) -> bool {
    tab_kind == TabKind::Text && idx + 1 == total_len && total_len > path_seg_count && path_seg_count > 0
}
