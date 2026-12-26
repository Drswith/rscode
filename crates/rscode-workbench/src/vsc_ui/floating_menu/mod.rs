//! VS Code `1.151.1` floating menu primitive built strictly on `ui.overlay` / `ui.container`.
//!
//! Fixes `cpui`'s built-in `context_menu` / `dropdown_menu` defects:
//! - Left-aligned `20px` check/icon gutter (instead of right-side checkmark)
//! - Instant `menu.selectionBackground` / `menu.selectionForeground` highlight (zero animation)
//! - `26px` row height, `1px` `menu.border`, `6px` outer / `4px` inner corner radius
//! - Right-aligned shortcut text & nested 2nd-level submenu hover + keyboard navigation
//! - Zero heap allocations when the menu is closed

mod render;

use std::cell::RefCell;
use std::time::Duration;

use cpui::{Id, Key, Rect, Response, Ui};

pub use render::{VscFloatingMenu, VscFloatingMenuOutput};
pub(crate) use render::MenuRenderTelemetry;

use super::{FLOATING_MENU_ROW_PAD_X, FLOATING_MENU_CHECK_GUTTER_WIDTH};

/// Submenu hover open delay and safe-triangle grace period (`250ms`, `ADR-0008` Decision C).
pub const SUBMENU_HOVER_DELAY: Duration = Duration::from_millis(250);

/// Returns `true` when pointer `p` lies inside the triangular Safe-Triangle diagonal corridor
/// formed by `apex` (the previous pointer position) and the facing vertical edge of `sub_rect`.
#[inline]
#[must_use]
pub fn point_in_safe_triangle(p: (f32, f32), apex: (f32, f32), sub_rect: Rect) -> bool {
    let (v1, v2) = if sub_rect.x >= apex.0 {
        ((sub_rect.x, sub_rect.y), (sub_rect.x, sub_rect.y + sub_rect.h))
    } else if sub_rect.x + sub_rect.w <= apex.0 {
        (
            (sub_rect.x + sub_rect.w, sub_rect.y),
            (sub_rect.x + sub_rect.w, sub_rect.y + sub_rect.h),
        )
    } else {
        return false;
    };
    let sign = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| -> f32 {
        (a.0 - c.0) * (b.1 - c.1) - (b.0 - c.0) * (a.1 - c.1)
    };
    let d1 = sign(p, apex, v1);
    let d2 = sign(p, v1, v2);
    let d3 = sign(p, v2, apex);
    let eps = 0.5;
    let has_neg = (d1 < -eps) || (d2 < -eps) || (d3 < -eps);
    let has_pos = (d1 > eps) || (d2 > eps) || (d3 > eps);
    !(has_neg && has_pos)
}

/// Single entry inside a [`VscFloatingMenu`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VscMenuEntry {
    /// Actionable menu row.
    Item {
        /// Stable caller-chosen numeric ID returned when activated.
        id: usize,
        /// Display label.
        label: String,
        /// Optional right-aligned shortcut caption (e.g. `"⌘C"`, `"F12"`).
        shortcut: Option<String>,
        /// Whether to draw a checkmark inside the left `20px` gutter.
        checked: bool,
        /// Whether the row is disabled and non-interactive.
        disabled: bool,
        /// Whether the label uses destructive danger tint.
        danger: bool,
    },
    /// `1px` horizontal divider rule.
    Separator,
    /// Nested 2nd-level submenu trigger.
    Submenu {
        /// Display label.
        label: String,
        /// Whether the submenu trigger is disabled.
        disabled: bool,
        /// Child menu entries rendered in the 2nd-level overlay.
        children: Vec<VscMenuEntry>,
    },
}

/// Computes the exact left `20px` check/icon gutter rect inside a menu `row_rect`.
#[inline]
#[must_use]
pub fn floating_menu_check_gutter_rect(row_rect: Rect) -> Rect {
    Rect::new(
        row_rect.x + FLOATING_MENU_ROW_PAD_X,
        row_rect.y,
        FLOATING_MENU_CHECK_GUTTER_WIDTH,
        row_rect.h,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MenuKey {
    id: Id,
    is_dropdown: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct FloatingMenuState {
    open_key: Option<MenuKey>,
    anchor: (f32, f32),
    focused_idx: usize,
    open_submenu_idx: Option<usize>,
    submenu_focused_idx: usize,
    in_submenu: bool,
    submenu_pending_idx: Option<usize>,
    submenu_pending_since: Option<Duration>,
    submenu_close_since: Option<Duration>,
    prev_pointer: Option<(f32, f32)>,
    last_trigger_rect: Option<Rect>,
    last_menu_rect: Option<Rect>,
    last_submenu_rect: Option<Rect>,
    /// Stationary pointer position recorded when a menu closes, consumed on the next frame
    /// so occluded controls immediately recover hover state (matching Chromium post-layout mousemove).
    post_close_hover_pointer: Option<(f32, f32)>,
}

thread_local! {
    static MENU_STATE: RefCell<FloatingMenuState> = RefCell::new(FloatingMenuState::default());
}

pub(crate) fn record_close_hover_pointer(ptr: Option<(f32, f32)>) {
    MENU_STATE.with(|s| {
        s.borrow_mut().post_close_hover_pointer = ptr;
    });
}

/// Clears any open floating menu state (useful in isolated headless tests).
pub fn reset_floating_menu_state() {
    MENU_STATE.with(|s| *s.borrow_mut() = FloatingMenuState::default());
}

/// Returns the stationary pointer coordinates captured when a floating menu closed on the
/// previous frame, if any (without clearing it so multiple sibling widgets can inspect it).
#[must_use]
pub fn post_menu_close_hover_pointer() -> Option<(f32, f32)> {
    MENU_STATE.with(|s| s.borrow().post_close_hover_pointer)
}

/// Clears the pending post-menu-close synthetic hover refresh pointer once consumed by a frame.
pub fn clear_post_menu_close_hover_pointer() {
    MENU_STATE.with(|s| s.borrow_mut().post_close_hover_pointer = None);
}

fn close_menu_with_hover_refresh(ui: &mut Ui<'_>) {
    let ptr = ui.pointer();
    MENU_STATE.with(|s| {
        *s.borrow_mut() = FloatingMenuState {
            post_close_hover_pointer: ptr,
            ..FloatingMenuState::default()
        };
    });
    ui.request_repaint();
}

/// Returns the last rendered root menu bounding rect, if currently open.
#[must_use]
pub fn active_menu_rect() -> Option<Rect> {
    MENU_STATE.with(|s| s.borrow().last_menu_rect)
}

/// Returns the last rendered 2nd-level submenu bounding rect, if currently open.
#[must_use]
pub fn active_submenu_rect() -> Option<Rect> {
    MENU_STATE.with(|s| s.borrow().last_submenu_rect)
}

/// Zero-alloc-when-closed builder passed to [`vsc_context_menu`] and [`vsc_dropdown_menu`].
pub struct VscMenuBuilder {
    entries: Vec<VscMenuEntry>,
    next_id: usize,
}

impl Default for VscMenuBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl VscMenuBuilder {
    /// Creates an empty menu builder.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_id: 0,
        }
    }

    /// Appends a clickable item and returns its fluent handle.
    pub fn item(&mut self, label: impl Into<String>) -> MenuItemHandle<'_> {
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push(VscMenuEntry::Item {
            id,
            label: label.into(),
            shortcut: None,
            checked: false,
            disabled: false,
            danger: false,
        });
        let idx = self.entries.len() - 1;
        MenuItemHandle {
            entries: &mut self.entries,
            idx,
            id,
        }
    }

    /// Appends a `1px` horizontal separator.
    pub fn separator(&mut self) {
        if !matches!(self.entries.last(), None | Some(VscMenuEntry::Separator)) {
            self.entries.push(VscMenuEntry::Separator);
        }
    }

    /// Appends a 2nd-level nested submenu populated by `build`.
    pub fn submenu(&mut self, label: impl Into<String>, build: impl FnOnce(&mut Self)) {
        let mut child = Self {
            entries: Vec::new(),
            next_id: self.next_id,
        };
        build(&mut child);
        self.next_id = child.next_id;
        self.entries.push(VscMenuEntry::Submenu {
            label: label.into(),
            disabled: false,
            children: child.entries,
        });
    }

    /// Consumes the builder and returns the collected entries.
    #[must_use]
    pub fn into_entries(self) -> Vec<VscMenuEntry> {
        self.entries
    }
}

/// Fluent handle for configuring an appended menu entry.
pub struct MenuItemHandle<'a> {
    entries: &'a mut [VscMenuEntry],
    idx: usize,
    id: usize,
}

impl MenuItemHandle<'_> {
    /// Sets the right-aligned shortcut label.
    pub fn shortcut(self, text: impl Into<String>) -> Self {
        if let Some(VscMenuEntry::Item { shortcut, .. }) = self.entries.get_mut(self.idx) {
            *shortcut = Some(text.into());
        }
        self
    }

    /// Marks the item as checked (renders `✓` inside the left `20px` gutter).
    pub fn checked(self, is_checked: bool) -> Self {
        if let Some(VscMenuEntry::Item { checked, .. }) = self.entries.get_mut(self.idx) {
            *checked = is_checked;
        }
        self
    }

    /// Disables the item.
    pub fn disabled(self, is_disabled: bool) -> Self {
        if let Some(VscMenuEntry::Item { disabled, .. }) = self.entries.get_mut(self.idx) {
            *disabled = is_disabled;
        }
        self
    }

    /// Marks the item with destructive danger tint.
    pub fn danger(self) -> Self {
        if let Some(VscMenuEntry::Item { danger, .. }) = self.entries.get_mut(self.idx) {
            *danger = true;
        }
        self
    }

    /// Returns the assigned numeric item ID.
    #[must_use]
    pub fn id(self) -> usize {
        self.id
    }
}

/// Renders a right-click context menu attached to `target`.
///
/// `build` is **only invoked while the menu is open**, guaranteeing zero steady-frame allocations.
pub fn vsc_context_menu(
    ui: &mut Ui<'_>,
    target: &Response,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    vsc_context_menu_with_extra_trigger(ui, target, false, build)
}

/// Renders a right-click context menu attached to `target` or an additional secondary-click
/// trigger (used by `TitleBarContext` across blank area, Command Center, and layout controls).
///
/// `build` is **only invoked while the menu is open**, guaranteeing zero steady-frame allocations.
pub fn vsc_context_menu_with_extra_trigger(
    ui: &mut Ui<'_>,
    target: &Response,
    extra_secondary_click: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let key = MenuKey {
        id: target.id(),
        is_dropdown: false,
    };
    let mut opened_now = false;
    if target.secondary_clicked() || extra_secondary_click {
        let anchor = ui
            .pointer()
            .unwrap_or((target.rect().x, target.rect().y + target.rect().h));
        open_menu_state(key, anchor);
        opened_now = true;
    }
    drive_open_menu(ui, key, opened_now, build)
}

/// Renders a left-click dropdown menu anchored below `trigger`.
///
/// `build` is **only invoked while the menu is open**, guaranteeing zero steady-frame allocations.
pub fn vsc_dropdown_menu(
    ui: &mut Ui<'_>,
    trigger: &Response,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    vsc_dropdown_menu_impl(ui, trigger, false, build)
}

/// Renders a left-click `<select>` dropdown list anchored below `trigger` using the Monaco list
/// focus fill (`quickInputList.focusBackground`, e.g. `#297AA0` in Dark 2026 / `#0069CC` in Light 2026)
/// matching `$VSCODE_SRC/src/vs/base/browser/ui/selectBox/selectBoxCustom.css`.
pub fn vsc_select_dropdown_menu(
    ui: &mut Ui<'_>,
    trigger: &Response,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    vsc_dropdown_menu_impl(ui, trigger, true, build)
}

fn vsc_dropdown_menu_impl(
    ui: &mut Ui<'_>,
    trigger: &Response,
    use_list_focus_bg: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let key = MenuKey {
        id: trigger.id(),
        is_dropdown: true,
    };
    let mut opened_now = false;
    if trigger.clicked() {
        let already = MENU_STATE.with(|s| s.borrow().open_key == Some(key));
        if already {
            close_menu_with_hover_refresh(ui);
            return None;
        }
        let r = trigger.rect();
        open_menu_state(key, (r.x, r.y + r.h + 2.0));
        opened_now = true;
    }
    drive_open_menu_impl(ui, key, opened_now, use_list_focus_bg, build)
}

fn open_menu_state(key: MenuKey, anchor: (f32, f32)) {
    MENU_STATE.with(|s| {
        *s.borrow_mut() = FloatingMenuState {
            open_key: Some(key),
            anchor,
            focused_idx: 0,
            open_submenu_idx: None,
            submenu_focused_idx: 0,
            in_submenu: false,
            submenu_pending_idx: None,
            submenu_pending_since: None,
            submenu_close_since: None,
            prev_pointer: Some(anchor),
            last_trigger_rect: None,
            last_menu_rect: None,
            last_submenu_rect: None,
            post_close_hover_pointer: None,
        };
    });
}

fn drive_open_menu(
    ui: &mut Ui<'_>,
    key: MenuKey,
    opened_now: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    drive_open_menu_impl(ui, key, opened_now, false, build)
}

fn drive_open_menu_impl(
    ui: &mut Ui<'_>,
    key: MenuKey,
    opened_now: bool,
    use_list_focus_bg: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let is_open = MENU_STATE.with(|s| s.borrow().open_key == Some(key));
    if !is_open {
        return None;
    }
    let mut builder = VscMenuBuilder::new();
    build(&mut builder);
    let entries = builder.into_entries();
    if entries.is_empty() {
        MENU_STATE.with(|s| *s.borrow_mut() = FloatingMenuState::default());
        return None;
    }

    let mut state = MENU_STATE.with(|s| *s.borrow());
    if opened_now {
        state.focused_idx = first_enabled_index(&entries).unwrap_or(0);
    }

    if !opened_now && ui.input().pressed {
        let inside = ui.pointer().is_some_and(|(px, py)| {
            state.last_menu_rect.is_some_and(|r| r.contains(px, py))
                || state.last_submenu_rect.is_some_and(|r| r.contains(px, py))
        });
        if !inside {
            close_menu_with_hover_refresh(ui);
            return None;
        }
    }

    if let Some(early_exit) = handle_menu_keys(ui, &entries, &mut state) {
        close_menu_with_hover_refresh(ui);
        return early_exit;
    }

    let pointer = ui.pointer();
    let now = ui.elapsed();
    let (out, tel) = VscFloatingMenu::show_overlay_stateful(
        ui,
        state.anchor,
        &entries,
        state.focused_idx,
        state.open_submenu_idx,
        state.submenu_focused_idx,
        state.in_submenu,
        use_list_focus_bg,
    );
    state.last_menu_rect = Some(out.menu_rect);
    state.last_submenu_rect = out.submenu_rect;

    if out.activated_id.is_some() || out.should_close {
        close_menu_with_hover_refresh(ui);
        return out.activated_id;
    }

    update_submenu_hover_state(ui, &entries, &mut state, &tel, pointer, now);
    state.prev_pointer = pointer;
    MENU_STATE.with(|s| *s.borrow_mut() = state);
    None
}

fn update_submenu_hover_state(
    ui: &mut Ui<'_>,
    entries: &[VscMenuEntry],
    state: &mut FloatingMenuState,
    tel: &MenuRenderTelemetry,
    pointer: Option<(f32, f32)>,
    now: Duration,
) {
    let mut repaint_after: Option<Duration> = None;

    if tel.pointer_in_submenu {
        state.in_submenu = true;
        state.submenu_pending_idx = None;
        state.submenu_pending_since = None;
        state.submenu_close_since = None;
        return;
    }

    if let Some(sub_idx) = tel.clicked_submenu_idx {
        state.open_submenu_idx = Some(sub_idx);
        state.submenu_focused_idx = entries
            .get(sub_idx)
            .and_then(|e| match e {
                VscMenuEntry::Submenu { children, .. } => first_enabled_index(children),
                _ => None,
            })
            .unwrap_or(0);
        state.in_submenu = false;
        state.submenu_pending_idx = None;
        state.submenu_pending_since = None;
        state.submenu_close_since = None;
        state.last_trigger_rect = tel.hovered_row_rect;
        ui.request_repaint();
        return;
    }

    let hovered_sub = tel.hovered_idx.filter(|&idx| {
        matches!(entries.get(idx), Some(VscMenuEntry::Submenu { disabled: false, .. }))
    });

    if let Some(sub_idx) = hovered_sub {
        state.submenu_close_since = None;
        if state.open_submenu_idx == Some(sub_idx) {
            state.submenu_pending_idx = None;
            state.submenu_pending_since = None;
            state.last_trigger_rect = tel.hovered_row_rect;
        } else if state.submenu_pending_idx == Some(sub_idx) {
            let since = state.submenu_pending_since.unwrap_or(now);
            let elapsed = now.saturating_sub(since);
            if elapsed >= SUBMENU_HOVER_DELAY {
                state.open_submenu_idx = Some(sub_idx);
                state.submenu_focused_idx = entries
                    .get(sub_idx)
                    .and_then(|e| match e {
                        VscMenuEntry::Submenu { children, .. } => first_enabled_index(children),
                        _ => None,
                    })
                    .unwrap_or(0);
                state.in_submenu = false;
                state.submenu_pending_idx = None;
                state.submenu_pending_since = None;
                state.last_trigger_rect = tel.hovered_row_rect;
                ui.request_repaint();
            } else {
                repaint_after = Some(SUBMENU_HOVER_DELAY - elapsed);
            }
        } else {
            state.submenu_pending_idx = Some(sub_idx);
            state.submenu_pending_since = Some(now);
            repaint_after = Some(SUBMENU_HOVER_DELAY);
        }
    } else if state.open_submenu_idx.is_some() {
        let in_corridor = match (pointer, state.last_submenu_rect) {
            (Some(cur), Some(sub_rect)) => {
                let from_prev = state
                    .prev_pointer
                    .is_some_and(|prev| point_in_safe_triangle(cur, prev, sub_rect));
                let from_trigger = state.last_trigger_rect.is_some_and(|tr| {
                    let apex = if sub_rect.x >= tr.x {
                        (tr.x, tr.y + tr.h * 0.5)
                    } else {
                        (tr.x + tr.w, tr.y + tr.h * 0.5)
                    };
                    point_in_safe_triangle(cur, apex, sub_rect)
                });
                from_prev || from_trigger
            }
            _ => false,
        };
        if in_corridor {
            state.submenu_pending_idx = None;
            state.submenu_pending_since = None;
            let since = state.submenu_close_since.get_or_insert(now);
            let elapsed = now.saturating_sub(*since);
            if elapsed >= SUBMENU_HOVER_DELAY {
                state.open_submenu_idx = None;
                state.in_submenu = false;
                state.submenu_close_since = None;
                state.last_trigger_rect = None;
                ui.request_repaint();
            } else {
                repaint_after = Some(SUBMENU_HOVER_DELAY - elapsed);
            }
        } else if pointer.is_some() {
            state.open_submenu_idx = None;
            state.in_submenu = false;
            state.submenu_pending_idx = None;
            state.submenu_pending_since = None;
            state.submenu_close_since = None;
            state.last_trigger_rect = None;
            ui.request_repaint();
        }
    } else {
        state.submenu_pending_idx = None;
        state.submenu_pending_since = None;
        state.submenu_close_since = None;
    }

    if let Some(delay) = repaint_after {
        ui.request_repaint_after(delay);
    }
}

fn handle_menu_keys(
    ui: &mut Ui<'_>,
    entries: &[VscMenuEntry],
    state: &mut FloatingMenuState,
) -> Option<Option<usize>> {
    if ui.take_key(Key::Escape) {
        if state.in_submenu {
            state.in_submenu = false;
            state.open_submenu_idx = None;
        } else {
            return Some(None);
        }
    }
    if ui.take_key(Key::Down) {
        move_focus(entries, state, 1);
    }
    if ui.take_key(Key::Up) {
        move_focus(entries, state, -1);
    }
    if ui.take_key(Key::Right)
        && !state.in_submenu
        && let Some(VscMenuEntry::Submenu { children, disabled: false, .. }) =
            entries.get(state.focused_idx)
    {
        state.open_submenu_idx = Some(state.focused_idx);
        state.submenu_focused_idx = first_enabled_index(children).unwrap_or(0);
        state.in_submenu = true;
    }
    if ui.take_key(Key::Left) && state.in_submenu {
        state.in_submenu = false;
        state.open_submenu_idx = None;
    }
    if ui.take_key(Key::Enter) {
        return activate_focused(entries, state);
    }
    None
}

fn move_focus(entries: &[VscMenuEntry], state: &mut FloatingMenuState, dir: isize) {
    if state.in_submenu
        && let Some(sub_idx) = state.open_submenu_idx
        && let Some(VscMenuEntry::Submenu { children, .. }) = entries.get(sub_idx)
    {
        state.submenu_focused_idx = step_enabled(children, state.submenu_focused_idx, dir);
    } else {
        state.focused_idx = step_enabled(entries, state.focused_idx, dir);
    }
}

fn activate_focused(
    entries: &[VscMenuEntry],
    state: &mut FloatingMenuState,
) -> Option<Option<usize>> {
    if state.in_submenu
        && let Some(sub_idx) = state.open_submenu_idx
        && let Some(VscMenuEntry::Submenu { children, .. }) = entries.get(sub_idx)
        && let Some(VscMenuEntry::Item { id, disabled: false, .. }) =
            children.get(state.submenu_focused_idx)
    {
        return Some(Some(*id));
    }
    match entries.get(state.focused_idx) {
        Some(VscMenuEntry::Item { id, disabled: false, .. }) => Some(Some(*id)),
        Some(VscMenuEntry::Submenu { children, disabled: false, .. }) => {
            state.open_submenu_idx = Some(state.focused_idx);
            state.submenu_focused_idx = first_enabled_index(children).unwrap_or(0);
            state.in_submenu = true;
            None
        }
        _ => None,
    }
}

fn is_enabled(entry: &VscMenuEntry) -> bool {
    match entry {
        VscMenuEntry::Separator => false,
        VscMenuEntry::Item { disabled, .. } | VscMenuEntry::Submenu { disabled, .. } => !disabled,
    }
}

fn first_enabled_index(entries: &[VscMenuEntry]) -> Option<usize> {
    entries.iter().position(is_enabled)
}

fn step_enabled(entries: &[VscMenuEntry], cur: usize, dir: isize) -> usize {
    if entries.is_empty() {
        return 0;
    }
    let len = entries.len() as isize;
    let mut idx = cur as isize;
    for _ in 0..entries.len() {
        idx = (idx + dir).rem_euclid(len);
        if is_enabled(&entries[idx as usize]) {
            return idx as usize;
        }
    }
    cur
}
