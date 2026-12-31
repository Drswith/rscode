//! actionbar.ts keeps one tab stop per toolbar. Navigate the last complete layout
//! before dispatching shortcuts, then validate the target against this frame.
use super::{ACTIONS, floating_menu};
use crate::vsc_ui::{VscPalette, select};
use cpui::{Id, Key, Place, Rect, Response, Side, Style, Ui};

/// Visit the completed frame's keyboard targets in paint order from the root UI.
pub fn inspect_toolbar_bounds(ui: &mut Ui<'_>, mut visit: impl FnMut(&'static str, Rect)) {
    ui.local_mut("toolbar-actions", super::Actions::default, |state| {
        for bar in &state.nav.bars {
            for &(_, rect) in &bar.items {
                visit(bar.group, rect);
            }
        }
    });
}

fn menu_open() -> bool {
    floating_menu::active_menu_rect().is_some() || select::dropdown_open()
}

#[derive(Default)]
pub(super) struct Navigation {
    bars: Vec<Bar>,
    drawn: Option<usize>,
    pub(super) focus: Option<(&'static str, Id)>,
    opener: Option<(&'static str, Id)>,
    activated: Option<Id>,
    pending_space: Option<Id>,
}

struct Bar {
    group: &'static str,
    vertical: bool,
    items: Vec<(Id, Rect)>,
    last: Id,
}

impl Bar {
    fn stop(&self) -> Id {
        if self.items.iter().any(|(id, _)| *id == self.last) {
            self.last
        } else {
            self.items[0].0
        }
    }
}

impl Navigation {
    pub(super) fn begin(&mut self, ui: &Ui<'_>) {
        self.drawn = Some(0);
        let input = ui.input();
        if !ui.window_focused() || input.pressed || input.secondary || input.middle_pressed {
            self.focus = None;
            self.opener = None;
        }
        self.activated = self.pending_space.take().filter(|id| {
            !menu_open() && self.focus.is_some_and(|(_, current)| *id == current)
        });
    }

    // A scoped toolbar may have no focused action until the first Tab.
    pub(super) fn overlay(&mut self, group: &'static str, open: bool) {
        if open {
            if self.focus.is_some_and(|(bar, _)| bar != group) {
                self.opener = self.focus.take();
            }
        } else if let Some(opener) = self.opener.take()
            && self.focus.is_none_or(|(bar, _)| bar == group)
        {
            self.focus = Some(opener);
        }
    }

    fn register(&mut self, group: &'static str, vertical: bool, id: Id, rect: Rect) {
        // Isolated widget hosts have no workbench frame to collect the registrations.
        let Some(drawn) = self.drawn.as_mut() else {
            return;
        };
        // Reuse the vectors in paint order, including when a view is inserted or removed.
        let index = self
            .bars
            .iter()
            .position(|b| b.group == group)
            .unwrap_or_else(|| {
                self.bars.push(Bar {
                    group,
                    vertical,
                    items: Vec::new(),
                    last: id,
                });
                self.bars.len() - 1
            });
        let bar = if index >= *drawn {
            self.bars.swap(index, *drawn);
            let bar = &mut self.bars[*drawn];
            *drawn += 1;
            bar.items.clear();
            bar.vertical = vertical;
            bar
        } else {
            &mut self.bars[index]
        };
        bar.items.push((id, rect));
        if self.focus == Some((group, id)) {
            bar.last = id;
        }
    }

    fn current(&self) -> Option<(usize, usize)> {
        let (group, focus) = self.focus?;
        let i = self.bars.iter().position(|b| b.group == group)?;
        let j = self.bars[i].items.iter().position(|&(id, _)| id == focus)?;
        Some((i, j))
    }

    fn step(&mut self, ui: &mut Ui<'_>, allow_tab: bool, scope: Option<&str>) -> bool {
        if !ui.window_focused() || menu_open() {
            return false;
        }
        let mut current = self.current();
        if let Some(group) = scope
            && current.is_some_and(|(i, _)| self.bars[i].group != group)
        {
            self.focus = None;
            current = None;
        }
        let input = ui.input();
        if input.command
            || input
                .shortcuts
                .iter()
                .any(|s| s.mods.alt || s.mods.ctrl || s.mods.cmd)
        {
            return false;
        }
        if input.keys.contains(&Key::Tab) && (current.is_some() || allow_tab) {
            let backwards = input.shift;
            let mut bars = self.bars.iter().enumerate().filter(|(i, b)| {
                scope.is_none_or(|group| group == b.group)
                    && current.is_none_or(|(from, _)| if backwards { *i < from } else { *i > from })
            });
            let next = if backwards {
                bars.next_back()
            } else {
                bars.next()
            };
            self.focus = next.map(|(_, b)| (b.group, b.stop()));
            if self.focus.is_none() {
                return false;
            }
            ui.clear_focus();
            return ui.take_key(Key::Tab);
        }
        let Some((i, j)) = current else { return false };
        let bar = &self.bars[i];
        let (prev, next) = if bar.vertical {
            (Key::Up, Key::Down)
        } else {
            (Key::Left, Key::Right)
        };
        let n = bar.items.len();
        if ui.take_key(Key::Escape) {
            self.focus = None;
        } else if ui.take_key(Key::Space) {
            // take_key leaves committed text intact. Open the destination on a clean frame.
            self.pending_space = Some(bar.items[j].0);
            ui.request_repaint();
        } else if ui.take_key(Key::Enter) {
            self.activated = Some(bar.items[j].0);
        } else {
            let Some(key) = [prev, next, Key::Home, Key::End]
                .into_iter()
                .find(|&key| ui.take_key(key))
            else {
                return false;
            };
            let key = match key {
                Key::Left => Key::Up,
                Key::Right => Key::Down,
                key => key,
            };
            let index = crate::focus_zone::list_index(key, j, n, 1, true);
            self.focus = Some((bar.group, bar.items[index].0));
        }
        true
    }

    pub(super) fn finish(&mut self, ui: &mut Ui<'_>, picker_open: bool) {
        self.bars.truncate(self.drawn.take().unwrap_or_default());
        let Some((i, j)) = self.current() else {
            self.focus = None;
            return;
        };
        if !picker_open && !menu_open() {
            let r = self.bars[i].items[j].1;
            // A sized overlay absorbs the next mouse press. Keep only its paint child sized.
            ui.overlay(Place::Edge(Side::Left))
                .size(0, 0)
                .children(|ui| {
                    ui.container(
                        Style::row()
                            .absolute()
                            .left(r.x)
                            .top(r.y)
                            .size(r.w, r.h)
                            .border(1, VscPalette::current().focus_border),
                    );
                });
        }
    }
}

pub(crate) fn navigate(ui: &mut Ui<'_>, allow_tab: bool) -> bool {
    ACTIONS.with_borrow_mut(|s| s.nav.step(ui, allow_tab, None))
}

pub(crate) fn navigate_in(ui: &mut Ui<'_>, allow_tab: bool, group: &'static str) -> bool {
    ACTIONS.with_borrow_mut(|s| s.nav.step(ui, allow_tab, Some(group)))
}

pub(crate) fn focus_group(group: &'static str) -> bool {
    ACTIONS.with_borrow_mut(|s| {
        if let Some(bar) = s.nav.bars.iter().find(|b| b.group == group) {
            s.nav.focus = Some((group, bar.stop()));
            true
        } else {
            false
        }
    })
}

pub(crate) fn blur() {
    ACTIONS.with_borrow_mut(|s| s.nav.focus = None);
}

pub(crate) fn keyboard_focus() -> Option<Id> {
    ACTIONS.with_borrow(|s| s.nav.focus.map(|(_, id)| id))
}

pub(crate) fn focused_group() -> Option<&'static str> {
    ACTIONS.with_borrow(|s| s.nav.focus.map(|(group, _)| group))
}

pub(crate) fn keyboard_activated(id: Id) -> bool {
    ACTIONS.with_borrow(|s| s.nav.activated == Some(id))
}

pub(crate) fn button(
    _ui: &mut Ui<'_>,
    resp: &Response,
    group: &'static str,
    enabled: bool,
) -> bool {
    register(resp, group, enabled, false)
}

pub(crate) fn vertical_button(
    _ui: &mut Ui<'_>,
    resp: &Response,
    group: &'static str,
    enabled: bool,
) -> bool {
    register(resp, group, enabled, true)
}

fn register(resp: &Response, group: &'static str, enabled: bool, vertical: bool) -> bool {
    if !enabled {
        return false;
    }
    ACTIONS.with_borrow_mut(|s| s.nav.register(group, vertical, resp.id(), resp.rect()));
    resp.clicked() || keyboard_activated(resp.id())
}

#[cfg(test)]
mod tests;
