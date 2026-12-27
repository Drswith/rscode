//! VS Code `1.151.1` floating menu primitive built strictly on `ui.overlay` / `ui.container`.
//!
//! Ported from:
//! - `$VSCODE_SRC/src/vs/base/browser/ui/menu/menu.ts` (`.monaco-menu`, `24px` rows, `4px 0`
//!   vertical padding, `1px` full-bleed separator with `5px 0` margin, `.mouse-navigation`)
//! - `$VSCODE_SRC/src/vs/base/browser/ui/menu/menubar.css`
//! - `$VSCODE_SRC/src/vs/workbench/contrib/modernUI/browser/media/frostedGlass.css` (`92%` fallback menu
//!   backdrop tint in Modern UI; opaque `menu.background` in Classic)

mod builder;
pub(crate) mod dropdown;
pub(crate) mod glass;
mod metrics;
mod outline;
mod render;
mod shadow;
mod state;
#[cfg(target_os = "macos")]
mod system_font;

use cpui::{Rect, Response, Ui};

use crate::focus_zone::{FocusZone, current_focus_zone};

pub use builder::{MenuItemHandle, VscMenuBuilder, VscMenuEntry, floating_menu_check_gutter_rect};
pub(crate) use metrics::text_width;
pub use render::{VscFloatingMenu, VscFloatingMenuOutput};
pub(crate) use state::record_close_hover_pointer;
pub use state::{
    SUBMENU_HOVER_DELAY, active_menu_rect, active_submenu_rect,
    clear_post_menu_close_hover_pointer, is_context_menu_open, point_in_safe_triangle,
    post_menu_close_hover_pointer, reset_floating_menu_state,
};
#[cfg(target_os = "macos")]
pub(crate) use system_font::preload_system_font;

use state::{
    FloatingMenuState, MENU_STATE, MenuKey, close_menu_with_hover_refresh, handle_menu_keys,
    open_menu_state, update_submenu_hover_state,
};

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
    let text_focus = (target.secondary_clicked() || extra_secondary_click)
        && inherits_editor_focus(target.rect(), current_focus_zone());
    pointer_context_menu(ui, target, extra_secondary_click, text_focus, build)
}

// toolbar.ts:222 prevents secondary actions taking focus from the editor.
// shortcut: identify title controls by their bounds until chrome passes focus explicitly.
fn inherits_editor_focus(r: Rect, zone: FocusZone) -> bool {
    zone == FocusZone::Editor && r.y >= 0.0 && r.h > 0.0 && r.y + r.h <= super::TITLE_BAR_HEIGHT
}

pub(crate) fn pointer_context_menu(
    ui: &mut Ui<'_>,
    target: &Response,
    extra_secondary_click: bool,
    text_focus: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let r = target.rect();
    let anchor = ui.pointer().unwrap_or((r.x, r.y + r.h));
    context_menu_at(ui, target, extra_secondary_click, anchor, text_focus, build)
}

// compositeBarActions.ts:681–688 anchors actions at the bottom center of the item.
pub(crate) fn composite_item_menu(
    ui: &mut Ui<'_>,
    target: &Response,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let r = glass::action_rect(target.rect());
    let anchor = metrics::composite_anchor(r, super::VscPalette::current().modern_ui);
    context_menu_at(ui, target, false, anchor, false, build)
}

fn context_menu_at(
    ui: &mut Ui<'_>,
    target: &Response,
    extra_secondary_click: bool,
    anchor: (f32, f32),
    text_focus: bool,
    build: impl FnOnce(&mut VscMenuBuilder),
) -> Option<usize> {
    let key = MenuKey {
        id: target.id(),
        is_dropdown: false,
    };
    let mut opened_now = false;
    if target.secondary_clicked() || extra_secondary_click {
        open_menu_state(key, anchor, text_focus);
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
        // contextview.ts:292–302 uses the element box, with no mouse clearance.
        let anchor = if use_list_focus_bg {
            (r.x, r.bottom())
        } else {
            dropdown::anchor(r)
        };
        open_menu_state(key, anchor, false);
        if !use_list_focus_bg && super::VscPalette::current().modern_ui {
            glass::request_dropdown_capture(ui);
        }
        opened_now = true;
    }
    drive_open_menu_impl(ui, key, opened_now, use_list_focus_bg, build)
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
        // menu.ts:1851–1855. Keyboard focus can also originate outside the menu.
        let input = ui.input();
        if input.pressed {
            state::set_focus_visible_modality(false);
        } else if !input.keys.is_empty() || !input.shortcuts.is_empty() {
            state::set_focus_visible_modality(true);
        }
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
    let (out, tel) = VscFloatingMenu::render(ui, &entries, &state, use_list_focus_bg);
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

#[test]
fn only_title_controls_inherit_editor_focus() {
    let mut rect = Rect::new(0.0, 0.0, 100.0, super::TITLE_BAR_HEIGHT);
    assert!(inherits_editor_focus(rect, FocusZone::Editor));
    assert!(!inherits_editor_focus(rect, FocusZone::Explorer));
    rect.y += rect.h;
    assert!(!inherits_editor_focus(rect, FocusZone::Editor));
}
