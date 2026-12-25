//! Pure projections over `WorkspaceIndex` trees: `explorer.compactFolders` single-child
//! directory collapsing and tree filter/match-count computation (`ADR-0007` Decision D / `DRS-339`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::{FlatTreeRow, GitFileStatus};

/// One clickable/focusable directory segment inside a compacted `a/b/c` Explorer row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactSegment {
    /// Stable node identifier of this directory segment.
    pub node_id: u64,
    /// Single directory basename (e.g. `"b"`).
    pub name: String,
    /// Full workspace-relative path of this segment (e.g. `"a/b"`).
    pub rel_path: PathBuf,
    /// Whether this directory segment is expanded in the index.
    pub is_expanded: bool,
    /// Git status decoration aggregated for this segment.
    pub git_status: GitFileStatus,
}

/// Flattened visible tree row supporting `explorer.compactFolders`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactTreeRow {
    /// Stable node ID (for compacted directories, the deepest segment's node ID).
    pub node_id: u64,
    /// Indentation depth from workspace root (`0` = top-level row).
    pub depth: u16,
    /// Whether this entry is a directory.
    pub is_dir: bool,
    /// Whether this directory row is currently expanded.
    pub is_expanded: bool,
    /// Full workspace-relative path (for compacted dirs, the deepest segment path `a/b/c`).
    pub rel_path: PathBuf,
    /// Display name (`"a/b/c"` for compacted folders, basename otherwise).
    pub name: String,
    /// Aggregated Git status decoration.
    pub git_status: GitFileStatus,
    /// Ordered directory segments for compacted chains (len >= 1 for dirs, empty for files).
    pub segments: Vec<CompactSegment>,
}

/// Lightweight node view exported by `WorkspaceIndex` for pure projection builders.
pub(crate) struct ProjNode<'a> {
    pub id: u64,
    pub name: &'a str,
    pub rel_path: &'a Path,
    pub is_dir: bool,
    pub children: &'a [usize],
}

/// Builds compacted visible tree rows where any single-child directory chain with zero sibling
/// files or directories (`a -> b -> c`) collapses into one [`CompactTreeRow`].
pub(crate) fn build_compact_rows(
    nodes: &[ProjNode<'_>],
    root_children: &[usize],
    expanded_paths: &HashSet<PathBuf>,
    git_status_for: impl Fn(&Path) -> GitFileStatus,
    out: &mut Vec<CompactTreeRow>,
) {
    out.clear();
    for &child_idx in root_children {
        push_compact_subtree(nodes, child_idx, 0, expanded_paths, &git_status_for, out);
    }
}

fn push_compact_subtree(
    nodes: &[ProjNode<'_>],
    start_idx: usize,
    depth: u16,
    expanded_paths: &HashSet<PathBuf>,
    git_status_for: &impl Fn(&Path) -> GitFileStatus,
    out: &mut Vec<CompactTreeRow>,
) {
    let start = &nodes[start_idx];
    if !start.is_dir {
        out.push(CompactTreeRow {
            node_id: start.id,
            depth,
            is_dir: false,
            is_expanded: false,
            rel_path: start.rel_path.to_path_buf(),
            name: start.name.to_owned(),
            git_status: git_status_for(start.rel_path),
            segments: Vec::new(),
        });
        return;
    }

    let mut cur_idx = start_idx;
    let mut segments = Vec::with_capacity(1);
    let mut joined_name = String::new();
    loop {
        let node = &nodes[cur_idx];
        if !joined_name.is_empty() {
            joined_name.push('/');
        }
        joined_name.push_str(node.name);
        let seg_expanded = expanded_paths.contains(node.rel_path);
        segments.push(CompactSegment {
            node_id: node.id,
            name: node.name.to_owned(),
            rel_path: node.rel_path.to_path_buf(),
            is_expanded: seg_expanded,
            git_status: git_status_for(node.rel_path),
        });
        if node.children.len() == 1 {
            let only_child = node.children[0];
            if nodes[only_child].is_dir {
                cur_idx = only_child;
                continue;
            }
        }
        break;
    }

    let tail = &nodes[cur_idx];
    let is_expanded = expanded_paths.contains(tail.rel_path);
    let git_status = git_status_for(tail.rel_path);
    out.push(CompactTreeRow {
        node_id: tail.id,
        depth,
        is_dir: true,
        is_expanded,
        rel_path: tail.rel_path.to_path_buf(),
        name: joined_name,
        git_status,
        segments,
    });

    if is_expanded {
        let next_depth = depth.saturating_add(1);
        for &child_idx in tail.children {
            push_compact_subtree(
                nodes,
                child_idx,
                next_depth,
                expanded_paths,
                git_status_for,
                out,
            );
        }
    }
}

/// Computes `(expanded_matching_rows, descendant_match_counts_for_collapsed_dirs)` for a
/// case-insensitive substring query across the full tree.
pub(crate) fn compute_filter_projection(
    nodes: &[ProjNode<'_>],
    root_children: &[usize],
    query_lower: &str,
    compact: bool,
    git_status_for: impl Fn(&Path) -> GitFileStatus,
) -> (Vec<CompactTreeRow>, HashMap<PathBuf, usize>) {
    let mut subtree_counts = vec![0usize; nodes.len()];
    let mut self_matched = vec![false; nodes.len()];
    for &idx in root_children {
        count_matches_dfs(nodes, idx, query_lower, &mut subtree_counts, &mut self_matched);
    }

    let mut badge_counts = HashMap::new();
    for (i, node) in nodes.iter().enumerate() {
        if node.is_dir && subtree_counts[i] > 0 {
            badge_counts.insert(node.rel_path.to_path_buf(), subtree_counts[i]);
        }
    }

    let mut filtered_rows = Vec::new();
    for &idx in root_children {
        push_filtered_dfs(
            nodes,
            idx,
            0,
            compact,
            &subtree_counts,
            &self_matched,
            &git_status_for,
            &mut filtered_rows,
        );
    }
    (filtered_rows, badge_counts)
}

fn count_matches_dfs(
    nodes: &[ProjNode<'_>],
    idx: usize,
    query_lower: &str,
    subtree_counts: &mut [usize],
    self_matched: &mut [bool],
) -> usize {
    let node = &nodes[idx];
    let hit = !query_lower.is_empty() && node.name.to_ascii_lowercase().contains(query_lower);
    self_matched[idx] = hit;
    let mut total = usize::from(hit);
    for &child in node.children {
        total += count_matches_dfs(nodes, child, query_lower, subtree_counts, self_matched);
    }
    subtree_counts[idx] = total;
    total
}

#[allow(clippy::too_many_arguments)]
fn push_filtered_dfs(
    nodes: &[ProjNode<'_>],
    start_idx: usize,
    depth: u16,
    compact: bool,
    subtree_counts: &[usize],
    self_matched: &[bool],
    git_status_for: &impl Fn(&Path) -> GitFileStatus,
    out: &mut Vec<CompactTreeRow>,
) {
    if subtree_counts[start_idx] == 0 {
        return;
    }
    let start = &nodes[start_idx];
    if !start.is_dir {
        out.push(CompactTreeRow {
            node_id: start.id,
            depth,
            is_dir: false,
            is_expanded: false,
            rel_path: start.rel_path.to_path_buf(),
            name: start.name.to_owned(),
            git_status: git_status_for(start.rel_path),
            segments: Vec::new(),
        });
        return;
    }

    let mut cur_idx = start_idx;
    let mut segments = Vec::with_capacity(1);
    let mut joined_name = String::new();
    loop {
        let node = &nodes[cur_idx];
        if !joined_name.is_empty() {
            joined_name.push('/');
        }
        joined_name.push_str(node.name);
        let has_matching_child = node.children.iter().any(|&c| subtree_counts[c] > 0);
        segments.push(CompactSegment {
            node_id: node.id,
            name: node.name.to_owned(),
            rel_path: node.rel_path.to_path_buf(),
            is_expanded: has_matching_child,
            git_status: git_status_for(node.rel_path),
        });
        if compact && node.children.len() == 1 {
            let only_child = node.children[0];
            if nodes[only_child].is_dir && subtree_counts[only_child] > 0 {
                cur_idx = only_child;
                continue;
            }
        }
        break;
    }

    let tail = &nodes[cur_idx];
    let has_matching_child = tail.children.iter().any(|&c| subtree_counts[c] > 0);
    if has_matching_child || self_matched[cur_idx] || subtree_counts[cur_idx] > 0 {
        out.push(CompactTreeRow {
            node_id: tail.id,
            depth,
            is_dir: true,
            is_expanded: has_matching_child,
            rel_path: tail.rel_path.to_path_buf(),
            name: joined_name,
            git_status: git_status_for(tail.rel_path),
            segments,
        });
    }
    if has_matching_child {
        let next_depth = depth.saturating_add(1);
        for &child in tail.children {
            push_filtered_dfs(
                nodes,
                child,
                next_depth,
                compact,
                subtree_counts,
                self_matched,
                git_status_for,
                out,
            );
        }
    }
}

/// Converts plain [`FlatTreeRow`] slices into [`CompactTreeRow`] entries without collapsing.
#[must_use]
pub fn flat_rows_to_compact_uncollapsed(rows: &[FlatTreeRow]) -> Vec<CompactTreeRow> {
    rows.iter()
        .map(|r| CompactTreeRow {
            node_id: r.node_id,
            depth: r.depth,
            is_dir: r.is_dir,
            is_expanded: r.is_expanded,
            rel_path: r.rel_path.clone(),
            name: r.name.clone(),
            git_status: r.git_status,
            segments: if r.is_dir {
                vec![CompactSegment {
                    node_id: r.node_id,
                    name: r.name.clone(),
                    rel_path: r.rel_path.clone(),
                    is_expanded: r.is_expanded,
                    git_status: r.git_status,
                }]
            } else {
                Vec::new()
            },
        })
        .collect()
}
