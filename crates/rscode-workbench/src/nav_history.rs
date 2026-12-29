//! Cursor navigation back/forward history stack and MRU recently-opened file tracker (`DRS-320`).

use std::path::{Path, PathBuf};

/// Maximum number of locations retained on the back/forward navigation stacks.
pub const DEFAULT_NAV_HISTORY_LIMIT: usize = 128;
/// Maximum number of recently opened files tracked for empty-query Quick Open MRU.
pub const DEFAULT_MRU_LIMIT: usize = 64;

/// Saved editor jump location pushed onto the `NAVIGATE_BACK` / `NAVIGATE_FORWARD` stacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavLocation {
    /// Workspace-relative file path.
    pub path: PathBuf,
    /// 1-based line number.
    pub line_1: u32,
    /// 1-based visual column number.
    pub col_1: u32,
}

impl NavLocation {
    /// Creates a new 1-based navigation location.
    #[must_use]
    pub fn new(path: PathBuf, line_1: u32, col_1: u32) -> Self {
        Self {
            path,
            line_1: line_1.max(1),
            col_1: col_1.max(1),
        }
    }
}

/// Bounded back/forward navigation history stack paired with an MRU file list.
#[derive(Clone, Debug)]
pub struct NavHistory {
    back: Vec<NavLocation>,
    forward: Vec<NavLocation>,
    recent_files: Vec<PathBuf>,
    active_tab: Option<u64>,
    max_history: usize,
    max_mru: usize,
}

impl Default for NavHistory {
    fn default() -> Self {
        Self::new(DEFAULT_NAV_HISTORY_LIMIT, DEFAULT_MRU_LIMIT)
    }
}

impl NavHistory {
    /// Creates an empty [`NavHistory`] with explicit history and MRU capacity bounds.
    #[must_use]
    pub fn new(max_history: usize, max_mru: usize) -> Self {
        Self {
            back: Vec::new(),
            forward: Vec::new(),
            recent_files: Vec::new(),
            active_tab: None,
            max_history: max_history.max(1),
            max_mru: max_mru.max(1),
        }
    }

    /// Records the origin location before a cross-file or intra-file navigation jump.
    ///
    /// Deduplicates consecutive identical entries and clears the forward stack.
    pub fn record_jump(&mut self, from: NavLocation) {
        if self.back.last() == Some(&from) {
            self.forward.clear();
            return;
        }
        if self.back.len() >= self.max_history {
            self.back.remove(0);
        }
        self.back.push(from);
        self.forward.clear();
    }

    /// Pops the previous location from the back stack, pushing `current` onto forward.
    pub fn go_back(&mut self, current: Option<NavLocation>) -> Option<NavLocation> {
        let target = self.back.pop()?;
        if let Some(cur) = current
            && self.forward.last() != Some(&cur)
        {
            if self.forward.len() >= self.max_history {
                self.forward.remove(0);
            }
            self.forward.push(cur);
        }
        Some(target)
    }

    /// Pops the next location from the forward stack, pushing `current` onto back.
    pub fn go_forward(&mut self, current: Option<NavLocation>) -> Option<NavLocation> {
        let target = self.forward.pop()?;
        if let Some(cur) = current
            && self.back.last() != Some(&cur)
        {
            if self.back.len() >= self.max_history {
                self.back.remove(0);
            }
            self.back.push(cur);
        }
        Some(target)
    }

    /// Returns `true` when there is at least one location to navigate back to.
    #[must_use]
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Returns `true` when there is at least one location to navigate forward to.
    #[must_use]
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// Number of entries currently on the back stack.
    #[must_use]
    pub fn back_len(&self) -> usize {
        self.back.len()
    }

    /// Number of entries currently on the forward stack.
    #[must_use]
    pub fn forward_len(&self) -> usize {
        self.forward.len()
    }

    pub(crate) fn sync_active_tab(&mut self, tab: Option<&crate::EditorTab>) {
        let id = tab.map(|tab| tab.id);
        if self.active_tab != id {
            self.active_tab = id;
            if let Some(tab) = tab
                && self.recent_files.contains(&tab.rel_path)
            {
                self.record_opened_file(&tab.rel_path);
            }
        }
    }

    /// Promotes `path` to the front of the MRU list, deduplicating earlier entries.
    pub fn record_opened_file(&mut self, path: &Path) {
        if path.as_os_str().is_empty() {
            return;
        }
        if let Some(pos) = self.recent_files.iter().position(|p| p == path) {
            if pos == 0 {
                return;
            }
            let existing = self.recent_files.remove(pos);
            self.recent_files.insert(0, existing);
            return;
        }
        self.recent_files.insert(0, path.to_path_buf());
        if self.recent_files.len() > self.max_mru {
            self.recent_files.truncate(self.max_mru);
        }
    }

    /// Returns recently opened workspace-relative paths, most recently activated first.
    #[must_use]
    pub fn recent_files(&self) -> &[PathBuf] {
        &self.recent_files
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_forward_round_trip_and_dedup() {
        let mut hist = NavHistory::new(4, 4);
        assert!(!hist.can_go_back());
        assert!(!hist.can_go_forward());

        let a = NavLocation::new(PathBuf::from("a.rs"), 1, 1);
        let b = NavLocation::new(PathBuf::from("b.rs"), 10, 3);
        let c = NavLocation::new(PathBuf::from("c.rs"), 20, 5);

        hist.record_jump(a.clone());
        hist.record_jump(a.clone());
        assert_eq!(hist.back_len(), 1);
        assert!(hist.can_go_back());

        hist.record_jump(b.clone());
        assert_eq!(hist.back_len(), 2);

        let back_1 = hist.go_back(Some(c.clone()));
        assert_eq!(back_1, Some(b.clone()));
        assert!(hist.can_go_forward());

        let back_2 = hist.go_back(Some(b.clone()));
        assert_eq!(back_2, Some(a.clone()));
        assert_eq!(hist.forward_len(), 2);

        let fwd_1 = hist.go_forward(Some(a.clone()));
        assert_eq!(fwd_1, Some(b.clone()));

        hist.record_jump(NavLocation::new(PathBuf::from("d.rs"), 2, 2));
        assert!(!hist.can_go_forward());
    }

    #[test]
    fn respects_max_history_and_mru_order() {
        let mut hist = NavHistory::new(2, 3);
        hist.record_jump(NavLocation::new(PathBuf::from("1.rs"), 1, 1));
        hist.record_jump(NavLocation::new(PathBuf::from("2.rs"), 2, 1));
        hist.record_jump(NavLocation::new(PathBuf::from("3.rs"), 3, 1));
        assert_eq!(hist.back_len(), 2);
        assert_eq!(hist.go_back(None).unwrap().path, PathBuf::from("3.rs"));
        assert_eq!(hist.go_back(None).unwrap().path, PathBuf::from("2.rs"));
        assert_eq!(hist.go_back(None), None);

        hist.record_opened_file(Path::new("a.rs"));
        hist.record_opened_file(Path::new("b.rs"));
        hist.record_opened_file(Path::new("c.rs"));
        hist.record_opened_file(Path::new("a.rs"));
        assert_eq!(
            hist.recent_files(),
            &[
                PathBuf::from("a.rs"),
                PathBuf::from("c.rs"),
                PathBuf::from("b.rs"),
            ]
        );
        hist.record_opened_file(Path::new("d.rs"));
        assert_eq!(hist.recent_files().len(), 3);
        assert_eq!(hist.recent_files()[0], PathBuf::from("d.rs"));
    }
}
