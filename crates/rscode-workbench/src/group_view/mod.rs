//! Editor group split tree rendering decomposed into focused submodules
//! (`ADR-0005` Decision B, `DRS-323`).

mod content;
pub(crate) use content::{breadcrumb_picker, render_breadcrumbs};
pub(crate) use content::breadcrumb_picker::symbol_preview;
mod reorder;
mod tab_actions;
mod tab_geometry;
mod tabs;
mod watermark;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cpui::{Bitmap, Rect, Style, Ui};
use rscode_core::BufferId;
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{CommandId, KeychordMachine, WhenContext};

use crate::diff_editor::{DiffHeaderAction, DiffTabState};
use crate::editor_groups::{EditorGroup, EditorGroupNode, SplitAxis};
use crate::extensions::{ExtensionsAction, ExtensionsState, detail as ext_detail};
pub use crate::group_modal::{DirtyGroupCloseAction, PendingGroupClose};
use crate::keybindings_editor::{KeybindingsEditorAction, KeybindingsEditorState};
use crate::menus::TabContextAction;
use crate::preview::PreviewState;
use crate::sash::{self, SashAxis, SashDragState, SashId, SashStyle};
use crate::settings_editor::{SettingsEditorAction, SettingsEditorState};
use crate::shell_metrics::ShellMetrics;
use crate::{ConflictBannerAction, TabViewState, WorkbenchFontKinds, to_cpui_color};

thread_local! {
    static SPLIT_SASH_STATE: RefCell<SashDragState> = RefCell::new(SashDragState::default());
}

/// Per-frame interaction events collected while rendering the editor group tree.
pub(crate) struct GroupEvents {
    pub(crate) diff_breakpoint: Option<(u64, u32)>,
    pub(crate) terminal_responses: Vec<(u64, u64, cpui::Response)>,
    pub(crate) focus_group: Option<u64>,
    pub(crate) tab_drop: Option<reorder::TabDrop>,
    pub(crate) file_drop_group: Option<u64>,
    pub(crate) select_tab: Option<(u64, usize)>,
    pub(crate) pin_tab: Option<(u64, usize)>,
    pub(crate) close_tab: Option<(u64, usize)>,
    pub(crate) split_group: Option<u64>,
    pub(crate) close_group: Option<u64>,
    pub(crate) toggle_more_menu: Option<u64>,
    pub(crate) more_menu_command: Option<(u64, CommandId)>,
    pub(crate) tab_context_action: Option<(u64, usize, TabContextAction)>,
    pub(crate) settings_editor_action: SettingsEditorAction,
    pub(crate) keybindings_editor_action: KeybindingsEditorAction,
    pub(crate) extension_detail_action: ExtensionsAction,
    pub(crate) hovered_tab: Option<u64>,
}

impl GroupEvents {
    pub(crate) fn new() -> Self {
        Self {
            terminal_responses: Vec::new(),
            focus_group: None,
            tab_drop: None,
            file_drop_group: None,
            select_tab: None,
            pin_tab: None,
            close_tab: None,
            split_group: None,
            close_group: None,
            toggle_more_menu: None,
            more_menu_command: None,
            tab_context_action: None,
            settings_editor_action: SettingsEditorAction::None,
            keybindings_editor_action: KeybindingsEditorAction::None,
            extension_detail_action: ExtensionsAction::None,
            hovered_tab: None,
            diff_breakpoint: None,
        }
    }
}

/// Immutable per-frame context passed through `render_group_node` recursion.
pub(crate) struct GroupRenderCtx<'a> {
    pub(crate) terminal: crate::terminal_panel::editor_canvas::EditorTerminals<'a>,
    pub(crate) active_group_id: u64,
    pub(crate) leaf_count: usize,
    pub(crate) show_tips: bool,
    pub(crate) enable_preview: bool,
    pub(crate) theme: &'a ThemePackage,
    pub(crate) nls: &'a rscode_workspace::nls::NlsCatalog,
    pub(crate) icons: &'a VsCodeIconTheme,
    pub(crate) icon_bitmaps: &'a HashMap<u32, Bitmap>,
    pub(crate) font_kinds: WorkbenchFontKinds,
    pub(crate) buffers: &'a HashMap<BufferId, crate::BufferEntry>,
    pub(crate) path_to_buffer: &'a HashMap<PathBuf, BufferId>,
    pub(crate) tab_views: &'a HashMap<u64, TabViewState>,
    pub(crate) diff_tabs: &'a HashMap<u64, DiffTabState>,
    pub(crate) empty_folds: &'a BTreeSet<u32>,
    pub(crate) diagnostics_revision: u64,
    pub(crate) decorations: Option<&'a crate::DiagnosticsStore>,
    pub(crate) inlay_hints_revision: u64,
    pub(crate) debug: &'a crate::debug::DebugState,
    pub(crate) settings_revision: u64,
    pub(crate) paint_snapshots: &'a HashMap<u32, crate::EditorPaintSnapshot>,
    pub(crate) lang_settings: &'a HashMap<rscode_syntax::LanguageId, crate::EffectiveEditorSettings>,
    pub(crate) default_settings: &'a crate::EffectiveEditorSettings,
    pub(crate) glass_opacity: Option<f32>,
    pub(crate) tab_hover_delay: std::time::Duration,
    pub(crate) workspace_root: Option<&'a Path>,
    pub(crate) workspace_index: Option<&'a crate::WorkspaceIndex>,
    pub(crate) find_matches: Option<Arc<Vec<Range<usize>>>>,
    pub(crate) find_zone_height: f32,
    pub(crate) active_find_match: usize,
    pub(crate) focus_editor_pending: bool,
    pub(crate) editor_focused: bool,
    pub(crate) focus_diff_pending: bool,
    pub(crate) diff_focused: bool,
    pub(crate) blink_visible: bool,
    pub(crate) group_more_menu_open: Option<u64>,
    pub(crate) win_size: (f32, f32),
    pub(crate) keymap: &'a KeychordMachine,
    pub(crate) when_ctx: WhenContext,
    pub(crate) extensions: Option<&'a ExtensionsState>,
    pub(crate) commands: &'a rscode_workspace::CommandRegistry,
    pub(crate) shell_metrics: ShellMetrics,
    pub(crate) hovered_tab: Option<u64>,
}

// Perpendicular branches share the same extent along this axis.
fn minimum_extent(node: &EditorGroupNode, axis: SplitAxis) -> f32 {
    match node {
        EditorGroupNode::Leaf(_) => match axis {
            SplitAxis::Horizontal => 80.,
            SplitAxis::Vertical => 60.,
        },
        EditorGroupNode::Split { axis: direction, first, second, .. } => {
            let a = minimum_extent(first, axis);
            let b = minimum_extent(second, axis);
            if *direction == axis { a + 1. + b } else { a.max(b) }
        }
    }
}

fn split_bounds(total: f32, a: f32, b: f32) -> (f32, f32, f32) {
    let usable = (total.floor() - 1.).max(0.);
    let min = (a * (usable / (a + b)).min(1.)).floor();
    (usable, min, (usable - b).max(min))
}

/// Recursively renders the binary split tree of editor groups using pure-CPU `WorkbenchSash`
/// dividers (zero bare `ui.resizable`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_group_node(
    ui: &mut Ui<'_>,
    node: &mut EditorGroupNode,
    ctx: &GroupRenderCtx<'_>,
    preview: &mut PreviewState,
    settings_editor: &mut SettingsEditorState,
    keybindings_editor: &mut KeybindingsEditorState,
    ext_detail_tabs: &mut HashMap<u64, ext_detail::ExtensionDetailState>,
    ext_empty_images: &HashMap<PathBuf, crate::preview::markdown::PreviewImageEntry>,
    avail_w: f32,
    avail_h: f32,
    events: &mut GroupEvents,
    canvas_responses: &mut Vec<(u64, u64, cpui::Response)>,
    diff_canvas_responses: &mut Vec<(u64, u64, u64, cpui::Response)>,
    diff_header_actions: &mut Vec<(u64, DiffHeaderAction)>,
    conflict_banner_actions: &mut Vec<(BufferId, ConflictBannerAction)>,
    group_close_rects: &mut Vec<(u64, Rect)>,
    group_more_rects: &mut Vec<(u64, Rect)>,
) {
    match node {
        EditorGroupNode::Leaf(group) => render_leaf_group(
            ui, group, ctx, preview, settings_editor, keybindings_editor,
            ext_detail_tabs, ext_empty_images, events, canvas_responses,
            diff_canvas_responses, diff_header_actions, conflict_banner_actions,
            group_close_rects, group_more_rects,
        ),
        EditorGroupNode::Split { axis, ratio, first, second } => {
            // Each boundary precedes a unique leaf, including nested splits on the left.
            let split_id = second.first_leaf_id();
            let total = match axis {
                SplitAxis::Horizontal => avail_w,
                SplitAxis::Vertical => avail_h,
            };
            let (usable, min_px, max_px) = split_bounds(
                total, minimum_extent(first, *axis), minimum_extent(second, *axis),
            );
            if usable == 0. {
                return;
            }
            // Floating cards overlay their border on the adjacent client rather
            // than inserting a spacer between groups.
            let seam_gap = if ctx.shell_metrics.is_floating_cards() { 0. } else { 1. };
            let mut first_px = (*ratio * usable).clamp(min_px, max_px);
            if ctx.shell_metrics.is_floating_cards() {
                first_px = first_px.floor();
            }
            let second_px = (total - seam_gap - first_px).max(0.0);
            let sash_axis = match axis {
                SplitAxis::Horizontal => SashAxis::Vertical,
                SplitAxis::Vertical => SashAxis::Horizontal,
            };
            let sash_style = SashStyle {
                spacing: seam_gap,
                grip_color: to_cpui_color(ctx.theme.colors.sash_grip_fg),
                accent_color: to_cpui_color(ctx.theme.colors.focus_border),
                border_color: to_cpui_color(ctx.theme.colors.tab_border),
            };
            let (fw, fh, sx, sy, sw, sh) = match axis {
                SplitAxis::Horizontal => (first_px, avail_h, first_px + seam_gap, 0.0, second_px, avail_h),
                SplitAxis::Vertical => (avail_w, first_px, 0.0, first_px + seam_gap, avail_w, second_px),
            };

            ui.container(Style::stack().fill()).children(|ui| {
                ui.container(Style::column().absolute().left(0.0).top(0.0).w(fw).h(fh))
                    .children(|ui| {
                        render_group_node(
                            ui, first, ctx, preview, settings_editor, keybindings_editor,
                            ext_detail_tabs, ext_empty_images, fw, fh, events,
                            canvas_responses, diff_canvas_responses, diff_header_actions,
                            conflict_banner_actions, group_close_rects, group_more_rects,
                        );
                    });
                ui.container(Style::column().absolute().left(sx).top(sy).w(sw).h(sh))
                    .children(|ui| {
                        render_group_node(
                            ui, second, ctx, preview, settings_editor, keybindings_editor,
                            ext_detail_tabs, ext_empty_images, sw, sh, events,
                            canvas_responses, diff_canvas_responses, diff_header_actions,
                            conflict_banner_actions, group_close_rects, group_more_rects,
                        );
                    });
                SPLIT_SASH_STATE.with(|cell| {
                    let mut drag = cell.borrow_mut();
                    let outcome = sash::render_sash_overlay(
                        ui,
                        SashId::EditorSplit(split_id),
                        sash_axis,
                        first_px,
                        &mut first_px,
                        usable * 0.5,
                        min_px,
                        max_px,
                        false,
                        &mut drag,
                        sash_style,
                    );
                    if outcome != sash::SashOutcome::None {
                        *ratio = first_px / usable;
                    }
                });
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_leaf_group(
    ui: &mut Ui<'_>,
    group: &EditorGroup,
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
    group_close_rects: &mut Vec<(u64, Rect)>,
    group_more_rects: &mut Vec<(u64, Rect)>,
) {
    let editor_bg = to_cpui_color(ctx.theme.colors.editor_bg);
    let is_group_active = group.id == ctx.active_group_id;

    ui.key(group.id, |ui| {
        let (_, group_resp) = ui
            .container(Style::column().fill().bg(editor_bg).overflow_hidden())
            .children_with_response(|ui| {
                // editorgroupview.css:256–279. Empty split groups still need their group actions.
                if group.tabs.is_empty() && ctx.leaf_count == 1 {
                    if ctx.workspace_root.is_some() {
                        watermark::render(ui, group.id, ctx, events);
                        return;
                    }
                } else {
                    tabs::render_group_tab_bar(
                        ui,
                        group,
                        is_group_active,
                        settings_editor.scope_tab,
                        ctx,
                        events,
                        group_close_rects,
                        group_more_rects,
                    );
                    if let Some(crate::TabKind::Terminal { session_id }) = group.active_tab_ref().map(|tab| tab.kind) {
                        ctx.terminal.render(ui, group.id, session_id, ctx, &mut events.terminal_responses);
                        return;
                    }
                    content::render_breadcrumbs(ui, group, ctx);
                }
                content::render_group_body(
                    ui,
                    group,
                    is_group_active,
                    ctx,
                    preview,
                    settings_editor,
                    keybindings_editor,
                    ext_detail_tabs,
                    ext_empty_images,
                    events,
                    canvas_responses,
                    diff_canvas_responses,
                    diff_header_actions,
                    conflict_banner_actions,
                );
            });

        if group_resp.clicked() {
            events.focus_group = Some(group.id);
        }
        if ui.dropped_files().len() == 1
            && !ui.is_dragging()
            && ui.pointer().is_some_and(|(x, y)| group_resp.rect().contains(x, y))
        {
            events.file_drop_group = Some(group.id);
        }
    });
}

#[test]
fn nested_splits_share_perpendicular_space_and_fit_narrow_hosts() {
    use crate::editor_groups::EditorGroups;
    let mut groups = EditorGroups::new(Vec::new());
    groups.split_active(SplitAxis::Vertical);
    assert_eq!(minimum_extent(&groups.root, SplitAxis::Horizontal), 80.);
    assert_eq!(minimum_extent(&groups.root, SplitAxis::Vertical), 121.);
    for width in 1..200 {
        let (usable, min, max) = split_bounds(width as f32, 80., 80.);
        assert!(0. <= min && min <= max && max <= usable);
        assert_eq!(usable + 1., width as f32);
    }
}
