//! Side-by-side multi-canvas horizontal split group model (`TerminalSplitGroup`),
//! multi-slot canvas tag pool, and `WorkbenchSash` drag state for the integrated terminal
//! (`ADR-0009` Decision C, `DRS-349`).

use std::time::Duration;

use cpui::Rect;
use cpui_render::Frame;
use rscode_terminal::TerminalSession;

use crate::WorkbenchApp;

use super::{TerminalPaintSnapshot, paint_terminal_viewport_with_metrics};

/// Base `custom_area` paint tag reserved for the integrated terminal multi-canvas pool.
///
/// Slot `k` uses `TERMINAL_CANVAS_TAG_BASE + k as u32` for `k < MAX_SPLIT_TERMINAL_PANES`.
/// Slot `0` keeps the historical `TERMINAL_CANVAS_TAG` value (`0x5445_524D`).
pub const TERMINAL_CANVAS_TAG_BASE: u32 = 0x5445_524D;

/// Maximum number of side-by-side terminal canvases rendered simultaneously inside one group.
pub const MAX_SPLIT_TERMINAL_PANES: usize = 8;

/// Exclusive upper bound of the terminal `custom_area` paint tag pool.
pub const TERMINAL_CANVAS_TAG_END: u32 = TERMINAL_CANVAS_TAG_BASE + MAX_SPLIT_TERMINAL_PANES as u32;

/// Minimum normalized width ratio enforced for each side-by-side split pane.
pub const MIN_SPLIT_PANE_RATIO: f32 = 0.08;

/// Interactive hit thickness for the `1px` vertical sash between side-by-side terminal panes.
pub const TERMINAL_SPLIT_SASH_HIT_WIDTH: f32 = crate::vsc_ui::SASH_SIZE;

/// Hover activation delay matching VS Code `workbench.sash.hoverDelay` (`300ms`).
pub const TERMINAL_SASH_HOVER_DELAY: Duration = crate::sash::SASH_HOVER_DELAY;

/// Horizontal split group storing sibling terminal session IDs rendered physically side-by-side
/// together with normalized width ratios (`ratios.len() == session_ids.len()`, sum `== 1.0`).
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalSplitGroup {
    /// Ordered left-to-right sibling terminal session IDs inside this group.
    pub session_ids: Vec<u64>,
    /// Normalized width ratios summing to `1.0` matching `session_ids`.
    pub ratios: Vec<f32>,
}

impl TerminalSplitGroup {
    /// Creates a single-pane group holding `session_id` at `100%` width.
    #[must_use]
    pub fn new_single(session_id: u64) -> Self {
        Self {
            session_ids: vec![session_id],
            ratios: vec![1.0],
        }
    }

    /// Returns the number of side-by-side panes in this group.
    #[must_use]
    pub fn len(&self) -> usize {
        self.session_ids.len()
    }

    /// Returns `true` when the group contains no panes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.session_ids.is_empty()
    }

    /// Returns `true` if `session_id` belongs to this group.
    #[must_use]
    pub fn contains(&self, session_id: u64) -> bool {
        self.session_ids.contains(&session_id)
    }

    /// Returns the left-to-right pane index of `session_id` within this group.
    #[must_use]
    pub fn position(&self, session_id: u64) -> Option<usize> {
        self.session_ids.iter().position(|&id| id == session_id)
    }

    /// Splits the pane hosting `anchor_id` evenly in half, inserting `new_id` immediately to its right.
    pub fn insert_after(&mut self, anchor_id: u64, new_id: u64) {
        if self.contains(new_id) {
            return;
        }
        if let Some(pos) = self.position(anchor_id) {
            self.normalize_ratios();
            let half = self.ratios[pos] * 0.5;
            self.ratios[pos] = half;
            self.session_ids.insert(pos + 1, new_id);
            self.ratios.insert(pos + 1, half);
        } else {
            self.session_ids.push(new_id);
            self.ratios.push(1.0);
        }
        self.normalize_ratios();
    }

    /// Removes `session_id` and renormalizes remaining sibling widths to sum to `1.0`.
    pub fn remove(&mut self, session_id: u64) -> bool {
        let Some(pos) = self.position(session_id) else {
            return false;
        };
        self.session_ids.remove(pos);
        if pos < self.ratios.len() {
            self.ratios.remove(pos);
        }
        self.normalize_ratios();
        true
    }

    /// Ensures `ratios.len() == session_ids.len()` and normalizes positive ratios to sum to `1.0`.
    pub fn normalize_ratios(&mut self) {
        let n = self.session_ids.len();
        if n == 0 {
            self.ratios.clear();
            return;
        }
        if self.ratios.len() != n {
            let eq = 1.0 / n as f32;
            self.ratios.clear();
            self.ratios.resize(n, eq);
            return;
        }
        let sum: f32 = self
            .ratios
            .iter()
            .map(|r| if r.is_finite() && *r > 0.0 { *r } else { 0.0 })
            .sum();
        if sum <= f32::EPSILON {
            let eq = 1.0 / n as f32;
            self.ratios.fill(eq);
        } else {
            let inv = 1.0 / sum;
            for r in &mut self.ratios {
                let clean = if r.is_finite() && *r > 0.0 { *r } else { 0.0 };
                *r = clean * inv;
            }
        }
    }

    /// Applies a horizontal sash drag delta between pane `sash_idx` and `sash_idx + 1`,
    /// clamping both panes to `>= min_ratio` while preserving their combined width.
    pub fn drag_sash(&mut self, sash_idx: usize, delta_ratio: f32) -> bool {
        if sash_idx + 1 >= self.ratios.len() {
            return false;
        }
        let n = self.ratios.len();
        let min_r = MIN_SPLIT_PANE_RATIO.min(1.0 / n as f32);
        let pair_sum = self.ratios[sash_idx] + self.ratios[sash_idx + 1];
        let min_left = min_r.min(pair_sum * 0.5);
        let max_left = (pair_sum - min_left).max(min_left);
        let next_left = (self.ratios[sash_idx] + delta_ratio).clamp(min_left, max_left);
        let next_right = pair_sum - next_left;
        let changed = (next_left - self.ratios[sash_idx]).abs() > 1e-5;
        self.ratios[sash_idx] = next_left;
        self.ratios[sash_idx + 1] = next_right;
        changed
    }

    /// Sets a sash directly from its drag start ratios and pointer delta in pixels.
    pub fn drag_sash_from_start(
        &mut self,
        sash_idx: usize,
        start_left: f32,
        start_right: f32,
        delta_px: f32,
        usable_width: f32,
    ) -> bool {
        if sash_idx + 1 >= self.ratios.len() || usable_width <= 1.0 {
            return false;
        }
        let n = self.ratios.len();
        let min_r = MIN_SPLIT_PANE_RATIO.min(1.0 / n as f32);
        let pair_sum = start_left + start_right;
        let min_left = min_r.min(pair_sum * 0.5);
        let max_left = (pair_sum - min_left).max(min_left);
        let delta_ratio = delta_px / usable_width;
        let next_left = (start_left + delta_ratio).clamp(min_left, max_left);
        let next_right = pair_sum - next_left;
        let changed = (next_left - self.ratios[sash_idx]).abs() > 1e-5;
        self.ratios[sash_idx] = next_left;
        self.ratios[sash_idx + 1] = next_right;
        changed
    }

    /// Resets all sibling panes in this group to equal widths (`1 / n`).
    pub fn reset_equal(&mut self) {
        let n = self.session_ids.len();
        if n == 0 {
            return;
        }
        let eq = 1.0 / n as f32;
        self.ratios.clear();
        self.ratios.resize(n, eq);
    }

    /// Computes exact pixel widths for each visible pane inside `total_width` with `divider_width`
    /// (`1.0px`) between adjacent panes (last pane absorbs rounding remainder).
    #[must_use]
    pub fn pane_widths(&self, total_width: f32, divider_width: f32) -> Vec<f32> {
        let n = self.session_ids.len();
        if n == 0 {
            return Vec::new();
        }
        let dividers = divider_width * n.saturating_sub(1) as f32;
        let usable = (total_width - dividers).max(n as f32);
        let mut out = Vec::with_capacity(n);
        let mut used = 0.0_f32;
        for i in 0..n {
            if i + 1 == n {
                out.push((usable - used).max(1.0));
            } else {
                let r = self.ratios.get(i).copied().unwrap_or(1.0 / n as f32);
                let w = (usable * r).round().max(1.0);
                out.push(w);
                used += w;
            }
        }
        out
    }

    /// Returns the right-side session-list tree connector glyph for pane `pane_idx` inside a group
    /// of length `group_len`: `None` for single-pane groups, `"┌"` / `"├"` / `"└"` for split groups.
    #[must_use]
    pub const fn tree_connector(pane_idx: usize, group_len: usize) -> Option<&'static str> {
        if group_len <= 1 {
            None
        } else if pane_idx == 0 {
            Some("┌")
        } else if pane_idx + 1 == group_len {
            Some("└")
        } else {
            Some("├")
        }
    }
}

/// Active pointer drag state for a vertical sash between two side-by-side terminal panes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TerminalSashDrag {
    /// Index into `TerminalSplitState::groups`.
    pub group_idx: usize,
    /// Sash index (`pane[sash_idx] | pane[sash_idx + 1]`).
    pub sash_idx: usize,
    /// Pointer X coordinate when the drag began.
    pub start_x: f32,
    /// Left pane ratio when the drag began.
    pub start_left_ratio: f32,
    /// Right pane ratio when the drag began.
    pub start_right_ratio: f32,
    /// Usable width of the split group container (excluding `1px` dividers).
    pub usable_width: f32,
}

/// Multi-canvas terminal split state stored on `WorkbenchApp` (zero per-frame heap allocations).
#[derive(Clone, Debug)]
pub struct TerminalSplitState {
    /// Ordered list of terminal split groups (each renders side-by-side when active).
    pub groups: Vec<TerminalSplitGroup>,
    /// Editor-owned sessions remain in the session store but never in the panel tree.
    pub(crate) editor_ids: Vec<u64>,
    pub(crate) last_panel_id: Option<u64>,
    pub(super) appearance: std::collections::HashMap<u64, super::appearance::Appearance>,
    pub(crate) icon_grid_focused: bool,
    pub(super) pending_spawns: Vec<super::input::PendingSpawn>,
    /// Per-slot paint snapshots captured in `App::ui()` for `App::paint()`.
    pub pane_snapshots: [Option<TerminalPaintSnapshot>; MAX_SPLIT_TERMINAL_PANES],
    pub(crate) editor_snapshots: Vec<Option<(u64, TerminalPaintSnapshot)>>,
    pub(crate) editor_responses: Vec<(u64, u64, cpui::Response)>,
    /// Per-slot measured monospace cell width from the latest `App::paint()` pass.
    pub pane_cell_widths: [f32; MAX_SPLIT_TERMINAL_PANES],
    /// Active vertical sash drag, if any.
    pub sash_drag: Option<TerminalSashDrag>,
    /// Currently hovered `(group_idx, sash_idx)` sash, if any.
    pub sash_hover: Option<(usize, usize)>,
    /// `ui.elapsed()` timestamp when `sash_hover` started (drives `300ms` hover highlight).
    pub sash_hover_started_at: Option<Duration>,
    /// Cached latest rendered split-group container width (logical pixels).
    pub last_group_width: f32,
    /// Cached latest rendered split-group container height (logical pixels).
    pub last_group_height: f32,
    /// Number of side-by-side canvases rendered in the most recent frame.
    pub last_pane_count: usize,
    pub(crate) profiles: Option<super::profiles::Profiles>,
    pub(crate) rename: Option<(u64, String, bool)>,
    pub(super) prompt_initialized: bool,
    pub(super) initial_hint: Option<u64>,
    pub(super) hints_disabled: bool,
}

impl Default for TerminalSplitState {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalSplitState {
    /// Creates an empty split state with default `7.8px` monospace cell width seeds.
    #[must_use]
    pub fn new() -> Self {
        Self {
            groups: Vec::new(),
            editor_ids: Vec::new(),
            last_panel_id: None,
            appearance: std::collections::HashMap::new(),
            icon_grid_focused: false,
            pending_spawns: Vec::new(),
            pane_snapshots: [None; MAX_SPLIT_TERMINAL_PANES],
            editor_snapshots: Vec::new(),
            editor_responses: Vec::new(),
            pane_cell_widths: [7.8; MAX_SPLIT_TERMINAL_PANES],
            sash_drag: None,
            sash_hover: None,
            sash_hover_started_at: None,
            last_group_width: 0.0,
            last_group_height: 0.0,
            last_pane_count: 0,
            profiles: None,
            rename: None,
            prompt_initialized: false,
            initial_hint: None,
            hints_disabled: false,
        }
    }

    /// Synchronizes `groups` with the live `sessions` slice without allocating on steady frames.
    pub fn sync_with_sessions(&mut self, sessions: &[TerminalSession]) {
        self.editor_ids.retain(|id| sessions.iter().any(|s| s.id == *id));
        let panel = sessions.iter().filter(|s| !self.editor_ids.contains(&s.id));
        // Fast path: check exact bijection without mutating or allocating.
        let total_grouped: usize = self.groups.iter().map(TerminalSplitGroup::len).sum();
        if total_grouped + self.editor_ids.len() == sessions.len()
            && panel.clone().all(|s| self.groups.iter().any(|g| g.contains(s.id)))
        {
            return;
        }

        // Slow path: prune dead session IDs and empty groups.
        let mut gi = 0;
        while gi < self.groups.len() {
            let group = &mut self.groups[gi];
            let mut pi = 0;
            let mut modified = false;
            while pi < group.session_ids.len() {
                let sid = group.session_ids[pi];
                if panel.clone().any(|s| s.id == sid) {
                    pi += 1;
                } else {
                    group.session_ids.remove(pi);
                    if pi < group.ratios.len() {
                        group.ratios.remove(pi);
                    }
                    modified = true;
                }
            }
            if group.session_ids.is_empty() {
                self.groups.remove(gi);
                self.sash_drag = None;
            } else {
                if modified {
                    group.normalize_ratios();
                }
                gi += 1;
            }
        }

        // Append any ungrouped panel session as a standalone group.
        for sess in panel {
            if !self.groups.iter().any(|g| g.contains(sess.id)) {
                self.groups.push(TerminalSplitGroup::new_single(sess.id));
            }
        }
    }

    /// Records a newly created standalone terminal session in its own single-pane group.
    pub fn record_new_standalone(&mut self, new_id: u64) {
        if !self.groups.iter().any(|g| g.contains(new_id)) {
            self.groups.push(TerminalSplitGroup::new_single(new_id));
            if !self.hints_disabled {
                self.initial_hint = Some(new_id);
            }
        }
    }

    pub(super) fn dismiss_hint(&mut self, session_id: u64) {
        if self.initial_hint == Some(session_id) {
            self.initial_hint = None;
        }
    }

    /// Records a split child placed physically beside `parent_id` inside the same group.
    pub fn record_split(&mut self, parent_id: u64, child_id: u64) {
        self.dismiss_hint(parent_id);
        if let Some(group) = self.groups.iter_mut().find(|g| g.contains(parent_id)) {
            group.insert_after(parent_id, child_id);
        } else {
            let mut group = TerminalSplitGroup::new_single(parent_id);
            group.insert_after(parent_id, child_id);
            self.groups.push(group);
        }
    }

    /// Removes a killed terminal session from its group and drops the group if empty.
    pub fn remove_session(&mut self, session_id: u64) {
        self.dismiss_hint(session_id);
        if let Some(idx) = self.groups.iter().position(|g| g.contains(session_id)) {
            self.groups[idx].remove(session_id);
            if self.groups[idx].is_empty() {
                self.groups.remove(idx);
            }
            self.sash_drag = None;
            self.sash_hover = None;
            self.sash_hover_started_at = None;
        }
    }

    /// Returns the index of the group containing `session_id`, if any.
    #[must_use]
    pub fn group_index_of(&self, session_id: u64) -> Option<usize> {
        self.groups.iter().position(|g| g.contains(session_id))
    }

    /// Returns the active group index for `sessions[active_idx]`.
    #[must_use]
    pub fn active_group_index(&self, sessions: &[TerminalSession], active_idx: usize) -> Option<usize> {
        let active_id = sessions.get(active_idx)?.id;
        self.group_index_of(active_id)
    }

    /// Clears all per-slot paint snapshots before populating the current frame.
    pub fn clear_snapshots(&mut self) {
        self.pane_snapshots.fill(None);
        self.last_pane_count = 0;
    }

    /// Stores a paint snapshot for `pane_slot`.
    pub fn set_snapshot(&mut self, pane_slot: usize, snap: TerminalPaintSnapshot) {
        if pane_slot < MAX_SPLIT_TERMINAL_PANES {
            self.pane_snapshots[pane_slot] = Some(snap);
            if pane_slot + 1 > self.last_pane_count {
                self.last_pane_count = pane_slot + 1;
            }
        }
    }

    /// Returns `(pane_slot, snapshot)` for a paint tag in the terminal canvas pool.
    #[must_use]
    pub fn snapshot_for_tag(&self, tag: u32) -> Option<(usize, TerminalPaintSnapshot)> {
        if !(TERMINAL_CANVAS_TAG_BASE..TERMINAL_CANVAS_TAG_END).contains(&tag) {
            return None;
        }
        let slot = (tag - TERMINAL_CANVAS_TAG_BASE) as usize;
        self.pane_snapshots.get(slot).and_then(|o| (*o).map(|s| (slot, s)))
    }

    /// Returns the measured monospace cell width for `pane_slot`, falling back to `fallback`.
    #[must_use]
    pub fn cell_width_for_slot(&self, pane_slot: usize, fallback: f32) -> f32 {
        self.pane_cell_widths
            .get(pane_slot)
            .copied()
            .filter(|w| *w >= 4.0)
            .unwrap_or(fallback)
    }

    /// Returns the connector glyph (`┌` / `├` / `└`) for `session_id` within its split group.
    #[must_use]
    pub fn connector_for_session(&self, session_id: u64) -> Option<&'static str> {
        for group in &self.groups {
            if let Some(pos) = group.position(session_id) {
                return TerminalSplitGroup::tree_connector(pos, group.len());
            }
        }
        None
    }

    /// Returns `true` when `(group_idx, sash_idx)` has been hovered for at least
    /// [`TERMINAL_SASH_HOVER_DELAY`] (`300ms`).
    #[must_use]
    pub fn is_sash_hover_active(&self, group_idx: usize, sash_idx: usize, now: Duration) -> bool {
        self.sash_hover == Some((group_idx, sash_idx))
            && self
                .sash_hover_started_at
                .is_some_and(|start| now.saturating_sub(start) >= TERMINAL_SASH_HOVER_DELAY)
    }
}

/// Paints panel slots and editor terminals, returning whether `tag` was a terminal canvas.
pub fn paint_terminal_tag(
    app: &mut WorkbenchApp,
    tag: u32,
    frame: &mut Frame<'_>,
    rect: Rect,
) -> bool {
    let Some(offset) = tag.checked_sub(TERMINAL_CANVAS_TAG_BASE) else {
        return false;
    };
    let slot = offset as usize;
    let snap = if slot == 0 {
        app.terminal_split.pane_snapshots[0].or(app.terminal_paint_snapshot)
    } else if slot < MAX_SPLIT_TERMINAL_PANES {
        app.terminal_split.pane_snapshots[slot]
    } else if let Some(&entry) = app.terminal_split.editor_snapshots.get(slot - MAX_SPLIT_TERMINAL_PANES) {
        app.editor_terminal_snapshot(entry)
    } else {
        return false;
    };
    if let Some(mut snap) = snap
        && let Some(sess) = app.terminals.get(snap.session_index)
    {
        let grid = super::paint::grid_rect(rect, app, snap.line_height);
        // xtermTerminal.ts falls back to terminal foreground for the cursor.
        snap.palette.cursor = app.colors.foreground;
        let cell_w = paint_terminal_viewport_with_metrics(
            frame,
            grid,
            sess,
            snap.palette,
            snap.focused,
            snap.blink_visible,
            snap.selection,
            snap.selection_bg,
            snap.font_size,
            snap.line_height,
            snap.cursor_style,
            &mut app.terminal_ascii_buf,
        );
        super::paint::paint_chrome(frame, rect, grid, app, sess, &snap);
        if slot < MAX_SPLIT_TERMINAL_PANES {
            app.terminal_split.pane_cell_widths[slot] = cell_w;
        }
        if snap.session_index == app.active_terminal_idx || slot == 0 {
            app.terminal_cell_width = cell_w;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_group_inserts_normalizes_drags_and_removes() {
        let mut g = TerminalSplitGroup::new_single(1);
        assert_eq!(g.ratios, vec![1.0]);
        assert_eq!(TerminalSplitGroup::tree_connector(0, g.len()), None);

        g.insert_after(1, 2);
        assert_eq!(g.session_ids, vec![1, 2]);
        assert!((g.ratios[0] - 0.5).abs() < 1e-5);
        assert!((g.ratios[1] - 0.5).abs() < 1e-5);
        assert_eq!(TerminalSplitGroup::tree_connector(0, g.len()), Some("┌"));
        assert_eq!(TerminalSplitGroup::tree_connector(1, g.len()), Some("└"));

        g.insert_after(1, 3);
        assert_eq!(g.session_ids, vec![1, 3, 2]);
        assert!((g.ratios[0] - 0.25).abs() < 1e-5);
        assert!((g.ratios[1] - 0.25).abs() < 1e-5);
        assert!((g.ratios[2] - 0.50).abs() < 1e-5);
        assert_eq!(TerminalSplitGroup::tree_connector(0, g.len()), Some("┌"));
        assert_eq!(TerminalSplitGroup::tree_connector(1, g.len()), Some("├"));
        assert_eq!(TerminalSplitGroup::tree_connector(2, g.len()), Some("└"));

        // Drag clamps cleanly without breaking sum == 1.0
        assert!(g.drag_sash(0, -10.0));
        assert!((g.ratios[0] - MIN_SPLIT_PANE_RATIO).abs() < 1e-5);
        let sum: f32 = g.ratios.iter().sum();
        assert!((sum - 1.0).abs() < 1e-5);

        g.reset_equal();
        for r in &g.ratios {
            assert!((*r - 1.0 / 3.0).abs() < 1e-5);
        }

        let widths = g.pane_widths(902.0, 1.0);
        assert_eq!(widths.len(), 3);
        assert!((widths.iter().sum::<f32>() + 2.0 - 902.0).abs() < 1e-3);

        assert!(g.remove(3));
        assert_eq!(g.session_ids, vec![1, 2]);
        let sum2: f32 = g.ratios.iter().sum();
        assert!((sum2 - 1.0).abs() < 1e-5);
    }

    #[test]
    fn drag_sash_from_start_handles_positive_and_negative_deltas() {
        let mut g = TerminalSplitGroup::new_single(10);
        g.insert_after(10, 20);
        assert!(g.drag_sash_from_start(0, 0.5, 0.5, 100.0, 500.0));
        assert!((g.ratios[0] - 0.7).abs() < 1e-5);
        assert!((g.ratios[1] - 0.3).abs() < 1e-5);

        assert!(g.drag_sash_from_start(0, 0.7, 0.3, -200.0, 500.0));
        assert!((g.ratios[0] - 0.3).abs() < 1e-5);
        assert!((g.ratios[1] - 0.7).abs() < 1e-5);
    }
}
