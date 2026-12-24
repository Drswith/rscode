//! Recursive editor group split tree, preview/pinned tabs, and seeded Explorer entries.

use std::path::PathBuf;

use rscode_core::LineEnding;
use rscode_syntax::LanguageId;

/// Orientation of a split divider between two child editor group subtrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAxis {
    /// Side-by-side panes separated by a vertical divider.
    Horizontal,
    /// Stacked panes separated by a horizontal divider.
    Vertical,
}

/// Lightweight semantic highlight role used for pure-CPU code preview lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewTokenKind {
    /// Plain identifier or punctuation.
    Plain,
    /// Code comment (`#6A9955` / `#008000`).
    Comment,
    /// Language keyword (`#569CD6` / `#0000FF`).
    Keyword,
    /// String literal (`#CE9178` / `#A31515`).
    String,
    /// Numeric literal (`#B5CEA8` / `#098658`).
    Number,
    /// Function or method name (`#DCDCAA` / `#795E26`).
    Function,
    /// Type or struct name (`#4EC9B0` / `#267F99`).
    Type,
}

/// A single styled token run in a preview editor line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewSpan {
    /// Literal UTF-8 text segment.
    pub text: String,
    /// Semantic token role mapped against the active theme palette.
    pub kind: PreviewTokenKind,
}

/// Symbol entry shown in `@` Quick Outline and breadcrumbs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineSymbol {
    /// Display name (e.g. `"WorkbenchApp"` or `"render_six_zones"`).
    pub name: String,
    /// Codicon name (e.g. `"symbol-struct"` or `"symbol-function"`).
    pub kind_codicon: &'static str,
    /// 1-based target line number in the document.
    pub line: u32,
}

/// Seeded workspace file descriptor backing Explorer, `Cmd+P`, `@`, and preview rendering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceFileEntry {
    /// Workspace-relative file path.
    pub rel_path: PathBuf,
    /// Basename shown in Explorer and tabs.
    pub name: String,
    /// Folder depth under workspace root (`0` = root).
    pub depth: u16,
    /// Detected language ID.
    pub language: LanguageId,
    /// Line-ending convention.
    pub line_ending: LineEnding,
    /// Breadcrumb trail components.
    pub breadcrumbs: Vec<String>,
    /// Outline symbols for `@` Quick Input.
    pub symbols: Vec<OutlineSymbol>,
    /// Highlighted preview lines.
    pub lines: Vec<Vec<PreviewSpan>>,
}

/// Seeded Explorer row (directory or file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerNode {
    /// Unique node ID.
    pub id: u64,
    /// Folder or file name.
    pub name: String,
    /// Workspace-relative path.
    pub rel_path: PathBuf,
    /// Depth from workspace root.
    pub depth: u16,
    /// Whether this node is a directory.
    pub is_dir: bool,
    /// Whether this directory is expanded.
    pub expanded: bool,
}

/// Content kind displayed inside an [`EditorTab`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabKind {
    /// Regular editable text document backed by a `TextBuffer`.
    #[default]
    Text,
    /// Pure-CPU side-by-side or inline Diff editor backed by `WorkbenchApp::diff_tabs[diff_id]`.
    Diff {
        /// Identifier inside `WorkbenchApp::diff_tabs`.
        diff_id: u64,
    },
    /// Zero-WebView pure-CPU Markdown live preview backed by `WorkbenchApp::preview`.
    MarkdownPreview,
    /// Zero-WebView pure-CPU SVG image preview backed by `WorkbenchApp::preview`.
    SvgPreview,
    /// Table-driven zero-zombie-switch Settings Editor backed by `WorkbenchApp::settings_editor`.
    SettingsEditor,
    /// Virtualized Keyboard Shortcuts Editor backed by `WorkbenchApp::keybindings_editor`.
    KeybindingsEditor,
    /// Pure-CPU main-editor Extension Detail tab (`Extension: <DisplayName>`).
    ExtensionDetail {
        /// Identifier inside `ExtensionsState::detail_tabs`.
        detail_id: u64,
    },
}

/// One open tab inside an `EditorGroup`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorTab {
    /// Stable tab identifier.
    pub id: u64,
    /// Tab title (basename).
    pub title: String,
    /// Workspace-relative path.
    pub rel_path: PathBuf,
    /// Language identifier.
    pub language: LanguageId,
    /// Tab content kind (`Text` or `Diff`).
    pub kind: TabKind,
    /// Preview tabs render italic and are replaced when another file is single-clicked.
    pub is_preview: bool,
    /// Dirty tabs display `●` instead of the `×` close glyph.
    pub is_dirty: bool,
    /// 1-based cursor line shown in Status Bar and gutter.
    pub cursor_line: u32,
    /// 1-based cursor column shown in Status Bar.
    pub cursor_col: u32,
    /// Document line-ending convention.
    pub line_ending: LineEnding,
    /// Breadcrumb path segments for the 22px Breadcrumbs Bar.
    pub breadcrumbs: Vec<String>,
}

impl EditorTab {
    /// Promotes a preview tab to a permanent upright tab.
    pub fn pin(&mut self) {
        self.is_preview = false;
    }

    /// Marks the tab dirty (which also pins preview tabs, matching VS Code behavior).
    pub fn mark_dirty(&mut self) {
        self.is_dirty = true;
        self.is_preview = false;
    }
}

/// A leaf editor group holding an ordered tab strip and active tab index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorGroup {
    /// Stable group identifier.
    pub id: u64,
    /// Open tabs in display order.
    pub tabs: Vec<EditorTab>,
    /// Index of the active tab within `tabs`.
    pub active_tab: usize,
}

impl EditorGroup {
    /// Returns the active tab if the group is non-empty.
    #[must_use]
    pub fn active_tab_ref(&self) -> Option<&EditorTab> {
        self.tabs.get(self.active_tab)
    }

    /// Returns a mutable reference to the active tab if the group is non-empty.
    pub fn active_tab_mut(&mut self) -> Option<&mut EditorTab> {
        self.tabs.get_mut(self.active_tab)
    }

    /// Opens or focuses a tab matching `tab.rel_path` and `tab.kind`.
    ///
    /// Single-click (`preview == true`) replaces the existing preview tab if present.
    /// Double-click (`preview == false`) pins the tab upright.
    pub fn open_or_focus(&mut self, mut tab: EditorTab, preview: bool) {
        if let Some(existing) = self
            .tabs
            .iter()
            .position(|t| t.rel_path == tab.rel_path && std::mem::discriminant(&t.kind) == std::mem::discriminant(&tab.kind))
        {
            self.active_tab = existing;
            if let TabKind::Diff { diff_id } = tab.kind {
                self.tabs[existing].kind = TabKind::Diff { diff_id };
                self.tabs[existing].title = tab.title;
                self.tabs[existing].breadcrumbs = tab.breadcrumbs;
            }
            if !preview {
                self.tabs[existing].pin();
            }
            return;
        }
        tab.is_preview = preview;
        if preview && let Some(prev_idx) = self.tabs.iter().position(|t| t.is_preview) {
            self.tabs[prev_idx] = tab;
            self.active_tab = prev_idx;
            return;
        }
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
    }

    /// Closes the tab at `idx` and clamps `active_tab`. Returns the closed tab if present.
    pub fn close_tab(&mut self, idx: usize) -> Option<EditorTab> {
        if idx >= self.tabs.len() {
            return None;
        }
        let removed = self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if idx < self.active_tab {
            self.active_tab -= 1;
        }
        Some(removed)
    }
}

/// Recursive binary layout tree of editor groups (`Leaf` or `Split`).
#[derive(Clone, Debug, PartialEq)]
pub enum EditorGroupNode {
    /// Terminal pane containing a tab strip, breadcrumbs, and editor viewport.
    Leaf(EditorGroup),
    /// Binary split pane dividing space by `ratio` in `(0.0, 1.0)`.
    Split {
        /// Split orientation.
        axis: SplitAxis,
        /// Fraction of space assigned to `first`.
        ratio: f32,
        /// First (left or top) child subtree.
        first: Box<Self>,
        /// Second (right or bottom) child subtree.
        second: Box<Self>,
    },
}

impl EditorGroupNode {
    /// Counts leaf editor groups in this subtree.
    #[must_use]
    pub fn leaf_count(&self) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Split { first, second, .. } => first.leaf_count() + second.leaf_count(),
        }
    }

    /// Returns the first leaf group ID in depth-first left-to-right order.
    #[must_use]
    pub fn first_leaf_id(&self) -> u64 {
        match self {
            Self::Leaf(group) => group.id,
            Self::Split { first, .. } => first.first_leaf_id(),
        }
    }

    /// Appends all leaf group IDs in depth-first left-to-right order.
    pub fn collect_leaf_ids(&self, out: &mut Vec<u64>) {
        match self {
            Self::Leaf(group) => out.push(group.id),
            Self::Split { first, second, .. } => {
                first.collect_leaf_ids(out);
                second.collect_leaf_ids(out);
            }
        }
    }

    /// Finds the first empty leaf group ID in depth-first order, if any.
    #[must_use]
    pub fn find_empty_leaf_id(&self) -> Option<u64> {
        match self {
            Self::Leaf(group) if group.tabs.is_empty() => Some(group.id),
            Self::Leaf(_) => None,
            Self::Split { first, second, .. } => {
                first.find_empty_leaf_id().or_else(|| second.find_empty_leaf_id())
            }
        }
    }

    /// Looks up a group by `id`.
    #[must_use]
    pub fn find_group(&self, id: u64) -> Option<&EditorGroup> {
        match self {
            Self::Leaf(group) if group.id == id => Some(group),
            Self::Leaf(_) => None,
            Self::Split { first, second, .. } => {
                first.find_group(id).or_else(|| second.find_group(id))
            }
        }
    }

    /// Looks up a mutable group by `id`.
    pub fn find_group_mut(&mut self, id: u64) -> Option<&mut EditorGroup> {
        match self {
            Self::Leaf(group) if group.id == id => Some(group),
            Self::Leaf(_) => None,
            Self::Split { first, second, .. } => first
                .find_group_mut(id)
                .or_else(|| second.find_group_mut(id)),
        }
    }

    /// Splits the leaf matching `target_id` into a two-pane `Split` node.
    pub fn split_group(
        &mut self,
        target_id: u64,
        axis: SplitAxis,
        new_group_id: u64,
        cloned_tab: Option<EditorTab>,
    ) -> bool {
        match self {
            Self::Leaf(group) if group.id == target_id => {
                let placeholder = std::mem::replace(
                    self,
                    Self::Leaf(EditorGroup {
                        id: 0,
                        tabs: Vec::new(),
                        active_tab: 0,
                    }),
                );
                let second_tabs = cloned_tab.into_iter().collect();
                let second = Self::Leaf(EditorGroup {
                    id: new_group_id,
                    tabs: second_tabs,
                    active_tab: 0,
                });
                *self = Self::Split {
                    axis,
                    ratio: 0.5,
                    first: Box::new(placeholder),
                    second: Box::new(second),
                };
                true
            }
            Self::Leaf(_) => false,
            Self::Split { first, second, .. } => {
                first.split_group(target_id, axis, new_group_id, cloned_tab.clone())
                    || second.split_group(target_id, axis, new_group_id, cloned_tab)
            }
        }
    }

    /// Removes the leaf matching `target_id` when the parent is a `Split`, promoting its sibling.
    /// Returns `true` if a leaf was collapsed.
    pub fn remove_leaf(&mut self, target_id: u64) -> bool {
        match self {
            Self::Leaf(_) => false,
            Self::Split { first, second, .. } => {
                if matches!(first.as_ref(), Self::Leaf(g) if g.id == target_id) {
                    let survivor = std::mem::replace(
                        second.as_mut(),
                        Self::Leaf(EditorGroup {
                            id: 0,
                            tabs: Vec::new(),
                            active_tab: 0,
                        }),
                    );
                    *self = survivor;
                    return true;
                }
                if matches!(second.as_ref(), Self::Leaf(g) if g.id == target_id) {
                    let survivor = std::mem::replace(
                        first.as_mut(),
                        Self::Leaf(EditorGroup {
                            id: 0,
                            tabs: Vec::new(),
                            active_tab: 0,
                        }),
                    );
                    *self = survivor;
                    return true;
                }
                first.remove_leaf(target_id) || second.remove_leaf(target_id)
            }
        }
    }
}

/// Manages a recursive `EditorGroupNode` tree plus focus and monotonic tab/group IDs.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorGroups {
    /// Root node of the recursive split tree.
    pub root: EditorGroupNode,
    /// Currently focused leaf group ID.
    pub active_group_id: u64,
    pub(crate) next_group_id: u64,
    pub(crate) next_tab_id: u64,
}

impl EditorGroups {
    /// Creates a single-group layout seeded with initial tabs.
    #[must_use]
    pub fn new(initial_tabs: Vec<EditorTab>) -> Self {
        let next_tab_id = initial_tabs.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        Self {
            root: EditorGroupNode::Leaf(EditorGroup {
                id: 1,
                tabs: initial_tabs,
                active_tab: 0,
            }),
            active_group_id: 1,
            next_group_id: 2,
            next_tab_id,
        }
    }

    /// Allocates a fresh unique tab ID.
    pub fn alloc_tab_id(&mut self) -> u64 {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        id
    }

    /// Returns the total number of leaf editor groups.
    #[must_use]
    pub fn leaf_count(&self) -> usize {
        self.root.leaf_count()
    }

    /// Returns the currently focused editor group.
    #[must_use]
    pub fn active_group(&self) -> Option<&EditorGroup> {
        self.root.find_group(self.active_group_id)
    }

    /// Returns a mutable reference to the currently focused editor group.
    pub fn active_group_mut(&mut self) -> Option<&mut EditorGroup> {
        self.root.find_group_mut(self.active_group_id)
    }

    /// Focuses the leaf editor group with `id` if it exists.
    pub fn focus_group(&mut self, id: u64) -> bool {
        if self.root.find_group(id).is_some() {
            self.active_group_id = id;
            true
        } else {
            false
        }
    }

    /// Splits the active group along `axis`, duplicating its active tab into the new pane.
    pub fn split_active(&mut self, axis: SplitAxis) -> u64 {
        let new_group_id = self.next_group_id;
        self.next_group_id += 1;
        let cloned_tab = self
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .cloned()
            .map(|mut tab| {
                tab.id = self.alloc_tab_id();
                tab.is_dirty = false;
                tab
            });
        let target_id = self.active_group_id;
        if self
            .root
            .split_group(target_id, axis, new_group_id, cloned_tab)
        {
            self.active_group_id = new_group_id;
        }
        new_group_id
    }

    /// Closes the active tab in the active group, or collapses the group when empty and split.
    pub fn close_active_tab_or_group(&mut self) {
        self.close_active_tab_or_group_with_policy(true);
    }

    /// Closes the active tab in the active group, applying `close_empty_groups` pruning policy.
    pub fn close_active_tab_or_group_with_policy(&mut self, close_empty_groups: bool) {
        let group_id = self.active_group_id;
        let is_split = self.leaf_count() > 1;
        let mut was_empty = false;
        if let Some(group) = self.root.find_group_mut(group_id) {
            if !group.tabs.is_empty() {
                let active = group.active_tab;
                group.close_tab(active);
            } else {
                was_empty = true;
            }
        }
        if was_empty && is_split {
            self.root.remove_leaf(group_id);
            if self.root.find_group(self.active_group_id).is_none() {
                self.active_group_id = self.root.first_leaf_id();
            }
        } else {
            self.prune_empty_groups(close_empty_groups);
        }
    }

    /// Closes a specific tab in a specific group, collapsing the group if it becomes empty in a split.
    pub fn close_tab_in_group(&mut self, group_id: u64, tab_idx: usize) {
        self.close_tab_in_group_with_policy(group_id, tab_idx, true);
    }

    /// Closes a specific tab in a specific group, applying `close_empty_groups` pruning policy.
    pub fn close_tab_in_group_with_policy(
        &mut self,
        group_id: u64,
        tab_idx: usize,
        close_empty_groups: bool,
    ) {
        if let Some(group) = self.root.find_group_mut(group_id) {
            group.close_tab(tab_idx);
        }
        self.prune_empty_groups(close_empty_groups);
    }

    /// Returns all leaf group IDs in depth-first left-to-right order.
    #[must_use]
    pub fn leaf_ids(&self) -> Vec<u64> {
        let mut out = Vec::new();
        self.root.collect_leaf_ids(&mut out);
        out
    }

    /// Collapses any emptied leaf groups while `leaf_count() > 1` when `close_empty_groups` is `true`,
    /// migrating `active_group_id` to a surviving leaf if needed. Returns `true` if any group collapsed.
    pub fn prune_empty_groups(&mut self, close_empty_groups: bool) -> bool {
        if !close_empty_groups {
            return false;
        }
        let mut pruned = false;
        while self.leaf_count() > 1 {
            let Some(empty_id) = self.root.find_empty_leaf_id() else {
                break;
            };
            if !self.root.remove_leaf(empty_id) {
                break;
            }
            pruned = true;
        }
        if self.root.find_group(self.active_group_id).is_none() {
            self.active_group_id = self.root.first_leaf_id();
        }
        pruned
    }

    /// Closes `target_id` (removing the leaf if split, or clearing its tabs if it is the last group)
    /// and returns the removed tabs so the caller can release unreferenced buffers.
    pub fn close_group(&mut self, target_id: u64) -> Vec<EditorTab> {
        let removed = self
            .root
            .find_group_mut(target_id)
            .map(|g| {
                g.active_tab = 0;
                std::mem::take(&mut g.tabs)
            })
            .unwrap_or_default();
        if self.leaf_count() > 1 {
            self.root.remove_leaf(target_id);
        }
        if self.root.find_group(self.active_group_id).is_none() {
            self.active_group_id = self.root.first_leaf_id();
        }
        removed
    }

    /// Closes all tabs in `group_id` except its currently active tab.
    pub fn close_other_tabs(&mut self, group_id: u64) -> Vec<EditorTab> {
        let Some(group) = self.root.find_group_mut(group_id) else {
            return Vec::new();
        };
        if group.tabs.len() <= 1 {
            return Vec::new();
        }
        let active_idx = group.active_tab.min(group.tabs.len() - 1);
        let mut removed = Vec::with_capacity(group.tabs.len() - 1);
        let mut keep = None;
        for (idx, tab) in group.tabs.drain(..).enumerate() {
            if idx == active_idx {
                keep = Some(tab);
            } else {
                removed.push(tab);
            }
        }
        if let Some(tab) = keep {
            group.tabs.push(tab);
        }
        group.active_tab = 0;
        removed
    }

    /// Closes all clean (`!is_dirty`) tabs in `group_id` and returns them.
    pub fn close_saved_tabs(
        &mut self,
        group_id: u64,
        close_empty_groups: bool,
    ) -> Vec<EditorTab> {
        let mut removed = Vec::new();
        if let Some(group) = self.root.find_group_mut(group_id) {
            let active_id = group.active_tab_ref().map(|t| t.id);
            let mut kept = Vec::with_capacity(group.tabs.len());
            for tab in group.tabs.drain(..) {
                if tab.is_dirty {
                    kept.push(tab);
                } else {
                    removed.push(tab);
                }
            }
            group.tabs = kept;
            group.active_tab = active_id
                .and_then(|id| group.tabs.iter().position(|t| t.id == id))
                .unwrap_or_else(|| group.tabs.len().saturating_sub(1));
        }
        self.prune_empty_groups(close_empty_groups);
        removed
    }

    /// Closes all tabs strictly to the right of the active tab in `group_id`.
    pub fn close_tabs_to_right(&mut self, group_id: u64) -> Vec<EditorTab> {
        let Some(group) = self.root.find_group_mut(group_id) else {
            return Vec::new();
        };
        if group.tabs.is_empty() || group.active_tab + 1 >= group.tabs.len() {
            return Vec::new();
        }
        let split_at = group.active_tab + 1;
        group.tabs.split_off(split_at)
    }

    /// Joins all editor groups into a single leaf, deduplicating matching `(rel_path, kind)` tabs.
    pub fn join_all_groups(&mut self) {
        let ids = self.leaf_ids();
        let active_tab_id = self
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.id);
        let surviving_id = ids.first().copied().unwrap_or(1);
        let mut merged: Vec<EditorTab> = Vec::new();
        for id in ids {
            let Some(group) = self.root.find_group_mut(id) else {
                continue;
            };
            for tab in group.tabs.drain(..) {
                if let Some(existing) = merged.iter_mut().find(|t| {
                    t.rel_path == tab.rel_path
                        && std::mem::discriminant(&t.kind) == std::mem::discriminant(&tab.kind)
                }) {
                    if tab.is_dirty {
                        existing.mark_dirty();
                    }
                    if !tab.is_preview {
                        existing.pin();
                    }
                } else {
                    merged.push(tab);
                }
            }
        }
        let active_tab = active_tab_id
            .and_then(|aid| merged.iter().position(|t| t.id == aid))
            .unwrap_or_else(|| merged.len().saturating_sub(1));
        self.root = EditorGroupNode::Leaf(EditorGroup {
            id: surviving_id,
            tabs: merged,
            active_tab,
        });
        self.active_group_id = surviving_id;
    }

    /// Moves the active tab into the adjacent left (`dir < 0`) or right (`dir > 0`) group.
    /// If moving right from the rightmost group with `> 1` tabs, creates a new split on the right.
    pub fn move_active_tab_to_adjacent_group(
        &mut self,
        dir: isize,
        close_empty_groups: bool,
    ) -> bool {
        let ids = self.leaf_ids();
        let Some(cur_idx) = ids.iter().position(|&id| id == self.active_group_id) else {
            return false;
        };
        let target_isize = cur_idx as isize + dir;
        if target_isize < 0 {
            return false;
        }
        let target_idx = target_isize as usize;
        if target_idx >= ids.len() {
            if dir > 0
                && self
                    .active_group()
                    .is_some_and(|g| g.tabs.len() > 1)
            {
                let Some(moving) = self
                    .active_group_mut()
                    .and_then(|g| g.close_tab(g.active_tab))
                else {
                    return false;
                };
                let new_group_id = self.next_group_id;
                self.next_group_id += 1;
                let source_id = self.active_group_id;
                if self.root.split_group(
                    source_id,
                    SplitAxis::Horizontal,
                    new_group_id,
                    Some(moving),
                ) {
                    self.active_group_id = new_group_id;
                    return true;
                }
            }
            return false;
        }

        let target_id = ids[target_idx];
        let Some(moving) = self
            .active_group_mut()
            .and_then(|g| g.close_tab(g.active_tab))
        else {
            return false;
        };
        if let Some(dest) = self.root.find_group_mut(target_id) {
            if let Some(existing) = dest.tabs.iter().position(|t| {
                t.rel_path == moving.rel_path
                    && std::mem::discriminant(&t.kind) == std::mem::discriminant(&moving.kind)
            }) {
                if moving.is_dirty {
                    dest.tabs[existing].mark_dirty();
                }
                if !moving.is_preview {
                    dest.tabs[existing].pin();
                }
                dest.active_tab = existing;
            } else {
                dest.tabs.push(moving);
                dest.active_tab = dest.tabs.len() - 1;
            }
        }
        self.active_group_id = target_id;
        self.prune_empty_groups(close_empty_groups);
        true
    }
}

fn span(text: &str, kind: PreviewTokenKind) -> PreviewSpan {
    PreviewSpan {
        text: text.to_owned(),
        kind,
    }
}

/// Builds deterministic seeded workspace files showcased in Explorer, Quick Input, and Editor.
#[must_use]
pub fn seeded_workspace_files() -> Vec<WorkspaceFileEntry> {
    vec![
        WorkspaceFileEntry {
            rel_path: PathBuf::from("crates/rscode-workbench/src/lib.rs"),
            name: "lib.rs".to_owned(),
            depth: 2,
            language: LanguageId::Rust,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![
                "crates".to_owned(),
                "rscode-workbench".to_owned(),
                "src".to_owned(),
                "lib.rs".to_owned(),
                "WorkbenchApp".to_owned(),
            ],
            symbols: vec![
                OutlineSymbol {
                    name: "ActivityView".to_owned(),
                    kind_codicon: "symbol-enum",
                    line: 4,
                },
                OutlineSymbol {
                    name: "WorkbenchApp".to_owned(),
                    kind_codicon: "symbol-struct",
                    line: 9,
                },
                OutlineSymbol {
                    name: "cpui_theme_from_workbench".to_owned(),
                    kind_codicon: "symbol-function",
                    line: 14,
                },
                OutlineSymbol {
                    name: "execute_command".to_owned(),
                    kind_codicon: "symbol-method",
                    line: 19,
                },
            ],
            lines: vec![
                vec![span(
                    "// Pure-CPU VS Code Workbench shell (cpui 0.4.3)",
                    PreviewTokenKind::Comment,
                )],
                vec![
                    span("use ", PreviewTokenKind::Keyword),
                    span("cpui::{", PreviewTokenKind::Plain),
                    span("App", PreviewTokenKind::Type),
                    span(", ", PreviewTokenKind::Plain),
                    span("Theme", PreviewTokenKind::Type),
                    span(", ", PreviewTokenKind::Plain),
                    span("Ui", PreviewTokenKind::Type),
                    span("};", PreviewTokenKind::Plain),
                ],
                vec![],
                vec![
                    span("pub enum ", PreviewTokenKind::Keyword),
                    span("ActivityView", PreviewTokenKind::Type),
                    span(" {", PreviewTokenKind::Plain),
                ],
                vec![span("    Explorer,", PreviewTokenKind::Plain)],
                vec![span("    Search,", PreviewTokenKind::Plain)],
                vec![span("    SourceControl,", PreviewTokenKind::Plain)],
                vec![span("}", PreviewTokenKind::Plain)],
                vec![],
                vec![
                    span("pub struct ", PreviewTokenKind::Keyword),
                    span("WorkbenchApp", PreviewTokenKind::Type),
                    span(" {", PreviewTokenKind::Plain),
                ],
                vec![
                    span("    pub ", PreviewTokenKind::Keyword),
                    span("is_dark_theme: ", PreviewTokenKind::Plain),
                    span("bool", PreviewTokenKind::Type),
                    span(",", PreviewTokenKind::Plain),
                ],
                vec![
                    span("    pub ", PreviewTokenKind::Keyword),
                    span("side_bar_width: ", PreviewTokenKind::Plain),
                    span("f32", PreviewTokenKind::Type),
                    span(",", PreviewTokenKind::Plain),
                ],
                vec![span("}", PreviewTokenKind::Plain)],
                vec![],
                vec![
                    span("pub fn ", PreviewTokenKind::Keyword),
                    span("cpui_theme_from_workbench", PreviewTokenKind::Function),
                    span("(is_dark: ", PreviewTokenKind::Plain),
                    span("bool", PreviewTokenKind::Type),
                    span(") -> ", PreviewTokenKind::Plain),
                    span("Theme", PreviewTokenKind::Type),
                    span(" {", PreviewTokenKind::Plain),
                ],
                vec![
                    span("    let ", PreviewTokenKind::Keyword),
                    span("motion = ", PreviewTokenKind::Plain),
                    span("0.0", PreviewTokenKind::Number),
                    span("; ", PreviewTokenKind::Plain),
                    span("// zero-flicker single-frame switch", PreviewTokenKind::Comment),
                ],
                vec![
                    span("    if ", PreviewTokenKind::Keyword),
                    span("is_dark { ", PreviewTokenKind::Plain),
                    span("Theme::dark", PreviewTokenKind::Function),
                    span("() } ", PreviewTokenKind::Plain),
                    span("else ", PreviewTokenKind::Keyword),
                    span("{ ", PreviewTokenKind::Plain),
                    span("Theme::light", PreviewTokenKind::Function),
                    span("() }", PreviewTokenKind::Plain),
                ],
                vec![span("}", PreviewTokenKind::Plain)],
            ],
        },
        WorkspaceFileEntry {
            rel_path: PathBuf::from("crates/rscode-workbench/src/editor_groups.rs"),
            name: "editor_groups.rs".to_owned(),
            depth: 2,
            language: LanguageId::Rust,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![
                "crates".to_owned(),
                "rscode-workbench".to_owned(),
                "src".to_owned(),
                "editor_groups.rs".to_owned(),
            ],
            symbols: vec![
                OutlineSymbol {
                    name: "SplitAxis".to_owned(),
                    kind_codicon: "symbol-enum",
                    line: 2,
                },
                OutlineSymbol {
                    name: "EditorGroupNode".to_owned(),
                    kind_codicon: "symbol-enum",
                    line: 5,
                },
            ],
            lines: vec![
                vec![span(
                    "// Recursive binary split tree for editor groups",
                    PreviewTokenKind::Comment,
                )],
                vec![
                    span("pub enum ", PreviewTokenKind::Keyword),
                    span("SplitAxis", PreviewTokenKind::Type),
                    span(" { Horizontal, Vertical }", PreviewTokenKind::Plain),
                ],
                vec![],
                vec![
                    span("pub enum ", PreviewTokenKind::Keyword),
                    span("EditorGroupNode", PreviewTokenKind::Type),
                    span(" {", PreviewTokenKind::Plain),
                ],
                vec![
                    span("    Leaf(", PreviewTokenKind::Plain),
                    span("EditorGroup", PreviewTokenKind::Type),
                    span("),", PreviewTokenKind::Plain),
                ],
                vec![
                    span("    Split { axis: ", PreviewTokenKind::Plain),
                    span("SplitAxis", PreviewTokenKind::Type),
                    span(", ratio: ", PreviewTokenKind::Plain),
                    span("f32", PreviewTokenKind::Type),
                    span(" },", PreviewTokenKind::Plain),
                ],
                vec![span("}", PreviewTokenKind::Plain)],
            ],
        },
        WorkspaceFileEntry {
            rel_path: PathBuf::from("web/workbench.ts"),
            name: "workbench.ts".to_owned(),
            depth: 1,
            language: LanguageId::TypeScript,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec!["web".to_owned(), "workbench.ts".to_owned()],
            symbols: vec![OutlineSymbol {
                name: "WorkbenchLayout".to_owned(),
                kind_codicon: "symbol-interface",
                line: 2,
            }],
            lines: vec![
                vec![span(
                    "// TypeScript sample entry for Seti icon & syntax preview",
                    PreviewTokenKind::Comment,
                )],
                vec![
                    span("export interface ", PreviewTokenKind::Keyword),
                    span("WorkbenchLayout", PreviewTokenKind::Type),
                    span(" {", PreviewTokenKind::Plain),
                ],
                vec![
                    span("  theme: ", PreviewTokenKind::Plain),
                    span("\"dark-modern\"", PreviewTokenKind::String),
                    span(" | ", PreviewTokenKind::Plain),
                    span("\"light-modern\"", PreviewTokenKind::String),
                    span(";", PreviewTokenKind::Plain),
                ],
                vec![
                    span("  activityBarWidth: ", PreviewTokenKind::Plain),
                    span("48", PreviewTokenKind::Number),
                    span(";", PreviewTokenKind::Plain),
                ],
                vec![span("}", PreviewTokenKind::Plain)],
            ],
        },
        WorkspaceFileEntry {
            rel_path: PathBuf::from(".rscode/settings.json"),
            name: "settings.json".to_owned(),
            depth: 1,
            language: LanguageId::Json,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![".rscode".to_owned(), "settings.json".to_owned()],
            symbols: vec![OutlineSymbol {
                name: "workbench.colorTheme".to_owned(),
                kind_codicon: "symbol-property",
                line: 2,
            }],
            lines: vec![
                vec![span("{", PreviewTokenKind::Plain)],
                vec![
                    span("  \"workbench.colorTheme\"", PreviewTokenKind::String),
                    span(": ", PreviewTokenKind::Plain),
                    span("\"dark-modern\"", PreviewTokenKind::String),
                    span(",", PreviewTokenKind::Plain),
                ],
                vec![
                    span("  \"editor.fontSize\"", PreviewTokenKind::String),
                    span(": ", PreviewTokenKind::Plain),
                    span("13", PreviewTokenKind::Number),
                ],
                vec![span("}", PreviewTokenKind::Plain)],
            ],
        },
        WorkspaceFileEntry {
            rel_path: PathBuf::from("Cargo.toml"),
            name: "Cargo.toml".to_owned(),
            depth: 0,
            language: LanguageId::Toml,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec!["Cargo.toml".to_owned()],
            symbols: vec![OutlineSymbol {
                name: "workspace".to_owned(),
                kind_codicon: "symbol-namespace",
                line: 1,
            }],
            lines: vec![
                vec![span("[workspace]", PreviewTokenKind::Keyword)],
                vec![
                    span("resolver = ", PreviewTokenKind::Plain),
                    span("\"3\"", PreviewTokenKind::String),
                ],
                vec![
                    span("edition = ", PreviewTokenKind::Plain),
                    span("\"2024\"", PreviewTokenKind::String),
                ],
            ],
        },
        WorkspaceFileEntry {
            rel_path: PathBuf::from("README.md"),
            name: "README.md".to_owned(),
            depth: 0,
            language: LanguageId::Markdown,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec!["README.md".to_owned()],
            symbols: vec![OutlineSymbol {
                name: "rscode".to_owned(),
                kind_codicon: "symbol-string",
                line: 1,
            }],
            lines: vec![
                vec![span("# rscode", PreviewTokenKind::Keyword)],
                vec![span(
                    "Pure-CPU VS Code-compatible code editor built with Rust and CPUI.",
                    PreviewTokenKind::Plain,
                )],
            ],
        },
    ]
}

/// Builds the default hierarchical Explorer tree nodes matching `seeded_workspace_files()`.
#[must_use]
pub fn seeded_explorer_nodes() -> Vec<ExplorerNode> {
    vec![
        ExplorerNode {
            id: 1,
            name: "crates".to_owned(),
            rel_path: PathBuf::from("crates"),
            depth: 0,
            is_dir: true,
            expanded: true,
        },
        ExplorerNode {
            id: 2,
            name: "rscode-workbench/src".to_owned(),
            rel_path: PathBuf::from("crates/rscode-workbench/src"),
            depth: 1,
            is_dir: true,
            expanded: true,
        },
        ExplorerNode {
            id: 3,
            name: "lib.rs".to_owned(),
            rel_path: PathBuf::from("crates/rscode-workbench/src/lib.rs"),
            depth: 2,
            is_dir: false,
            expanded: false,
        },
        ExplorerNode {
            id: 4,
            name: "editor_groups.rs".to_owned(),
            rel_path: PathBuf::from("crates/rscode-workbench/src/editor_groups.rs"),
            depth: 2,
            is_dir: false,
            expanded: false,
        },
        ExplorerNode {
            id: 5,
            name: "web".to_owned(),
            rel_path: PathBuf::from("web"),
            depth: 0,
            is_dir: true,
            expanded: true,
        },
        ExplorerNode {
            id: 6,
            name: "workbench.ts".to_owned(),
            rel_path: PathBuf::from("web/workbench.ts"),
            depth: 1,
            is_dir: false,
            expanded: false,
        },
        ExplorerNode {
            id: 7,
            name: ".rscode".to_owned(),
            rel_path: PathBuf::from(".rscode"),
            depth: 0,
            is_dir: true,
            expanded: true,
        },
        ExplorerNode {
            id: 8,
            name: "settings.json".to_owned(),
            rel_path: PathBuf::from(".rscode/settings.json"),
            depth: 1,
            is_dir: false,
            expanded: false,
        },
        ExplorerNode {
            id: 9,
            name: "Cargo.toml".to_owned(),
            rel_path: PathBuf::from("Cargo.toml"),
            depth: 0,
            is_dir: false,
            expanded: false,
        },
        ExplorerNode {
            id: 10,
            name: "README.md".to_owned(),
            rel_path: PathBuf::from("README.md"),
            depth: 0,
            is_dir: false,
            expanded: false,
        },
    ]
}

/// Reconstructs raw UTF-8 source text from a seeded [`WorkspaceFileEntry`].
#[must_use]
pub fn seeded_file_text(entry: &WorkspaceFileEntry) -> String {
    let mut out = String::new();
    for (idx, line) in entry.lines.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        for seg in line {
            out.push_str(&seg.text);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: u64, name: &str) -> EditorTab {
        EditorTab {
            id,
            title: name.to_owned(),
            rel_path: PathBuf::from(name),
            language: LanguageId::Rust,
            kind: TabKind::Text,
            is_preview: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending: LineEnding::Lf,
            breadcrumbs: vec![name.to_owned()],
        }
    }

    #[test]
    fn recursive_split_and_close_preserve_leaf_counts() {
        let mut groups = EditorGroups::new(vec![tab(1, "lib.rs"), tab(2, "main.rs")]);
        assert_eq!(groups.leaf_count(), 1);

        let right = groups.split_active(SplitAxis::Horizontal);
        assert_eq!(groups.leaf_count(), 2);
        assert_eq!(groups.active_group_id, right);

        let bottom = groups.split_active(SplitAxis::Vertical);
        assert_eq!(groups.leaf_count(), 3);
        assert_eq!(groups.active_group_id, bottom);

        groups.close_active_tab_or_group();
        assert_eq!(groups.leaf_count(), 2);

        // Active group is now group 1, which still has 2 tabs: first close closes active tab,
        // second close collapses group 1 so only group 2 remains.
        assert_eq!(groups.active_group().unwrap().tabs.len(), 2);
        groups.close_active_tab_or_group();
        assert_eq!(groups.leaf_count(), 2);
        assert_eq!(groups.active_group().unwrap().tabs.len(), 1);

        groups.close_active_tab_or_group();
        assert_eq!(groups.leaf_count(), 1);
    }

    #[test]
    fn preview_tab_replaces_existing_preview_and_pins_on_edit() {
        let mut group = EditorGroup {
            id: 1,
            tabs: vec![tab(1, "lib.rs")],
            active_tab: 0,
        };
        group.open_or_focus(tab(2, "a.rs"), true);
        assert_eq!(group.tabs.len(), 2);
        assert!(group.tabs[1].is_preview);

        group.open_or_focus(tab(3, "b.rs"), true);
        assert_eq!(group.tabs.len(), 2);
        assert_eq!(group.tabs[1].title, "b.rs");
        assert!(group.tabs[1].is_preview);

        group.tabs[1].pin();
        assert!(!group.tabs[1].is_preview);

        group.open_or_focus(tab(4, "c.rs"), true);
        assert_eq!(group.tabs.len(), 3);
        assert!(group.tabs[2].is_preview);
    }
}
