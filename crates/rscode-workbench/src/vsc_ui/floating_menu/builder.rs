//! Entry definitions and zero-alloc-when-closed builder for [`super::VscFloatingMenu`].
//!
//! Ported from `$VSCODE_SRC/src/vs/base/browser/ui/menu/menu.ts`.

use cpui::Rect;

use super::super::{FLOATING_MENU_CHECK_GUTTER_WIDTH, FLOATING_MENU_ROW_PAD_X};

/// Single entry inside a [`super::VscFloatingMenu`].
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
        /// Whether to draw a checkmark inside the left `26px` gutter.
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

/// Computes the exact left `26px` check/icon gutter rect inside a menu `row_rect`.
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

/// Zero-alloc-when-closed builder passed to [`super::vsc_context_menu`] and
/// [`super::vsc_dropdown_menu`].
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
        if child.entries.is_empty() {
            return;
        }
        self.next_id = child.next_id;
        self.entries.push(VscMenuEntry::Submenu {
            label: label.into(),
            disabled: false,
            children: child.into_entries(),
        });
    }

    /// Consumes the builder and returns the collected entries.
    #[must_use]
    pub fn into_entries(mut self) -> Vec<VscMenuEntry> {
        // menu.ts:1464 — filtering a group can leave a trailing separator.
        if matches!(self.entries.last(), Some(VscMenuEntry::Separator)) {
            self.entries.pop();
        }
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

    /// Marks the item as checked (renders `✓` inside the left `26px` gutter).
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

    /// Marks the item with destructive danger semantics (note: VS Code `menu.ts` renders all
    /// enabled menu labels in `menu.foreground`, preserved by `render.rs`).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_menus_with_no_visible_actions_do_not_consume_a_row_or_id() {
        let mut menu = VscMenuBuilder::new();
        menu.item("First");
        menu.separator();
        menu.submenu("Outer", |child| {
            child.submenu("Filtered", |empty| empty.separator());
        });
        menu.separator();
        assert_eq!(menu.item("Last").id(), 1);
        assert!(matches!(menu.into_entries().as_slice(), [
            VscMenuEntry::Item { .. }, VscMenuEntry::Separator, VscMenuEntry::Item { .. }
        ]));
    }

    #[test]
    fn filtered_groups_leave_no_trailing_separators() {
        let mut menu = VscMenuBuilder::new();
        menu.submenu("Group", |sub| {
            sub.item("Action");
            sub.separator();
        });
        menu.separator();
        assert!(matches!(menu.into_entries().as_slice(),
            [VscMenuEntry::Submenu { children, .. }] if children.len() == 1));
    }
}
