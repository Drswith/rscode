//! Submenu hover delay, Safe-Triangle corridor tracking, and keyboard navigation state machine
//! for [`super::VscFloatingMenu`].
//!
//! Ported from `$VSCODE_SRC/src/vs/base/browser/ui/menu/menu.ts` (safe-triangle submenu delay
//! and `:focus-visible` keyboard-vs-pointer focus distinction).

use std::cell::{Cell, RefCell};
use std::time::Duration;

use cpui::{Id, Key, Rect, Ui};

use super::builder::VscMenuEntry;
use super::render::MenuRenderTelemetry;

/// Submenu hover open delay and safe-triangle grace period (`250ms`, `ADR-0008` Decision C).
pub const SUBMENU_HOVER_DELAY: Duration = Duration::from_millis(250);

/// Returns `true` when pointer `p` lies inside the triangular Safe-Triangle diagonal corridor
/// formed by `apex` (the previous pointer position) and the facing vertical edge of `sub_rect`.
#[inline]
#[must_use]
pub fn point_in_safe_triangle(p: (f32, f32), apex: (f32, f32), sub_rect: Rect) -> bool {
    let (v1, v2) = if sub_rect.x >= apex.0 {
        (
            (sub_rect.x, sub_rect.y),
            (sub_rect.x, sub_rect.y + sub_rect.h),
        )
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MenuKey {
    pub(super) id: Id,
    pub(super) is_dropdown: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct FloatingMenuState {
    pub(super) open_key: Option<MenuKey>,
    pub(super) anchor: Rect,
    pub(super) horizontal: bool,
    pub(super) pointer_cursor: bool,
    pub(super) keys: Option<[bool; 8]>,
    pub(super) focused_idx: usize,
    /// `true` only after keyboard arrow navigation (`menu.ts` `.mouse-navigation` prevents
    /// simultaneous keyboard focus fill + pointer hover fill when opened via mouse click).
    pub(super) keyboard_nav: bool,
    /// `true` when Chromium's `:focus-visible` modality is active (e.g. menu opened after `Escape`
    /// or `Enter` without an intervening primary mouse click), drawing the `1px` `focusBorder`
    /// outline on the hovered/focused row in Modern UI (`menu.ts:1852`).
    pub(super) focus_visible: bool,
    pub(super) open_submenu_idx: Option<usize>,
    pub(super) submenu_focused_idx: usize,
    pub(super) in_submenu: bool,
    pub(super) submenu_pending_idx: Option<usize>,
    pub(super) submenu_pending_since: Option<Duration>,
    pub(super) submenu_close_since: Option<Duration>,
    pub(super) prev_pointer: Option<(f32, f32)>,
    pub(super) last_trigger_rect: Option<Rect>,
    pub(super) last_menu_rect: Option<Rect>,
    pub(super) last_submenu_rect: Option<Rect>,
    /// Stationary pointer position recorded when a menu closes, consumed on the next frame
    /// so occluded controls immediately recover hover state (matching Chromium post-layout mousemove).
    pub(super) post_close_hover_pointer: Option<(f32, f32)>,
}

thread_local! {
    pub(super) static MENU_STATE: RefCell<FloatingMenuState> = RefCell::new(FloatingMenuState::default());
    static FOCUS_VISIBLE_MODALITY: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn set_focus_visible_modality(active: bool) {
    FOCUS_VISIBLE_MODALITY.with(|c| c.set(active));
}

pub(crate) fn record_close_hover_pointer(ptr: Option<(f32, f32)>) {
    MENU_STATE.with(|s| {
        s.borrow_mut().post_close_hover_pointer = ptr;
    });
}

/// Clears any open floating menu state (useful in isolated headless tests).
pub fn reset_floating_menu_state() {
    MENU_STATE.with(|s| *s.borrow_mut() = FloatingMenuState::default());
    FOCUS_VISIBLE_MODALITY.with(|c| c.set(false));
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

pub(super) fn close_menu_with_hover_refresh(ui: &mut Ui<'_>) {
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

/// Returns `true` when the context menu attached to `target_id` is currently open.
#[must_use]
pub fn is_context_menu_open(target_id: Id) -> bool {
    MENU_STATE.with(|s| {
        s.borrow().open_key
            == Some(MenuKey {
                id: target_id,
                is_dropdown: false,
            })
    })
}

pub(super) fn open_menu_state(key: MenuKey, anchor: Rect, text_focus: bool) {
    MENU_STATE.with(|s| {
        *s.borrow_mut() = FloatingMenuState {
            open_key: Some(key),
            anchor,
            focused_idx: usize::MAX,
            focus_visible: text_focus || FOCUS_VISIBLE_MODALITY.with(Cell::get),
            submenu_focused_idx: usize::MAX,
            prev_pointer: Some((anchor.x, anchor.y)),
            ..FloatingMenuState::default()
        };
    });
}

pub(super) fn update_submenu_hover_state(
    ui: &mut Ui<'_>,
    entries: &[VscMenuEntry],
    state: &mut FloatingMenuState,
    tel: &MenuRenderTelemetry,
    pointer: Option<(f32, f32)>,
    now: Duration,
) {
    let mut repaint_after: Option<Duration> = None;

    if tel.pointer_in_submenu {
        state.submenu_focused_idx = tel.child_hovered.unwrap_or(usize::MAX);
        state.in_submenu = true;
        state.submenu_pending_idx = None;
        state.submenu_pending_since = None;
        state.submenu_close_since = None;
        return;
    }

    if let Some(idx) = tel.hovered_idx {
        state.focused_idx = idx;
        state.in_submenu = false;
    }
    if let Some(sub_idx) = tel.clicked_submenu_idx {
        state.open_submenu_idx = Some(sub_idx);
        state.submenu_focused_idx = usize::MAX;
        state.in_submenu = false;
        state.submenu_pending_idx = None;
        state.submenu_pending_since = None;
        state.submenu_close_since = None;
        state.last_trigger_rect = tel.hovered_row_rect;
        ui.request_repaint();
        return;
    }

    let hovered_sub = tel.hovered_idx.filter(|&idx| {
        matches!(
            entries.get(idx),
            Some(VscMenuEntry::Submenu {
                disabled: false,
                ..
            })
        )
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
                state.submenu_focused_idx = usize::MAX;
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

pub(super) fn menu_keys(ui: &mut Ui<'_>) -> [bool; 8] {
    [
        Key::Escape,
        Key::Down,
        Key::Up,
        Key::Right,
        Key::Left,
        Key::Enter,
        Key::Home,
        Key::End,
    ]
    .map(|key| {
        let pressed = ui.take_key(key);
        // menu.ts triggerKeys includes Space on macOS.
        (key == Key::Enter && cfg!(target_os = "macos") && ui.take_key(Key::Space)) || pressed
    })
}

pub(super) fn handle_menu_keys(
    ui: &mut Ui<'_>,
    entries: &[VscMenuEntry],
    state: &mut FloatingMenuState,
) -> Option<Option<usize>> {
    let keys = state.keys.take().unwrap_or_else(|| menu_keys(ui));
    if !keys.contains(&true) {
        return None;
    }
    state.submenu_pending_idx = None;
    state.submenu_pending_since = None;
    state.submenu_close_since = None;
    let [escape, down, up, right, left, enter, home, end] = keys;
    if escape || left {
        if let Some(parent) = state.open_submenu_idx.take() {
            state.focused_idx = parent;
            state.keyboard_nav = true;
            state.in_submenu = false;
            return None;
        }
        if escape {
            set_focus_visible_modality(true);
            return Some(None);
        }
    }
    if down || up || home || end {
        state.keyboard_nav = true;
        if !state.in_submenu {
            state.open_submenu_idx = None;
        }
        if home || end {
            if state.in_submenu {
                state.submenu_focused_idx = usize::MAX;
            } else {
                state.focused_idx = usize::MAX;
            }
        }
        move_focus(entries, state, if up || end { -1 } else { 1 });
    }
    if right
        && !state.in_submenu
        && let Some(VscMenuEntry::Submenu {
            children,
            disabled: false,
            ..
        }) = entries.get(state.focused_idx)
    {
        state.keyboard_nav = true;
        state.open_submenu_idx = Some(state.focused_idx);
        state.submenu_focused_idx = first_enabled_index(children).unwrap_or(usize::MAX);
        state.in_submenu = true;
    }
    if enter {
        state.keyboard_nav = true;
        set_focus_visible_modality(true);
        return activate_focused(entries, state);
    }
    None
}

fn move_focus(entries: &[VscMenuEntry], state: &mut FloatingMenuState, dir: isize) {
    let (rows, index) = if state.in_submenu
        && let Some(sub_idx) = state.open_submenu_idx
        && let Some(VscMenuEntry::Submenu { children, .. }) = entries.get(sub_idx)
    {
        (children.as_slice(), &mut state.submenu_focused_idx)
    } else {
        (entries, &mut state.focused_idx)
    };
    *index = if *index < rows.len() {
        step_enabled(rows, *index, dir)
    } else if dir >= 0 {
        first_enabled_index(rows).unwrap_or(usize::MAX)
    } else {
        rows.iter().rposition(is_enabled).unwrap_or(usize::MAX)
    };
}

fn activate_focused(
    entries: &[VscMenuEntry],
    state: &mut FloatingMenuState,
) -> Option<Option<usize>> {
    if state.in_submenu
        && let Some(sub_idx) = state.open_submenu_idx
        && let Some(VscMenuEntry::Submenu { children, .. }) = entries.get(sub_idx)
        && let Some(VscMenuEntry::Item {
            id,
            disabled: false,
            ..
        }) = children.get(state.submenu_focused_idx)
    {
        return Some(Some(*id));
    }
    match entries.get(state.focused_idx) {
        Some(VscMenuEntry::Item {
            id,
            disabled: false,
            ..
        }) => Some(Some(*id)),
        Some(VscMenuEntry::Submenu {
            children,
            disabled: false,
            ..
        }) => {
            state.open_submenu_idx = Some(state.focused_idx);
            state.submenu_focused_idx = first_enabled_index(children).unwrap_or(usize::MAX);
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

pub(super) fn first_enabled_index(entries: &[VscMenuEntry]) -> Option<usize> {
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
