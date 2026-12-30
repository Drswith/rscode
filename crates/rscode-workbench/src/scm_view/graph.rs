//! Pure-CPU Source Control `Graph` history pane with deterministic multi-lane swimlanes,
//! `HEAD` bullseye rings, right-aligned branch/tag capsules, and click-to-inspect commit files.
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/workbench/contrib/scm/browser/scmHistory.ts`
//! - `src/vs/workbench/contrib/scm/browser/media/scm.css`
//!
//! Zero heap allocations on settled frames (all topology and labels are precomputed off-thread
//! by `rscode_workspace::GitScmWorker`).

use cpui::{Color, CursorIcon, Painter, Rect, Style, Ui};
use rscode_theme::{ThemePackage, VsCodeIconTheme};
use rscode_workspace::{
    GitCommitDetails, GitHistoryCommit, GitHistoryRef, GitHistorySnapshot, GitRefKind,
    SwimlaneHalf, SwimlaneSegmentKind,
};

use super::{ScmAction, ScmViewState};
use crate::explorer::row::{RowInteraction, row_menu};
use crate::menus::MenuId;
use crate::explorer::row::RowViewport;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color, transparent};

/// Row height matching `scmHistory.ts` `SWIMLANE_HEIGHT`.
pub(super) const SWIMLANE_HEIGHT: f32 = crate::explorer::row::ROW_HEIGHT;
/// Column spacing matching `scmHistory.ts` `SWIMLANE_WIDTH`.
pub(super) const SWIMLANE_WIDTH: f32 = 11.0;
const CIRCLE_RADIUS: f32 = 4.0;
const CIRCLE_STROKE_WIDTH: f32 = 2.0;

/// Upstream `scmHistory.ts` `colorRegistry` palette (`foreground1..5`, ref, remote, tag).
fn swimlane_color(color_idx: u8, theme: &ThemePackage) -> Color {
    match color_idx {
        0 => Color::hex(0xFFB000), // scmGraph.foreground1
        1 => Color::hex(0xDC267F), // scmGraph.foreground2
        2 => Color::hex(0x994F00), // scmGraph.foreground3
        3 => Color::hex(0x40B0A6), // scmGraph.foreground4
        4 => Color::hex(0xB66DFF), // scmGraph.foreground5
        5 => {
            if theme.is_dark {
                Color::hex(0x3794FF) // historyItemRefColor (chartsBlue)
            } else {
                Color::hex(0x1A85FF)
            }
        }
        6 => {
            if theme.is_dark {
                Color::hex(0xB180D7) // historyItemRemoteRefColor (chartsPurple)
            } else {
                Color::hex(0x652D90)
            }
        }
        _ => Color::hex(0xEA5C00), // historyItemBaseRefColor
    }
}

/// Recorded SCM Graph header and body geometry for deterministic M25 tests.
#[doc(hidden)]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScmGraphGeom {
    pub header_rect: Option<Rect>,
    pub chevron_rect: Option<Rect>,
    pub auto_rect: Option<Rect>,
    pub toolbar_buttons: Vec<(String, Rect)>,
    pub commit_row_count: usize,
    pub commit_rows: Vec<Rect>,
    pub detail_rows: Vec<Rect>,
    pub head_bullseye_count: usize,
    pub segment_count: usize,
    pub dot_count: usize,
    pub ref_badges: Vec<String>,
    pub details_file_count: usize,
}

std::thread_local! {
    static SCM_GRAPH_GEOM_CAPTURE: std::cell::RefCell<Option<ScmGraphGeom>> =
        const { std::cell::RefCell::new(None) };
}

/// Enables deterministic SCM Graph geometry capture on the current thread.
#[doc(hidden)]
pub fn begin_scm_graph_geom_capture() {
    SCM_GRAPH_GEOM_CAPTURE.with(|c| {
        *c.borrow_mut() = Some(ScmGraphGeom::default());
    });
}

/// Stops SCM Graph geometry capture and returns the captured snapshot.
#[doc(hidden)]
pub fn take_scm_graph_geom_capture() -> ScmGraphGeom {
    SCM_GRAPH_GEOM_CAPTURE.with(|c| c.borrow_mut().take().unwrap_or_default())
}

#[inline]
pub(super) fn record_graph_header(header_rect: Rect) {
    capture_graph(|g| g.header_rect = Some(header_rect));
}

#[inline]
pub(super) fn record_graph_chevron(rect: Rect) {
    capture_graph(|g| g.chevron_rect = Some(rect));
}

#[inline]
pub(super) fn record_graph_auto(rect: Rect) {
    capture_graph(|g| g.auto_rect = Some(rect));
}

#[inline]
pub(super) fn record_graph_toolbar_button(name: &str, rect: Rect) {
    capture_graph(|g| g.toolbar_buttons.push((name.to_owned(), rect)));
}

#[inline]
fn capture_graph(record: impl FnOnce(&mut ScmGraphGeom)) {
    SCM_GRAPH_GEOM_CAPTURE.with(|c| {
        if let Some(geom) = c.borrow_mut().as_mut() {
            record(geom);
        }
    });
}

/// Renders the SCM `Graph` pane body with pure-CPU swimlanes and optional expanded commit details.
pub(super) fn render_graph_pane(
    state: &ScmViewState,
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> ScmAction {
    let colors = &theme.colors;
    let bg = to_cpui_color(colors.side_bar_bg);
    let fg = to_cpui_color(colors.side_bar_fg);
    let muted = to_cpui_color(colors.tab_inactive_fg);
    let hover_bg = to_cpui_color(colors.list_hover_bg);
    let sel_bg = to_cpui_color(colors.list_active_selection_bg);
    let icon_fg = to_cpui_color(colors.icon_fg);

    let Some(history) = state.history() else {
        // Fallback single-row branch display before the first async `git log` snapshot arrives.
        if let Some(branch) = state.snapshot().and_then(|snap| snap.branch.as_deref()) {
            ui.row()
                .w_fill()
                .h(SWIMLANE_HEIGHT)
                .px(8)
                .gap(4)
                .items_center()
                .children(|ui| {
                    render_codicon(ui, icons, font_kinds, "target", "◎", 16.0, icon_fg);
                    ui.text(branch).text_size(13).truncate().text_color(fg);
                });
        }
        return ScmAction::None;
    };

    if history.commits.is_empty() {
        ui.column().fill().px(12).pt(8).children(|ui| {
            ui.text("No commits yet.")
                .text_size(11)
                .text_color(muted);
        });
        return ScmAction::None;
    }

    let mut action = ScmAction::None;
    let modern = crate::vsc_ui::VscPalette::current().modern_ui;
    let canvas_w = compute_swimlane_canvas_width(history);
    let selected_hash = state.selected_commit_hash();
    let details = state.selected_commit_details();

    RowViewport::scroll(ui, "history.viewport", |ui, viewport| {
        ui.column()
            .w_fill()
            .px(if modern { 5 } else { 0 })
            .gap(0)
            .children(|ui| {
                let window = if details.is_some() { RowViewport::default() } else { viewport };
                window.rows(ui, 0., SWIMLANE_HEIGHT, history.commits.len(), |ui, range| {
                    for idx in range {
                        let commit = &history.commits[idx];
                        let is_selected = selected_hash == Some(commit.hash.as_str());
                        let row_act = render_commit_row(
                            ui,
                            idx,
                            commit,
                            canvas_w,
                            is_selected,
                            state.always_show_actions,
                            bg,
                            fg,
                            muted,
                            hover_bg,
                            sel_bg,
                            theme,
                            icons,
                            font_kinds,
                        );
                        if row_act != ScmAction::None {
                            action = row_act;
                        }
                        if is_selected
                            && let Some(det) = details
                            && det.hash == commit.hash
                        {
                            let det_act = render_commit_details(
                                ui,
                                det,
                                canvas_w,
                                fg,
                                muted,
                                hover_bg,
                                theme,
                                icons,
                                font_kinds,
                            );
                            if det_act != ScmAction::None {
                                action = det_act;
                            }
                        }
                    }
                });
            });
    });

    action
}

fn compute_swimlane_canvas_width(history: &GitHistorySnapshot) -> f32 {
    let lanes = history.max_lanes.clamp(1, 8);
    (f32::from(lanes) + 1.0) * SWIMLANE_WIDTH
}

#[allow(clippy::too_many_arguments)]
fn render_commit_row(
    ui: &mut Ui<'_>,
    idx: usize,
    commit: &GitHistoryCommit,
    canvas_w: f32,
    is_selected: bool,
    always_show_actions: bool,
    bg: Color,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    sel_bg: Color,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> ScmAction {
    let mut action = ScmAction::None;
    let row_bg = if is_selected { sel_bg } else { transparent() };
    let dot_bg = if is_selected { sel_bg } else { bg };
    let row_key = 900_000_u64 + idx as u64;
    let show_actions = RowInteraction::reveal(ui, row_key, is_selected || always_show_actions);
    let mut hit = RowInteraction::with_overflow();

    let (_, resp) = ui.key(&commit.hash, |ui| {
        ui.container(
            Style::row()
                .w_fill()
                .h(SWIMLANE_HEIGHT)
                .pr(super::tree_content_inset())
                .gap(4)
                .items_center()
                .justify_between()
                .overflow_hidden()
                .bg(row_bg),
        )
        .hover(|s| if is_selected { s } else { s.bg(hover_bg) })
        .children_with_response(|ui| {
            ui.row()
                .w_fill()
                .h(SWIMLANE_HEIGHT)
                .gap(0)
                .items_center()
                .overflow_hidden()
                .children(|ui| {
                    // Pure-CPU swimlane vector canvas (`11×22` grid per lane).
                    ui.canvas(canvas_w, SWIMLANE_HEIGHT)
                        .pointer_events_none()
                        .paint(|p| {
                            paint_commit_swimlanes(p, commit, dot_bg, theme);
                        });
                    ui.text(commit.subject.as_str())
                        .text_size(12.5)
                        .font_semibold()
                        .truncate()
                        .text_color(fg);
                    if !commit.author.is_empty() {
                        ui.container(Style::row().w(6));
                        ui.text(commit.author.as_str())
                            .text_size(11.5)
                            .truncate()
                            .text_color(muted);
                    }
                });

            for git_ref in &commit.refs {
                render_ref_capsule(ui, git_ref, theme, icons, font_kinds);
            }
            if show_actions && hit.toolbar(
                ui, "scm.history.row",
                [("workbench.scm.action.graph.viewChanges", "Open Changes", "diff-multiple", "↔")],
                icons, font_kinds, fg,
            ).is_some() {
                action = ScmAction::SelectCommit(commit.hash.clone());
            }
        })
    });

    capture_graph(|g| {
        g.commit_row_count += 1;
        g.commit_rows.push(resp.rect());
    });
    hit.track(ui, row_key, &resp);
    if hit.row_hovered(&resp) {
        super::history_hover::show(ui, &resp, commit);
    }
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    let mut routes = Vec::new();
    let chosen = crate::vsc_ui::vsc_context_menu(ui, &resp, |menu| {
        crate::menus::builders::append_history_commands(
            menu, &commit.refs,
            &crate::menus::MenuWhenEnv::for_context_menu().with_view("workbench.scm.history"),
            |cmd| match cmd {
                "workbench.scm.action.graph.viewChanges" => Some(("workbench.scm.action.graph.viewChanges", true)),
                "git.copyCommitId" => Some(("git.copyCommitId", true)),
                "git.copyCommitMessage" => Some(("git.copyCommitMessage", true)),
                _ => None,
            }, &mut routes,
        );
    });
    let command = routes.into_iter().find_map(|(id, command)| (Some(id) == chosen).then_some(command));
    if resp.clicked() || command == Some("workbench.scm.action.graph.viewChanges") {
        action = ScmAction::SelectCommit(commit.hash.clone());
    }
    match command {
        Some("git.copyCommitId") => ui.copy_text(&commit.hash),
        Some("git.copyCommitMessage") => ui.copy_text(&commit.message),
        _ => {}
    }
    action
}

fn render_ref_capsule(
    ui: &mut Ui<'_>,
    git_ref: &GitHistoryRef,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) {
    let pill_bg = swimlane_color(git_ref.color_idx, theme);
    let pill_fg = Color::hex(0xFFFFFF);
    let (icon_name, fallback) = match git_ref.kind {
        GitRefKind::Head => ("target", "◎"),
        GitRefKind::LocalBranch => ("git-branch", "⑂"),
        GitRefKind::RemoteBranch => ("cloud", "☁"),
        GitRefKind::Tag => ("tag", "⚐"),
    };
    ui.container(
        Style::row()
            .h(18)
            .px(5)
            .gap(3)
            .rounded(4)
            .bg(pill_bg)
            .items_center(),
    )
    .children(|ui| {
        render_codicon(ui, icons, font_kinds, icon_name, fallback, 12.0, pill_fg);
        ui.text(git_ref.name.as_str())
            .text_size(11)
            .text_color(pill_fg);
        capture_graph(|g| g.ref_badges.push(git_ref.name.clone()));
    });
}

#[allow(clippy::too_many_arguments)]
fn render_commit_details(
    ui: &mut Ui<'_>,
    details: &GitCommitDetails,
    canvas_w: f32,
    fg: Color,
    muted: Color,
    hover_bg: Color,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> ScmAction {
    let mut action = ScmAction::None;
    let indent = canvas_w + 4.0;
    ui.column().w_fill().gap(0).children(|ui| {
        ui.row()
            .w_fill()
            .h(18)
            .pl(indent)
            .pr(8)
            .items_center()
            .children(|ui| {
                ui.text(details.summary_line.as_str())
                    .text_size(11)
                    .truncate()
                    .text_color(muted);
            });
        for (fi, file) in details.files.iter().enumerate() {
            let badge_color = match file.status {
                rscode_workspace::GitFileStatus::Added => to_cpui_color(if theme.is_dark {
                    rscode_theme::Rgba8::rgb(0x81B88B)
                } else {
                    rscode_theme::Rgba8::rgb(0x587C0C)
                }),
                rscode_workspace::GitFileStatus::Deleted => to_cpui_color(if theme.is_dark {
                    rscode_theme::Rgba8::rgb(0xC74E39)
                } else {
                    rscode_theme::Rgba8::rgb(0xAD0707)
                }),
                _ => to_cpui_color(theme.colors.git_modified_fg),
            };
            let display = file
                .rel_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            let (_, resp) = ui.key(950_000_u64 + fi as u64, |ui| {
                ui.container(
                    Style::row()
                        .w_fill()
                        .h(20)
                        .pl(indent)
                        .pr(10)
                        .gap(6)
                        .items_center()
                        .justify_between(),
                )
                .hover(|s| s.bg(hover_bg))
                .children_with_response(|ui| {
                    ui.row().w_fill().gap(4).items_center().overflow_hidden().children(|ui| {
                        render_codicon(ui, icons, font_kinds, "file", "·", 13.0, muted);
                        ui.text(display)
                            .text_size(11.5)
                            .truncate()
                            .text_color(fg);
                    });
                    ui.text(file.badge)
                        .text_size(11)
                        .font_semibold()
                        .text_color(badge_color);
                })
            });
            capture_graph(|g| {
                g.details_file_count += 1;
                g.detail_rows.push(resp.rect());
            });
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            crate::vsc_ui::VscHoverTooltip::show_explorer_row(ui, &resp, file.rel_path.display());
            if row_menu(ui, &resp, MenuId::ScmHistoryItemChangeContext, |cmd| {
                cmd == "workbench.scm.action.graph.openFile"
            })
            .is_some()
            {
                action = ScmAction::OpenFile(file.rel_path.clone());
            } else if resp.clicked() {
                action = ScmAction::OpenCommitDiff {
                    commit_hash: details.hash.clone(),
                    rel_path: file.rel_path.clone(),
                };
            }
        }
    });
    action
}

/// Paints all swimlane lines, fork/merge curves, and commit circle dots for one row
/// with zero heap allocations.
fn paint_commit_swimlanes(
    p: &mut Painter<'_>,
    commit: &GitHistoryCommit,
    dot_bg: Color,
    theme: &ThemePackage,
) {
    let mid_y = SWIMLANE_HEIGHT * 0.5;
    let lane_x = |lane: u16| -> f32 { (f32::from(lane) + 1.0) * SWIMLANE_WIDTH };

    for seg in &commit.segments {
        let color = swimlane_color(seg.color_idx, theme);
        let x1 = lane_x(seg.from_lane);
        let x2 = lane_x(seg.to_lane);
        match seg.kind {
            SwimlaneSegmentKind::Vertical { half } => {
                let (y0, y1) = match half {
                    SwimlaneHalf::Full => (0.0, SWIMLANE_HEIGHT),
                    SwimlaneHalf::Top => (0.0, mid_y),
                    SwimlaneHalf::Bottom => (mid_y, SWIMLANE_HEIGHT),
                };
                p.line((x1, y0), (x1, y1), 1.5, color);
                capture_graph(|g| g.segment_count += 1);
            }
            SwimlaneSegmentKind::Shift => {
                draw_smooth_curve(p, (x1, 0.0), (x1, mid_y), (x2, mid_y), (x2, SWIMLANE_HEIGHT), 1.5, color);
            }
            SwimlaneSegmentKind::ForkFromCircle => {
                draw_smooth_curve(p, (x1, mid_y), (x2, mid_y), (x2, mid_y + 4.0), (x2, SWIMLANE_HEIGHT), 1.5, color);
            }
            SwimlaneSegmentKind::MergeIntoCircle => {
                draw_smooth_curve(p, (x1, 0.0), (x1, mid_y - 4.0), (x1, mid_y), (x2, mid_y), 1.5, color);
            }
        }
    }

    let cx = lane_x(commit.lane);
    let cy = mid_y;
    let circle_color = swimlane_color(commit.color_idx, theme);
    if commit.is_head {
        // HEAD bullseye ring (`scmHistory.ts:242-246`).
        let outer_r = CIRCLE_RADIUS + 2.0;
        p.rounded(
            Rect::new(cx - outer_r, cy - outer_r, outer_r * 2.0, outer_r * 2.0),
            outer_r,
            circle_color,
        );
        let inner_r = CIRCLE_RADIUS - 0.5;
        p.rounded(
            Rect::new(cx - inner_r, cy - inner_r, inner_r * 2.0, inner_r * 2.0),
            inner_r,
            dot_bg,
        );
        let core_r = 1.5;
        p.rounded(
            Rect::new(cx - core_r, cy - core_r, core_r * 2.0, core_r * 2.0),
            core_r,
            circle_color,
        );
        capture_graph(|g| {
            g.dot_count += 1;
            g.head_bullseye_count += 1;
        });
    } else if commit.is_merge {
        // Double ring for merge commits (`scmHistory.ts:260-265`).
        let outer_r = CIRCLE_RADIUS + 1.5;
        p.rounded(
            Rect::new(cx - outer_r, cy - outer_r, outer_r * 2.0, outer_r * 2.0),
            outer_r,
            circle_color,
        );
        let inner_r = CIRCLE_RADIUS - CIRCLE_STROKE_WIDTH + 0.5;
        p.rounded(
            Rect::new(cx - inner_r, cy - inner_r, inner_r * 2.0, inner_r * 2.0),
            inner_r,
            dot_bg,
        );
        capture_graph(|g| g.dot_count += 1);
    } else {
        // Standard filled commit dot (`scmHistory.ts:268`).
        let r = CIRCLE_RADIUS;
        p.rounded(
            Rect::new(cx - r, cy - r, r * 2.0, r * 2.0),
            r,
            circle_color,
        );
        capture_graph(|g| g.dot_count += 1);
    }
}

/// Renders a 6-segment cubic Bezier curve via `Painter::line` with zero heap allocations.
fn draw_smooth_curve(
    p: &mut Painter<'_>,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    width: f32,
    color: Color,
) {
    const STEPS: usize = 6;
    let mut prev = p0;
    for i in 1..=STEPS {
        let t = i as f32 / STEPS as f32;
        let u = 1.0 - t;
        let x = u * u * u * p0.0
            + 3.0 * u * u * t * p1.0
            + 3.0 * u * t * t * p2.0
            + t * t * t * p3.0;
        let y = u * u * u * p0.1
            + 3.0 * u * u * t * p1.1
            + 3.0 * u * t * t * p2.1
            + t * t * t * p3.1;
        let cur = (x, y);
        p.line(prev, cur, width, color);
        prev = cur;
    }
    capture_graph(|g| g.segment_count += 1);
}
