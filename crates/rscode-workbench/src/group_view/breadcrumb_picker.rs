//! Interactive `BreadcrumbPickerOverlay` for folder/file sibling navigation and outline symbol
//! jumping (`ADR-0009` Decision B / `DRS-347`).
//!
//! Zero heap allocations on settled frames: checks a `Cell<bool>` fast path when closed.
//! Disk directory listing runs only once when the picker opens (never during steady frames).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use cpui::{Color, CursorIcon, FontKind, Key, Place, Rect, Style, Ui};
use rscode_syntax::LanguageId;
use rscode_theme::{ResolvedFileIcon, VsCodeIconTheme};

use crate::editor_groups::TabKind;
use crate::group_view::GroupRenderCtx;
use crate::menus::TabContextAction;
use crate::outline_view::tree::nodes_from_syntax;
use crate::vsc_ui::{
    STROKE_THICKNESS, VscPalette, VscScrollArea, active_codicon_font, active_seti_font,
    codicon_glyph,
};
use crate::{WorkbenchFontKinds, file_icon_for_path, to_cpui_color};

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
    },
}

/// Result action queued when a user activates a picker row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingBreadcrumbAction {
    /// Open or switch to a file selected in the sibling browser.
    OpenFile {
        /// Target editor group ID.
        group_id: u64,
        /// Target workspace-relative path.
        rel_path: PathBuf,
    },
    /// Jump cursor/scroll to a symbol's 1-based line in the active tab.
    JumpToLine {
        /// Target editor group ID.
        group_id: u64,
        /// Target active tab index.
        tab_idx: usize,
        /// 1-based target line number.
        line_1: u32,
    },
}

#[derive(Clone, Debug)]
struct BreadcrumbPickerState {
    group_id: u64,
    tab_id: u64,
    segment_idx: usize,
    anchor: (f32, f32),
    mode: BreadcrumbPickerMode,
    rows: Vec<BreadcrumbPickerRow>,
    selected_idx: usize,
    last_rect: Option<Rect>,
    opened_this_frame: bool,
}

thread_local! {
    static PICKER_OPEN: Cell<bool> = const { Cell::new(false) };
    static PICKER_STATE: RefCell<Option<BreadcrumbPickerState>> = const { RefCell::new(None) };
    static PENDING_ACTION: RefCell<Option<PendingBreadcrumbAction>> = const { RefCell::new(None) };
}

/// Returns `true` if a `BreadcrumbPickerOverlay` is currently open (zero alloc).
#[inline]
#[must_use]
pub fn is_breadcrumb_picker_open() -> bool {
    PICKER_OPEN.with(Cell::get)
}

/// Handles a click on breadcrumb segment `clicked_idx` inside `group_id`/`tab_id`.
/// Toggles closed if the same segment is already open.
pub(super) fn toggle_for_segment(
    group_id: u64,
    tab_id: u64,
    clicked_idx: usize,
    bar_rect: Rect,
    rel_path: &Path,
    is_symbol_segment: bool,
    ctx: &GroupRenderCtx<'_>,
) {
    let same_open = PICKER_STATE.with(|s| {
        s.borrow()
            .as_ref()
            .is_some_and(|st| st.group_id == group_id && st.tab_id == tab_id && st.segment_idx == clicked_idx)
    });
    if same_open {
        PICKER_OPEN.with(|c| c.set(false));
        PICKER_STATE.with(|s| *s.borrow_mut() = None);
        return;
    }

    let (mode, rows) = if is_symbol_segment {
        let rows = collect_symbol_rows(rel_path, ctx);
        (BreadcrumbPickerMode::Symbols, rows)
    } else {
        let dir_rel = segment_dir_rel(rel_path, clicked_idx);
        let rows = collect_sibling_rows(ctx, &dir_rel);
        (BreadcrumbPickerMode::Files { dir_rel }, rows)
    };

    let selected_idx = if is_symbol_segment {
        0
    } else {
        let active_name = rel_path.file_name().and_then(|n| n.to_str());
        rows.iter()
            .position(|r| match r {
                BreadcrumbPickerRow::File { name, .. } => Some(name.as_str()) == active_name,
                _ => false,
            })
            .unwrap_or(0)
    };

    let anchor = (bar_rect.x + 8.0 + (clicked_idx as f32) * 59.0, bar_rect.y + bar_rect.h);
    PICKER_STATE.with(|s| {
        *s.borrow_mut() = Some(BreadcrumbPickerState {
            group_id,
            tab_id,
            segment_idx: clicked_idx,
            anchor,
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
pub(super) fn render_if_open(
    ui: &mut Ui<'_>,
    group_id: u64,
    active_tab_idx: usize,
    ctx: &GroupRenderCtx<'_>,
) -> Option<TabContextAction> {
    if !is_breadcrumb_picker_open() {
        return None;
    }

    let belongs_here =
        PICKER_STATE.with(|s| s.borrow().as_ref().is_some_and(|st| st.group_id == group_id));
    if !belongs_here {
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
        if !state.rows.is_empty() {
            if ui.take_key(Key::Down) {
                state.selected_idx = (state.selected_idx + 1) % state.rows.len();
            }
            if ui.take_key(Key::Up) {
                state.selected_idx =
                    (state.selected_idx + state.rows.len() - 1) % state.rows.len();
            }
            if ui.take_key(Key::Enter)
                && let Some(row) = state.rows.get(state.selected_idx)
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
        // Live Electron `1.151.1` (`breadcrumbsControl.css` / `02_06` DOM probe): `305px` wide,
        // `22px` rows, `70px` outer height for 3 symbols (`1px` border * 2 + `1px` top/bot pad + `3*22`),
        // `0px` corner radius, `#3D3E3F` focused row with `1px` `focusBorder` outline.
        let popup_w = 305.0_f32;
        let row_h = 22.0_f32;
        let max_vis = 14_usize;
        let visible_count = state.rows.len().clamp(1, max_vis);
        let popup_h = (visible_count as f32 * row_h) + 4.0;
        let x = state.anchor.0.clamp(4.0, (win_w - popup_w - 4.0).max(4.0));
        let y = (state.anchor.1 + 10.0).clamp(4.0, (win_h - popup_h - 4.0).max(4.0));
        let sel_bg = if pal.modern_ui {
            if pal.is_dark {
                Color::hex(0x3D3E3F)
            } else {
                Color::hex(0xE6E6E9)
            }
        } else {
            pal.menu_sel_bg
        };

        let (_, resp) = ui
            .overlay(Place::At(x, y))
            .w(popup_w)
            .h(popup_h)
            .py(1.0)
            .bg(pal.menu_bg)
            .border(STROKE_THICKNESS, pal.menu_border)
            .rounded(0.0)
            .shadow(12, 0, Color::hex(0x000000).alpha(0.14))
            .children_with_response(|ui| {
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
                            let is_sel = idx == state.selected_idx;
                            let fg = if is_sel { pal.menu_sel_fg } else { pal.menu_fg };
                            let row_border = if is_sel {
                                pal.focus_border
                            } else {
                                crate::transparent()
                            };
                            let (_, row_resp) = ui
                                .container(
                                    Style::row()
                                        .w_fill()
                                        .h(row_h)
                                        .px(6.0)
                                        .gap(5.0)
                                        .rounded(if pal.modern_ui { 4.0 } else { 0.0 })
                                        .border(STROKE_THICKNESS, row_border)
                                        .items_center()
                                        .bg(if is_sel { sel_bg } else { crate::transparent() }),
                                )
                                .hover(|s| s.bg(sel_bg))
                                .children_with_response(|ui| {
                                    render_picker_row_content(
                                        ui,
                                        row,
                                        fg,
                                        pal.muted_fg,
                                        ctx.icons,
                                        ctx.font_kinds,
                                    );
                                });
                            if row_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                                state.selected_idx = idx;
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
        state.last_rect = Some(resp.rect());
    });

    if let Some(dir_rel) = drill_dir {
        let next_rows = collect_sibling_rows(ctx, &dir_rel);
        PICKER_STATE.with(|s| {
            if let Some(st) = s.borrow_mut().as_mut() {
                st.mode = BreadcrumbPickerMode::Files { dir_rel };
                st.rows = next_rows;
                st.selected_idx = 0;
            }
        });
        ui.request_repaint();
    }

    if close {
        PICKER_OPEN.with(|c| c.set(false));
        PICKER_STATE.with(|s| *s.borrow_mut() = None);
        ui.request_repaint();
    }

    if let Some(rel_path) = activated_file {
        PENDING_ACTION.with(|a| {
            *a.borrow_mut() = Some(PendingBreadcrumbAction::OpenFile {
                group_id,
                rel_path: rel_path.clone(),
            });
        });
        return Some(TabContextAction::OpenBreadcrumbFile(rel_path));
    }
    if let Some(line_1) = activated_line {
        PENDING_ACTION.with(|a| {
            *a.borrow_mut() = Some(PendingBreadcrumbAction::JumpToLine {
                group_id,
                tab_idx: active_tab_idx,
                line_1,
            });
        });
        return Some(TabContextAction::JumpBreadcrumbLine(line_1));
    }
    None
}

fn render_picker_row_content(
    ui: &mut Ui<'_>,
    row: &BreadcrumbPickerRow,
    fg: Color,
    muted: Color,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) {
    let codicon_font = active_codicon_font();
    let seti_font = active_seti_font();
    let is_dark = VscPalette::current().is_dark;
    match row {
        BreadcrumbPickerRow::Directory { name, .. } => {
            if let Some(ch) = codicon_glyph("folder")
                && codicon_font != FontKind::Ui
            {
                ui.text(ch).font(codicon_font).text_size(13.0).text_color(muted);
            } else {
                ui.text("▸").text_size(12.0).text_color(muted);
            }
            ui.text(name.as_str()).text_size(12.0).truncate().text_color(fg);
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
            ui.text(name.as_str()).text_size(12.0).truncate().text_color(fg);
        }
        BreadcrumbPickerRow::Symbol {
            name,
            kind_codicon,
            depth,
            line_1: _,
        } => {
            if *depth > 0 {
                ui.container(Style::row().w(f32::from(*depth) * 10.0).h(1.0))
                    .children(|_| {});
            }
            crate::render_codicon(ui, icons, font_kinds, "chevron-right", "›", 12.0, muted);
            let sym_color = symbol_icon_color(kind_codicon, is_dark, muted);
            crate::render_codicon(ui, icons, font_kinds, kind_codicon, "", 13.0, sym_color);
            ui.container(Style::row().w_fill().items_center()).children(|ui| {
                ui.text(name.as_str()).text_size(12.0).truncate().text_color(fg);
            });
        }
    }
}

/// Colors from `$VSCODE_SRC/src/vs/editor/contrib/symbolIcons/browser/symbolIcons.ts`.
fn symbol_icon_color(kind_codicon: &str, is_dark: bool, fallback: Color) -> Color {
    match kind_codicon {
        "symbol-interface" | "symbol-field" | "symbol-variable" | "symbol-enum-member" => {
            Color::hex(if is_dark { 0x75BEFF } else { 0x007ACC })
        }
        "symbol-method" | "symbol-function" | "symbol-constructor" => {
            Color::hex(if is_dark { 0xB180D7 } else { 0x652D90 })
        }
        "symbol-class" | "symbol-enum" | "symbol-event" => {
            Color::hex(if is_dark { 0xEE9D28 } else { 0xD67E00 })
        }
        _ => fallback,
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

    if let Some(root) = ctx.workspace_root {
        let abs = root.join(dir_rel);
        if let Ok(entries) = std::fs::read_dir(&abs) {
            for ent in entries.flatten().take(256) {
                let Ok(ft) = ent.file_type() else {
                    continue;
                };
                let name = ent.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let child_rel = if dir_rel.as_os_str().is_empty() {
                    PathBuf::from(&name)
                } else {
                    dir_rel.join(&name)
                };
                if ft.is_dir() {
                    dirs.push(BreadcrumbPickerRow::Directory {
                        name,
                        rel_path: child_rel,
                    });
                } else {
                    let language = LanguageId::from_path(&child_rel);
                    files.push(BreadcrumbPickerRow::File {
                        name,
                        rel_path: child_rel,
                        language,
                    });
                }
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
