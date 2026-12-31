use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{
    ProjectSearchQuery, SearchJobHandle, TreeNode, WorkspaceIndex, walk_workspace_filtered,
};
use crate::{FlatTreeRow, GitFileStatus, QuickOpenCandidate};

impl WorkspaceIndex {
    /// Lists immediate indexed children even when the Explorer has collapsed this folder.
    /// Each tuple contains the display name, root-relative path and directory flag.
    pub fn children(&self, directory: &Path) -> impl Iterator<Item = (&str, &Path, bool)> {
        let indices = if directory.as_os_str().is_empty() {
            self.root_children.as_slice()
        } else {
            self.path_to_node.get(directory)
                .map_or(&[][..], |&n| self.nodes[n].children.as_slice())
        };
        indices.iter().map(|&id| {
            let node = &self.nodes[id];
            (node.name.as_str(), node.rel_path.as_path(), node.is_dir)
        })
    }

    /// Returns the flattened visible Explorer rows for virtual tree rendering.
    #[must_use]
    pub fn visible_tree_rows(&self) -> &[FlatTreeRow] {
        &self.visible_rows
    }

    /// Returns cached compacted Explorer rows (`explorer.compactFolders = true`, zero alloc).
    #[must_use]
    pub fn compact_tree_rows(&self) -> &[crate::CompactTreeRow] {
        &self.compact_rows
    }

    /// Restores the exact set of expanded directory paths (used when closing tree filter overlay).
    pub fn set_expanded_paths(&mut self, paths: Vec<PathBuf>) {
        self.expanded_paths = paths.into_iter().collect();
        self.rebuild_visible_rows();
    }

    /// Computes auto-expanded matching rows and directory counts for a substring.
    #[must_use]
    pub fn filter_tree_rows(
        &self,
        query: &str,
        compact: bool,
    ) -> (Vec<crate::CompactTreeRow>, HashMap<PathBuf, usize>) {
        self.filter_tree_rows_with_match_type(query, compact, false)
    }

    /// Matches either ordered subsequences or contiguous substrings throughout the tree.
    #[must_use]
    pub fn filter_tree_rows_with_match_type(
        &self,
        query: &str,
        compact: bool,
        fuzzy: bool,
    ) -> (Vec<crate::CompactTreeRow>, HashMap<PathBuf, usize>) {
        crate::tree_projection::compute_filter_projection(
            &self.proj_nodes(),
            &self.root_children,
            query,
            compact,
            fuzzy,
            |p| self.git_status_for(p),
        )
    }

    fn proj_nodes(&self) -> Vec<crate::tree_projection::ProjNode<'_>> {
        self.nodes
            .iter()
            .map(|n| crate::tree_projection::ProjNode {
                id: n.id,
                name: &n.name,
                rel_path: &n.rel_path,
                is_dir: n.is_dir,
                children: &n.children,
            })
            .collect()
    }

    /// Toggles the expansion state of the directory identified by `node_id`.
    pub fn toggle_dir(&mut self, node_id: u64) {
        let Some(node) = self.nodes.iter().find(|n| n.id == node_id && n.is_dir) else {
            return;
        };
        let rel = node.rel_path.clone();
        self.toggle_dir_path(&rel);
    }

    /// Toggles the expansion state of the directory at `rel_path`.
    pub fn toggle_dir_path(&mut self, rel_path: &Path) {
        let Some(&idx) = self.path_to_node.get(rel_path) else {
            return;
        };
        if !self.nodes[idx].is_dir {
            return;
        }
        if !self.expanded_paths.remove(rel_path) {
            self.expanded_paths.insert(rel_path.to_path_buf());
        }
        self.rebuild_visible_rows();
    }

    /// Expands every ancestor directory of `rel_path` so the entry is visible in the tree.
    pub fn expand_ancestors(&mut self, rel_path: &Path) {
        let mut changed = false;
        let mut cur = rel_path.parent();
        while let Some(parent) = cur {
            if parent.as_os_str().is_empty() {
                break;
            }
            if self.expanded_paths.insert(parent.to_path_buf()) {
                changed = true;
            }
            cur = parent.parent();
        }
        if changed {
            self.rebuild_visible_rows();
        }
    }

    /// Returns all currently expanded directory relative paths, sorted deterministically.
    #[must_use]
    pub fn expanded_paths(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self.expanded_paths.iter().cloned().collect();
        out.sort();
        out
    }

    /// Returns the Git working-tree status badge for `rel_path`.
    #[must_use]
    pub fn git_status_for(&self, rel_path: &Path) -> GitFileStatus {
        if let Some(&status) = self.git_statuses.get(rel_path) {
            return status;
        }
        // Aggregate highest-priority descendant status for directories.
        let mut best = GitFileStatus::Clean;
        for (path, &status) in &self.git_statuses {
            if path.starts_with(rel_path) && git_status_priority(status) > git_status_priority(best)
            {
                best = status;
            }
        }
        best
    }

    /// Performs high-speed fuzzy file matching over the workspace index using a `u32` ASCII
    /// character-presence bitmask prefilter, VS Code-style scoring, and bounded top-K selection.
    #[must_use]
    pub fn fuzzy_match_files(&self, query: &str, limit: usize) -> Vec<QuickOpenCandidate> {
        self.fuzzy.search(query, limit)
    }

    /// Spawns a parallel, cancellable, `memchr`-accelerated streaming regex/literal project search
    /// over all indexed files. Results stream over the returned [`SearchJobHandle`], and `wake` is
    /// called immediately on the first match, periodically in batches, and when all workers finish.
    pub fn spawn_project_search(
        &self,
        query: ProjectSearchQuery,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> anyhow::Result<SearchJobHandle> {
        let files = if !query.use_ignore_files
            && (self.use_ignore_files || !self.exclude_patterns.is_empty())
            && self.event_rx.is_some()
        {
            let (_, all_files) = walk_workspace_filtered(&self.root, None, false);
            all_files
        } else {
            self.fuzzy.rel_paths_snapshot()
        };
        crate::search::spawn_project_search(self.root.clone(), files, query, wake)
    }

    fn alloc_node_id(&mut self, rel_path: &Path) -> u64 {
        if let Some(&id) = self.path_to_id.get(rel_path) {
            return id;
        }
        let id = self.next_node_id;
        self.next_node_id += 1;
        self.path_to_id.insert(rel_path.to_path_buf(), id);
        id
    }

    fn ensure_dir_node(&mut self, rel_path: &Path) -> usize {
        if let Some(&idx) = self.path_to_node.get(rel_path) {
            return idx;
        }
        let parent_idx = rel_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| self.ensure_dir_node(p));
        let name = rel_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel_path.to_string_lossy().into_owned());
        let name_lower = name.to_lowercase();
        let id = self.alloc_node_id(rel_path);
        let idx = self.nodes.len();
        self.nodes.push(TreeNode {
            id,
            name,
            name_lower,
            rel_path: rel_path.to_path_buf(),
            is_dir: true,
            children: Vec::new(),
        });
        self.path_to_node.insert(rel_path.to_path_buf(), idx);
        match parent_idx {
            Some(pidx) => self.nodes[pidx].children.push(idx),
            None => self.root_children.push(idx),
        }
        idx
    }

    pub(super) fn insert_dir_entry(&mut self, rel_path: &Path) {
        let _ = self.ensure_dir_node(rel_path);
        let parent_idx = rel_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .and_then(|p| self.path_to_node.get(p).copied());
        self.sort_children_of(parent_idx);
        // Ensure every newly created ancestor is sorted too.
        let mut cur = rel_path.parent();
        while let Some(p) = cur {
            if p.as_os_str().is_empty() {
                break;
            }
            let gp = p
                .parent()
                .filter(|g| !g.as_os_str().is_empty())
                .and_then(|g| self.path_to_node.get(g).copied());
            self.sort_children_of(gp);
            cur = p.parent();
        }
    }

    pub(super) fn insert_file_entry(&mut self, rel_path: &Path) {
        if self.path_to_node.contains_key(rel_path) {
            return;
        }
        let parent_idx = rel_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| self.ensure_dir_node(p));
        let name = rel_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel_path.to_string_lossy().into_owned());
        let name_lower = name.to_lowercase();
        let id = self.alloc_node_id(rel_path);
        let idx = self.nodes.len();
        self.nodes.push(TreeNode {
            id,
            name,
            name_lower,
            rel_path: rel_path.to_path_buf(),
            is_dir: false,
            children: Vec::new(),
        });
        self.path_to_node.insert(rel_path.to_path_buf(), idx);
        match parent_idx {
            Some(pidx) => self.nodes[pidx].children.push(idx),
            None => self.root_children.push(idx),
        }
        self.sort_children_of(parent_idx);
        let mut cur = rel_path.parent();
        while let Some(p) = cur {
            if p.as_os_str().is_empty() {
                break;
            }
            let gp = p
                .parent()
                .filter(|g| !g.as_os_str().is_empty())
                .and_then(|g| self.path_to_node.get(g).copied());
            self.sort_children_of(gp);
            cur = p.parent();
        }
        self.fuzzy.insert(rel_path.to_path_buf());
    }

    pub(super) fn remove_entry_from_memory(&mut self, rel_path: &Path) {
        let is_dir = self
            .path_to_node
            .get(rel_path)
            .is_some_and(|&idx| self.nodes[idx].is_dir);

        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for node in &self.nodes {
            if node.rel_path == rel_path || (is_dir && node.rel_path.starts_with(rel_path)) {
                continue;
            }
            if node.is_dir {
                dirs.push(node.rel_path.clone());
            } else {
                files.push(node.rel_path.clone());
            }
        }
        self.expanded_paths
            .retain(|p| p != rel_path && !(is_dir && p.starts_with(rel_path)));
        self.git_statuses
            .retain(|p, _| p != rel_path && !(is_dir && p.starts_with(rel_path)));
        if is_dir {
            self.fuzzy.remove_dir_prefix(rel_path);
        } else {
            self.fuzzy.remove(rel_path);
        }
        self.rebuild_tree(dirs, files);
    }

    /// Applies a successful [`Self::rename_entry_on_disk`] to this index without disk access.
    pub fn rename_entry_in_memory(&mut self, old_rel: &Path, new_rel: &Path) {
        // A watcher can report one or both paths before the worker result arrives.
        if old_rel == new_rel || !self.path_to_node.contains_key(old_rel) {
            return;
        }
        let is_dir = self
            .path_to_node
            .get(old_rel)
            .is_some_and(|&idx| self.nodes[idx].is_dir);

        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for node in &self.nodes {
            let mapped = if node.rel_path == old_rel {
                new_rel.to_path_buf()
            } else if is_dir {
                if let Ok(suffix) = node.rel_path.strip_prefix(old_rel) {
                    new_rel.join(suffix)
                } else {
                    node.rel_path.clone()
                }
            } else {
                node.rel_path.clone()
            };
            if node.is_dir {
                dirs.push(mapped);
            } else {
                files.push(mapped);
            }
        }

        let old_expanded = std::mem::take(&mut self.expanded_paths);
        for p in old_expanded {
            if p == old_rel {
                self.expanded_paths.insert(new_rel.to_path_buf());
            } else if is_dir {
                if let Ok(suffix) = p.strip_prefix(old_rel) {
                    self.expanded_paths.insert(new_rel.join(suffix));
                } else {
                    self.expanded_paths.insert(p);
                }
            } else {
                self.expanded_paths.insert(p);
            }
        }

        let old_git = std::mem::take(&mut self.git_statuses);
        for (p, st) in old_git {
            if p == old_rel {
                self.git_statuses.insert(new_rel.to_path_buf(), st);
            } else if is_dir {
                if let Ok(suffix) = p.strip_prefix(old_rel) {
                    self.git_statuses.insert(new_rel.join(suffix), st);
                } else {
                    self.git_statuses.insert(p, st);
                }
            } else {
                self.git_statuses.insert(p, st);
            }
        }

        if self.path_to_node.contains_key(new_rel) {
            self.fuzzy = crate::fuzzy::FuzzyIndex::from_rel_paths(files.clone());
        } else {
            self.fuzzy.rename_entry(old_rel, new_rel);
        }
        self.rebuild_tree(dirs, files);
    }

    pub(super) fn rebuild_tree(&mut self, dirs: Vec<PathBuf>, files: Vec<PathBuf>) {
        self.nodes.clear();
        self.root_children.clear();
        self.path_to_node.clear();

        for d in dirs {
            if !d.as_os_str().is_empty() {
                let _ = self.ensure_dir_node(&d);
            }
        }
        for f in files {
            if f.as_os_str().is_empty() || self.path_to_node.contains_key(&f) {
                continue;
            }
            let parent_idx = f
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| self.ensure_dir_node(p));
            let name = f
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| f.to_string_lossy().into_owned());
            let name_lower = name.to_lowercase();
            let id = self.alloc_node_id(&f);
            let idx = self.nodes.len();
            self.nodes.push(TreeNode {
                id,
                name,
                name_lower,
                rel_path: f.clone(),
                is_dir: false,
                children: Vec::new(),
            });
            self.path_to_node.insert(f, idx);
            match parent_idx {
                Some(pidx) => self.nodes[pidx].children.push(idx),
                None => self.root_children.push(idx),
            }
        }

        let node_count = self.nodes.len();
        self.sort_children_of(None);
        for i in 0..node_count {
            if !self.nodes[i].children.is_empty() {
                self.sort_children_of(Some(i));
            }
        }

        self.rebuild_visible_rows();
    }

    fn sort_children_of(&mut self, parent_idx: Option<usize>) {
        let mut children = match parent_idx {
            Some(pidx) => std::mem::take(&mut self.nodes[pidx].children),
            None => std::mem::take(&mut self.root_children),
        };
        let nodes = &self.nodes;
        children.sort_by(|&a, &b| cmp_tree_nodes(&nodes[a], &nodes[b]));
        match parent_idx {
            Some(pidx) => self.nodes[pidx].children = children,
            None => self.root_children = children,
        }
    }

    pub(super) fn rebuild_visible_rows(&mut self) {
        self.visible_rows.clear();
        let root_children = self.root_children.clone();
        for child_idx in root_children {
            self.push_visible_subtree(child_idx, 0);
        }
        let mut compact = std::mem::take(&mut self.compact_rows);
        let proj = self.proj_nodes();
        crate::tree_projection::build_compact_rows(
            &proj,
            &self.root_children,
            &self.expanded_paths,
            |p| self.git_status_for(p),
            &mut compact,
        );
        self.compact_rows = compact;
    }

    fn push_visible_subtree(&mut self, idx: usize, depth: u16) {
        let (id, name, rel_path, is_dir, children) = {
            let node = &self.nodes[idx];
            (
                node.id,
                node.name.clone(),
                node.rel_path.clone(),
                node.is_dir,
                node.children.clone(),
            )
        };
        let is_expanded = is_dir && self.expanded_paths.contains(&rel_path);
        let git_status = self.git_status_for(&rel_path);
        self.visible_rows.push(FlatTreeRow {
            node_id: id,
            depth,
            is_dir,
            is_expanded,
            name,
            rel_path,
            git_status,
        });
        if is_expanded {
            let next_depth = depth.saturating_add(1);
            for child_idx in children {
                self.push_visible_subtree(child_idx, next_depth);
            }
        }
    }
}

fn cmp_tree_nodes(a: &TreeNode, b: &TreeNode) -> Ordering {
    // VS Code Explorer order: directories first, then alphabetical case-insensitive.
    b.is_dir
        .cmp(&a.is_dir)
        .then_with(|| a.name_lower.cmp(&b.name_lower))
        .then_with(|| a.name.cmp(&b.name))
}

fn git_status_priority(status: GitFileStatus) -> u8 {
    match status {
        GitFileStatus::Clean | GitFileStatus::Ignored => 0,
        GitFileStatus::Renamed => 1,
        GitFileStatus::Deleted => 2,
        GitFileStatus::Added => 3,
        GitFileStatus::Untracked => 4,
        GitFileStatus::Modified => 5,
        GitFileStatus::Conflicted => 6,
    }
}

#[test]
fn indexed_children_ignore_expansion_and_never_infer_a_missing_parent() {
    let index = WorkspaceIndex::from_relative_paths(PathBuf::from("repo"), vec![
        PathBuf::from("src/bin/main.rs"), PathBuf::from("src/lib.rs"), PathBuf::from("README.md")
    ]);
    let entries: Vec<_> = index.children(Path::new("src")).map(|(name,_,dir)|(name,dir)).collect();
    assert_eq!(entries, vec![("bin",true),("lib.rs",false)]);
    assert_eq!(index.children(Path::new("")).count(), 2);
    assert_eq!(index.children(Path::new("missing")).count(), 0);
}
