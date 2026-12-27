//! Per-item Status Bar visibility state (`MenuId.StatusBarContext` / `StatusBarItemVisibility`,
//! `ADR-0009` Decision B).
//!
//! Zero heap allocations on settled frames: stores copyable `[bool; StatusBarItemId::ALL.len()]` flags in a thread-local
//! `Cell`.

use std::cell::Cell;

/// Canonical Status Bar items matching upstream VS Code `1.151.1` `StatusBarContext`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum StatusBarItemId {
    /// Remote / Host indicator.
    RemoteHost = 0,
    /// Problems error/warning counter.
    Problems = 1,
    /// Screen Reader Mode badge.
    ScreenReaderMode = 2,
    /// `Ln X, Col Y` cursor / selection indicator.
    EditorSelection = 3,
    /// `Spaces: N` / `Tab Size: N` indentation indicator.
    EditorIndentation = 4,
    /// File encoding indicator (`UTF-8`, etc.).
    EditorEncoding = 5,
    /// Line ending indicator (`LF` / `CRLF`).
    EditorEndOfLine = 6,
    /// Language status indicator.
    EditorLanguageStatus = 7,
    /// Active language mode indicator.
    EditorLanguage = 8,
    /// Notifications bell indicator.
    Notifications = 9,
    /// First SCM provider command (checkout).
    Checkout = 10,
    /// Git blame attribution.
    Blame = 11,
    /// Second SCM provider command (publish or sync).
    Sync = 12,
}

impl StatusBarItemId {
    /// All canonical Status Bar items in VS Code menu order.
    pub const ALL: [Self; 13] = [
        Self::RemoteHost,
        Self::Checkout,
        Self::Sync,
        Self::Problems,
        Self::Blame,
        Self::ScreenReaderMode,
        Self::EditorSelection,
        Self::EditorIndentation,
        Self::EditorEncoding,
        Self::EditorEndOfLine,
        Self::EditorLanguageStatus,
        Self::EditorLanguage,
        Self::Notifications,
    ];

    /// Parses a `statusBarContext.*` command ID from `ref-menus.json` into [`StatusBarItemId`].
    #[must_use]
    pub fn from_command_id(cmd_id: &str) -> Option<Self> {
        match cmd_id {
            "statusBarContext.remote.host" => Some(Self::RemoteHost),
            "statusBarContext.problems" => Some(Self::Problems),
            "statusBarContext.screen.reader.mode" => Some(Self::ScreenReaderMode),
            "statusBarContext.editor.selection" => Some(Self::EditorSelection),
            "statusBarContext.editor.indentation" => Some(Self::EditorIndentation),
            "statusBarContext.editor.encoding" => Some(Self::EditorEncoding),
            "statusBarContext.editor.end.of.line" => Some(Self::EditorEndOfLine),
            "statusBarContext.editor.language.status" => Some(Self::EditorLanguageStatus),
            "statusBarContext.editor.language" => Some(Self::EditorLanguage),
            "statusBarContext.notifications" => Some(Self::Notifications),
            "status.scm.1" => Some(Self::Sync),
            "status.scm.0" => Some(Self::Checkout),
            "git.blame" => Some(Self::Blame),
            _ => None,
        }
    }

    /// Upstream VS Code `command_id` or contributed item ID.
    #[must_use]
    pub const fn command_id(self) -> &'static str {
        match self {
            Self::RemoteHost => "statusBarContext.remote.host",
            Self::Problems => "statusBarContext.problems",
            Self::ScreenReaderMode => "statusBarContext.screen.reader.mode",
            Self::EditorSelection => "statusBarContext.editor.selection",
            Self::EditorIndentation => "statusBarContext.editor.indentation",
            Self::EditorEncoding => "statusBarContext.editor.encoding",
            Self::EditorEndOfLine => "statusBarContext.editor.end.of.line",
            Self::EditorLanguageStatus => "statusBarContext.editor.language.status",
            Self::EditorLanguage => "statusBarContext.editor.language",
            Self::Sync => "status.scm.1",
            Self::Checkout => "status.scm.0",
            Self::Blame => "git.blame",
            Self::Notifications => "statusBarContext.notifications",
        }
    }
}

/// Copyable per-item visibility snapshot (all items visible by default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusBarItemVisibility {
    visible: [bool; StatusBarItemId::ALL.len()],
}

impl Default for StatusBarItemVisibility {
    fn default() -> Self {
        Self { visible: [true; StatusBarItemId::ALL.len()] }
    }
}

impl StatusBarItemVisibility {
    /// Returns whether `item` is currently visible in the Status Bar.
    #[inline]
    #[must_use]
    pub const fn is_visible(self, item: StatusBarItemId) -> bool {
        self.visible[item as usize]
    }

    /// Toggles visibility of `item`.
    #[inline]
    pub fn toggle(&mut self, item: StatusBarItemId) {
        let i = item as usize;
        self.visible[i] = !self.visible[i];
    }

    /// Sets visibility of `item`.
    #[inline]
    pub fn set_visible(&mut self, item: StatusBarItemId, visible: bool) {
        self.visible[item as usize] = visible;
    }
}

thread_local! {
    static SB_VISIBILITY: Cell<StatusBarItemVisibility> = Cell::new(StatusBarItemVisibility::default());
}

/// Returns the current thread-local [`StatusBarItemVisibility`] snapshot (zero alloc).
#[inline]
#[must_use]
pub fn status_bar_item_visibility() -> StatusBarItemVisibility {
    SB_VISIBILITY.with(Cell::get)
}

/// Toggles visibility of a single Status Bar item.
#[inline]
pub fn toggle_status_bar_item(item: StatusBarItemId) {
    SB_VISIBILITY.with(|c| {
        let mut vis = c.get();
        vis.toggle(item);
        c.set(vis);
    });
}

/// Resets all Status Bar items back to visible (for deterministic tests).
#[inline]
pub fn reset_status_bar_item_visibility() {
    SB_VISIBILITY.with(|c| c.set(StatusBarItemVisibility::default()));
}

#[test]
fn contributed_items_toggle_independently() {
    let mut items = StatusBarItemVisibility::default();
    for item in StatusBarItemId::ALL {
        assert_eq!(StatusBarItemId::from_command_id(item.command_id()), Some(item));
        items.toggle(item);
        for other in StatusBarItemId::ALL {
            assert_eq!(items.is_visible(other), item != other);
        }
        items.toggle(item);
    }
}
