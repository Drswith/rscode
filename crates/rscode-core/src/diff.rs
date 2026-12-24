//! Saved-baseline gutter line diffing, dual-pane aligned diffs, char highlights, and hunk patches.

use std::borrow::Cow;
use std::ops::Range;
use std::path::Path;

use ropey::Rope;

use crate::buffer::{TextBuffer, strip_trailing_line_break};

const MAX_MYERS_EDIT_DISTANCE: usize = 512;
const MAX_INLINE_CHAR_DIFF_LEN: usize = 256;
const DEFAULT_COLLAPSE_CONTEXT_LINES: usize = 3;

/// Visual diff marker displayed in the editor gutter relative to the saved baseline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineDiffMark {
    /// Line was inserted since the last saved snapshot.
    Added,
    /// Line content was modified in place since the last saved snapshot.
    Modified,
    /// One or more lines were deleted immediately below this line.
    RemovedBelow,
}

/// Classification of a single row in a dual-pane side-by-side aligned diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffRowKind {
    /// Identical line present on both sides.
    Unchanged,
    /// Line on the left side paired with a modified line on the right side.
    Modified,
    /// Line inserted on the right side (left side is filler `None`).
    Inserted,
    /// Line removed from the left side (right side is filler `None`).
    Removed,
    /// Collapsed run of unchanged context lines.
    Collapsed {
        /// Number of hidden unchanged lines represented by this row.
        hidden_count: u32,
    },
}

/// A single row aligned for dual-pane side-by-side diff rendering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlignedDiffRow {
    /// Zero-based line index in the left rope, or `None` for inserted filler rows.
    pub left_line: Option<u32>,
    /// Zero-based line index in the right rope, or `None` for removed filler rows.
    pub right_line: Option<u32>,
    /// Semantic kind of this aligned row.
    pub kind: DiffRowKind,
    /// Line-local UTF-8 byte ranges highlighted on the left line.
    pub left_char_highlights: Vec<Range<usize>>,
    /// Line-local UTF-8 byte ranges highlighted on the right line.
    pub right_char_highlights: Vec<Range<usize>>,
    /// Index into [`AlignedDiff::hunks`] when this row belongs to a changed hunk.
    pub hunk_index: Option<u32>,
}

/// Metadata describing a contiguous changed hunk in an [`AlignedDiff`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffHunk {
    /// Zero-based hunk index.
    pub index: u32,
    /// Zero-based start line in the left rope.
    pub old_start: u32,
    /// Number of left lines covered by this hunk.
    pub old_count: u32,
    /// Zero-based start line in the right rope.
    pub new_start: u32,
    /// Number of right lines covered by this hunk.
    pub new_count: u32,
    /// Index into [`AlignedDiff::rows`] where this hunk begins.
    pub first_row: usize,
}

/// Complete side-by-side aligned diff result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlignedDiff {
    /// Aligned display rows in document order.
    pub rows: Vec<AlignedDiffRow>,
    /// Contiguous changed hunks in document order.
    pub hunks: Vec<DiffHunk>,
}

impl TextBuffer {
    /// Computes gutter diff marks comparing the saved baseline snapshot against the current rope.
    #[must_use]
    pub fn compute_gutter_diff(&self) -> Vec<(u32, LineDiffMark)> {
        if !self.is_dirty() {
            return Vec::new();
        }
        diff_ropes(&self.saved_baseline, &self.rope)
    }
}

/// Computes a side-by-side aligned diff with optional unchanged-context collapsing and inline
/// UTF-8 char-boundary-safe byte highlight ranges for modified rows.
#[must_use]
pub fn compute_aligned_diff(
    left: &Rope,
    right: &Rope,
    collapse_unchanged_threshold: Option<u32>,
) -> AlignedDiff {
    let plan = compute_diff_plan(left, right);
    let mut rows = Vec::new();
    let mut hunks = Vec::new();

    if plan.hunks.is_empty() {
        let total = plan.left_len;
        if total > 0 {
            emit_unchanged_run(
                &mut rows,
                0,
                0,
                total,
                true,
                true,
                collapse_unchanged_threshold,
            );
        }
        return AlignedDiff { rows, hunks };
    }

    let mut left_cursor = 0_usize;
    let mut right_cursor = 0_usize;

    for (hunk_idx_usize, hunk) in plan.hunks.iter().enumerate() {
        let old_start = hunk.old_start as usize;
        let new_start = hunk.new_start as usize;
        let unchanged_len = old_start.saturating_sub(left_cursor);
        if unchanged_len > 0 {
            emit_unchanged_run(
                &mut rows,
                left_cursor,
                right_cursor,
                unchanged_len,
                left_cursor == 0,
                false,
                collapse_unchanged_threshold,
            );
        }

        let first_row = rows.len();
        let hunk_index = hunk_idx_usize as u32;
        hunks.push(DiffHunk {
            index: hunk_index,
            old_start: hunk.old_start,
            old_count: hunk.old_count,
            new_start: hunk.new_start,
            new_count: hunk.new_count,
            first_row,
        });

        let old_count = hunk.old_count as usize;
        let new_count = hunk.new_count as usize;
        let paired = old_count.min(new_count);

        for offset in 0..paired {
            let l_idx = old_start + offset;
            let r_idx = new_start + offset;
            let l_str = line_cow_stripped(left, l_idx);
            let r_str = line_cow_stripped(right, r_idx);
            let (left_char_highlights, right_char_highlights) =
                compute_inline_char_highlights(&l_str, &r_str);
            rows.push(AlignedDiffRow {
                left_line: Some(l_idx as u32),
                right_line: Some(r_idx as u32),
                kind: DiffRowKind::Modified,
                left_char_highlights,
                right_char_highlights,
                hunk_index: Some(hunk_index),
            });
        }
        for offset in paired..old_count {
            let l_idx = old_start + offset;
            rows.push(AlignedDiffRow {
                left_line: Some(l_idx as u32),
                right_line: None,
                kind: DiffRowKind::Removed,
                left_char_highlights: Vec::new(),
                right_char_highlights: Vec::new(),
                hunk_index: Some(hunk_index),
            });
        }
        for offset in paired..new_count {
            let r_idx = new_start + offset;
            rows.push(AlignedDiffRow {
                left_line: None,
                right_line: Some(r_idx as u32),
                kind: DiffRowKind::Inserted,
                left_char_highlights: Vec::new(),
                right_char_highlights: Vec::new(),
                hunk_index: Some(hunk_index),
            });
        }

        left_cursor = old_start + old_count;
        right_cursor = new_start + new_count;
    }

    let trailing = plan.left_len.saturating_sub(left_cursor);
    if trailing > 0 {
        emit_unchanged_run(
            &mut rows,
            left_cursor,
            right_cursor,
            trailing,
            false,
            true,
            collapse_unchanged_threshold,
        );
    }

    AlignedDiff { rows, hunks }
}

/// Builds a unified diff patch for a single hunk suitable for `git apply --unidiff-zero`.
///
/// Returns `None` if `hunk_index` is out of range for the diff between `left` and `right`.
#[must_use]
pub fn build_hunk_patch(
    rel_path: &Path,
    left: &Rope,
    right: &Rope,
    hunk_index: u32,
) -> Option<String> {
    let left_has_nl = rope_ends_with_newline(left);
    let right_has_nl = rope_ends_with_newline(right);
    let plan = compute_diff_plan(left, right);

    let hunk = if let Some(h) = plan.hunks.get(hunk_index as usize) {
        *h
    } else if plan.hunks.is_empty()
        && hunk_index == 0
        && plan.left_len > 0
        && plan.left_len == plan.right_len
        && left_has_nl != right_has_nl
    {
        // Trailing-newline-only difference on the final line.
        RawHunk {
            old_start: (plan.left_len - 1) as u32,
            old_count: 1,
            new_start: (plan.right_len - 1) as u32,
            new_count: 1,
        }
    } else {
        return None;
    };

    let path_str = format_patch_path(rel_path);
    let old_header_start = if hunk.old_count == 0 {
        hunk.old_start
    } else {
        hunk.old_start + 1
    };
    let new_header_start = if hunk.new_count == 0 {
        hunk.new_start
    } else {
        hunk.new_start + 1
    };

    let mut patch = String::new();
    patch.push_str(&format!("--- a/{path_str}\n"));
    patch.push_str(&format!("+++ b/{path_str}\n"));
    patch.push_str(&format!(
        "@@ -{old_header_start},{} +{new_header_start},{} @@\n",
        hunk.old_count, hunk.new_count
    ));

    let old_start = hunk.old_start as usize;
    let old_end = old_start + hunk.old_count as usize;
    for line_idx in old_start..old_end {
        let text = line_cow_stripped(left, line_idx);
        patch.push('-');
        patch.push_str(&text);
        patch.push('\n');
        if line_idx + 1 == plan.left_len && !left_has_nl {
            patch.push_str("\\ No newline at end of file\n");
        }
    }

    let new_start = hunk.new_start as usize;
    let new_end = new_start + hunk.new_count as usize;
    for line_idx in new_start..new_end {
        let text = line_cow_stripped(right, line_idx);
        patch.push('+');
        patch.push_str(&text);
        patch.push('\n');
        if line_idx + 1 == plan.right_len && !right_has_nl {
            patch.push_str("\\ No newline at end of file\n");
        }
    }

    Some(patch)
}

#[derive(Clone, Copy, Debug)]
struct RawHunk {
    old_start: u32,
    old_count: u32,
    new_start: u32,
    new_count: u32,
}

struct DiffPlan {
    left_len: usize,
    right_len: usize,
    hunks: Vec<RawHunk>,
}

fn logical_line_count(rope: &Rope) -> usize {
    let bytes = rope.len_bytes();
    if bytes == 0 {
        return 0;
    }
    let last_byte = rope.byte(bytes - 1);
    if last_byte == b'\n' || last_byte == b'\r' {
        rope.len_lines().saturating_sub(1)
    } else {
        rope.len_lines()
    }
}

fn rope_ends_with_newline(rope: &Rope) -> bool {
    let bytes = rope.len_bytes();
    if bytes == 0 {
        return true;
    }
    let last_byte = rope.byte(bytes - 1);
    last_byte == b'\n' || last_byte == b'\r'
}

#[inline]
fn logical_line_has_newline(idx: usize, logical_len: usize, ends_with_nl: bool) -> bool {
    ends_with_nl || idx + 1 < logical_len
}

fn line_cow_stripped(rope: &Rope, line_idx: usize) -> Cow<'_, str> {
    let slice = strip_trailing_line_break(rope.line(line_idx));
    match slice.as_str() {
        Some(s) => Cow::Borrowed(s),
        None => Cow::Owned(slice.to_string()),
    }
}

fn format_patch_path(rel_path: &Path) -> String {
    let s = rel_path.to_string_lossy();
    #[cfg(windows)]
    {
        s.replace('\\', "/")
    }
    #[cfg(not(windows))]
    {
        s.into_owned()
    }
}

fn compute_diff_plan(old_rope: &Rope, new_rope: &Rope) -> DiffPlan {
    let old_len = logical_line_count(old_rope);
    let new_len = logical_line_count(new_rope);
    let old_ends_nl = rope_ends_with_newline(old_rope);
    let new_ends_nl = rope_ends_with_newline(new_rope);

    if old_len == 0 && new_len == 0 {
        return DiffPlan {
            left_len: 0,
            right_len: 0,
            hunks: Vec::new(),
        };
    }

    let (prefix_byte, suffix_bytes) = find_changed_byte_window(old_rope, new_rope);
    let old_total_bytes = old_rope.len_bytes();
    let new_total_bytes = new_rope.len_bytes();
    if prefix_byte >= old_total_bytes && prefix_byte >= new_total_bytes {
        return DiffPlan {
            left_len: old_len,
            right_len: new_len,
            hunks: Vec::new(),
        };
    }

    let mut prefix = old_rope
        .byte_to_line(prefix_byte.min(old_total_bytes))
        .min(new_rope.byte_to_line(prefix_byte.min(new_total_bytes)))
        .min(old_len)
        .min(new_len);
    // Ensure a shared line prefix does not skip over an EOF newline mismatch (e.g. "a" vs "a\nb\n").
    while prefix > 0
        && logical_line_has_newline(prefix - 1, old_len, old_ends_nl)
            != logical_line_has_newline(prefix - 1, new_len, new_ends_nl)
    {
        prefix -= 1;
    }
    while prefix < old_len
        && prefix < new_len
        && logical_line_has_newline(prefix, old_len, old_ends_nl)
            == logical_line_has_newline(prefix, new_len, new_ends_nl)
        && strip_trailing_line_break(old_rope.line(prefix))
            == strip_trailing_line_break(new_rope.line(prefix))
    {
        prefix += 1;
    }

    let old_end_byte = old_total_bytes.saturating_sub(suffix_bytes);
    let new_end_byte = new_total_bytes.saturating_sub(suffix_bytes);
    let old_end_line = old_rope
        .byte_to_line(old_end_byte.min(old_total_bytes))
        .saturating_add(1)
        .min(old_len);
    let new_end_line = new_rope
        .byte_to_line(new_end_byte.min(new_total_bytes))
        .saturating_add(1)
        .min(new_len);

    let mut suffix = old_len
        .saturating_sub(old_end_line)
        .min(new_len.saturating_sub(new_end_line))
        .min(old_len - prefix)
        .min(new_len - prefix);
    while suffix > 0
        && logical_line_has_newline(old_len - suffix, old_len, old_ends_nl)
            != logical_line_has_newline(new_len - suffix, new_len, new_ends_nl)
    {
        suffix -= 1;
    }
    while suffix < (old_len - prefix)
        && suffix < (new_len - prefix)
        && logical_line_has_newline(old_len - 1 - suffix, old_len, old_ends_nl)
            == logical_line_has_newline(new_len - 1 - suffix, new_len, new_ends_nl)
        && strip_trailing_line_break(old_rope.line(old_len - 1 - suffix))
            == strip_trailing_line_break(new_rope.line(new_len - 1 - suffix))
    {
        suffix += 1;
    }

    let old_mid_len = old_len - suffix - prefix;
    let new_mid_len = new_len - suffix - prefix;
    if old_mid_len == 0 && new_mid_len == 0 {
        return DiffPlan {
            left_len: old_len,
            right_len: new_len,
            hunks: Vec::new(),
        };
    }

    if old_mid_len == 0 || new_mid_len == 0 || old_mid_len + new_mid_len > MAX_MYERS_EDIT_DISTANCE * 2
    {
        return DiffPlan {
            left_len: old_len,
            right_len: new_len,
            hunks: vec![RawHunk {
                old_start: prefix as u32,
                old_count: old_mid_len as u32,
                new_start: prefix as u32,
                new_count: new_mid_len as u32,
            }],
        };
    }

    let old_mid = collect_line_range_with_nl(old_rope, prefix, old_len - suffix, old_len, old_ends_nl);
    let new_mid = collect_line_range_with_nl(new_rope, prefix, new_len - suffix, new_len, new_ends_nl);

    let Some(ops) = myers_diff_ops(&old_mid, &new_mid, MAX_MYERS_EDIT_DISTANCE) else {
        return DiffPlan {
            left_len: old_len,
            right_len: new_len,
            hunks: vec![RawHunk {
                old_start: prefix as u32,
                old_count: old_mid_len as u32,
                new_start: prefix as u32,
                new_count: new_mid_len as u32,
            }],
        };
    };

    let mut hunks = Vec::new();
    let mut i = 0_usize;
    let mut old_cursor = prefix;
    let mut new_cursor = prefix;
    while i < ops.len() {
        if ops[i] == DiffOp::Equal {
            old_cursor += 1;
            new_cursor += 1;
            i += 1;
            continue;
        }
        let hunk_old_start = old_cursor;
        let hunk_new_start = new_cursor;
        let mut del_count = 0_usize;
        let mut ins_count = 0_usize;
        while i < ops.len() && ops[i] != DiffOp::Equal {
            match ops[i] {
                DiffOp::Delete => {
                    del_count += 1;
                    old_cursor += 1;
                }
                DiffOp::Insert => {
                    ins_count += 1;
                    new_cursor += 1;
                }
                DiffOp::Equal => {}
            }
            i += 1;
        }
        hunks.push(RawHunk {
            old_start: hunk_old_start as u32,
            old_count: del_count as u32,
            new_start: hunk_new_start as u32,
            new_count: ins_count as u32,
        });
    }

    DiffPlan {
        left_len: old_len,
        right_len: new_len,
        hunks,
    }
}

fn emit_unchanged_run(
    rows: &mut Vec<AlignedDiffRow>,
    left_start: usize,
    right_start: usize,
    count: usize,
    at_doc_start: bool,
    at_doc_end: bool,
    collapse_threshold: Option<u32>,
) {
    if count == 0 {
        return;
    }

    if let Some(threshold) = collapse_threshold
        && count > threshold as usize
    {
        let keep_start = if at_doc_start {
            0
        } else {
            DEFAULT_COLLAPSE_CONTEXT_LINES.min(count)
        };
        let keep_end = if at_doc_end {
            0
        } else {
            DEFAULT_COLLAPSE_CONTEXT_LINES.min(count.saturating_sub(keep_start))
        };
        let hidden = count.saturating_sub(keep_start + keep_end);
        if hidden > 0 {
            for offset in 0..keep_start {
                rows.push(AlignedDiffRow {
                    left_line: Some((left_start + offset) as u32),
                    right_line: Some((right_start + offset) as u32),
                    kind: DiffRowKind::Unchanged,
                    left_char_highlights: Vec::new(),
                    right_char_highlights: Vec::new(),
                    hunk_index: None,
                });
            }
            rows.push(AlignedDiffRow {
                left_line: Some((left_start + keep_start) as u32),
                right_line: Some((right_start + keep_start) as u32),
                kind: DiffRowKind::Collapsed {
                    hidden_count: hidden as u32,
                },
                left_char_highlights: Vec::new(),
                right_char_highlights: Vec::new(),
                hunk_index: None,
            });
            for offset in (count - keep_end)..count {
                rows.push(AlignedDiffRow {
                    left_line: Some((left_start + offset) as u32),
                    right_line: Some((right_start + offset) as u32),
                    kind: DiffRowKind::Unchanged,
                    left_char_highlights: Vec::new(),
                    right_char_highlights: Vec::new(),
                    hunk_index: None,
                });
            }
            return;
        }
    }

    rows.reserve(count);
    for offset in 0..count {
        rows.push(AlignedDiffRow {
            left_line: Some((left_start + offset) as u32),
            right_line: Some((right_start + offset) as u32),
            kind: DiffRowKind::Unchanged,
            left_char_highlights: Vec::new(),
            right_char_highlights: Vec::new(),
            hunk_index: None,
        });
    }
}

/// Computes UTF-8 char-boundary-safe line-local byte highlight ranges for a modified line pair.
fn compute_inline_char_highlights(left: &str, right: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    if left == right {
        return (Vec::new(), Vec::new());
    }
    let lb = left.as_bytes();
    let rb = right.as_bytes();
    let min_len = lb.len().min(rb.len());

    let mut prefix = 0_usize;
    while prefix < min_len && lb[prefix] == rb[prefix] {
        prefix += 1;
    }
    while prefix > 0 && (!left.is_char_boundary(prefix) || !right.is_char_boundary(prefix)) {
        prefix -= 1;
    }

    let mut suffix = 0_usize;
    let max_suffix = min_len.saturating_sub(prefix);
    while suffix < max_suffix && lb[lb.len() - 1 - suffix] == rb[rb.len() - 1 - suffix] {
        suffix += 1;
    }
    while suffix > 0
        && (!left.is_char_boundary(lb.len() - suffix) || !right.is_char_boundary(rb.len() - suffix))
    {
        suffix -= 1;
    }

    let l_end = lb.len() - suffix;
    let r_end = rb.len() - suffix;
    let l_mid = &left[prefix..l_end];
    let r_mid = &right[prefix..r_end];

    let l_chars: Vec<(usize, char)> = l_mid.char_indices().collect();
    let r_chars: Vec<(usize, char)> = r_mid.char_indices().collect();

    if l_chars.len() <= MAX_INLINE_CHAR_DIFF_LEN
        && r_chars.len() <= MAX_INLINE_CHAR_DIFF_LEN
        && !l_chars.is_empty()
        && !r_chars.is_empty()
    {
        let l_vals: Vec<char> = l_chars.iter().map(|&(_, c)| c).collect();
        let r_vals: Vec<char> = r_chars.iter().map(|&(_, c)| c).collect();
        if let Some(ops) = myers_diff_ops(&l_vals, &r_vals, MAX_INLINE_CHAR_DIFF_LEN) {
            let mut l_ranges: Vec<Range<usize>> = Vec::new();
            let mut r_ranges: Vec<Range<usize>> = Vec::new();
            let mut li = 0_usize;
            let mut ri = 0_usize;
            for op in ops {
                match op {
                    DiffOp::Equal => {
                        li += 1;
                        ri += 1;
                    }
                    DiffOp::Delete => {
                        let start = prefix + l_chars[li].0;
                        let end = prefix + l_chars[li].0 + l_chars[li].1.len_utf8();
                        push_merged_range(&mut l_ranges, start..end);
                        li += 1;
                    }
                    DiffOp::Insert => {
                        let start = prefix + r_chars[ri].0;
                        let end = prefix + r_chars[ri].0 + r_chars[ri].1.len_utf8();
                        push_merged_range(&mut r_ranges, start..end);
                        ri += 1;
                    }
                }
            }
            return (l_ranges, r_ranges);
        }
    }

    let l_ranges = if prefix < l_end {
        std::iter::once(prefix..l_end).collect()
    } else {
        Vec::new()
    };
    let r_ranges = if prefix < r_end {
        std::iter::once(prefix..r_end).collect()
    } else {
        Vec::new()
    };
    (l_ranges, r_ranges)
}

fn push_merged_range(ranges: &mut Vec<Range<usize>>, next: Range<usize>) {
    if next.start >= next.end {
        return;
    }
    if let Some(last) = ranges.last_mut()
        && last.end == next.start
    {
        last.end = next.end;
        return;
    }
    ranges.push(next);
}

fn diff_ropes(old_rope: &Rope, new_rope: &Rope) -> Vec<(u32, LineDiffMark)> {
    let old_len = old_rope.len_lines();
    let new_len = new_rope.len_lines();

    // Fast path: find the first/last differing byte offsets via chunked slice comparison,
    // turning unchanged 100k-line prefix/suffix scans into O(1)/SIMD memcmp time with zero alloc.
    let (prefix_byte, suffix_bytes) = find_changed_byte_window(old_rope, new_rope);
    let old_total_bytes = old_rope.len_bytes();
    let new_total_bytes = new_rope.len_bytes();
    if prefix_byte >= old_total_bytes && prefix_byte >= new_total_bytes {
        return Vec::new();
    }

    let mut prefix = old_rope
        .byte_to_line(prefix_byte.min(old_total_bytes))
        .min(new_rope.byte_to_line(prefix_byte.min(new_total_bytes)))
        .min(old_len)
        .min(new_len);
    while prefix < old_len
        && prefix < new_len
        && strip_trailing_line_break(old_rope.line(prefix))
            == strip_trailing_line_break(new_rope.line(prefix))
    {
        prefix += 1;
    }

    let old_end_byte = old_total_bytes.saturating_sub(suffix_bytes);
    let new_end_byte = new_total_bytes.saturating_sub(suffix_bytes);
    let old_end_line = old_rope
        .byte_to_line(old_end_byte.min(old_total_bytes))
        .saturating_add(1)
        .min(old_len);
    let new_end_line = new_rope
        .byte_to_line(new_end_byte.min(new_total_bytes))
        .saturating_add(1)
        .min(new_len);

    let mut suffix = old_len
        .saturating_sub(old_end_line)
        .min(new_len.saturating_sub(new_end_line))
        .min(old_len - prefix)
        .min(new_len - prefix);
    while suffix < (old_len - prefix)
        && suffix < (new_len - prefix)
        && strip_trailing_line_break(old_rope.line(old_len - 1 - suffix))
            == strip_trailing_line_break(new_rope.line(new_len - 1 - suffix))
    {
        suffix += 1;
    }

    let old_mid_len = old_len - suffix - prefix;
    let new_mid_len = new_len - suffix - prefix;
    if old_mid_len == 0 && new_mid_len == 0 {
        return Vec::new();
    }
    if old_mid_len == 0 {
        return (0..new_mid_len)
            .map(|i| ((prefix + i) as u32, LineDiffMark::Added))
            .collect();
    }
    if new_mid_len == 0 {
        let marker_line = prefix.saturating_sub(1) as u32;
        return vec![(marker_line, LineDiffMark::RemovedBelow)];
    }

    // If the changed window itself is huge, fall back without allocating full line arrays.
    if old_mid_len + new_mid_len > MAX_MYERS_EDIT_DISTANCE * 2 {
        return fallback_hunk_marks(prefix, old_mid_len, new_mid_len);
    }

    let old_mid = collect_line_range(old_rope, prefix, old_len - suffix);
    let new_mid = collect_line_range(new_rope, prefix, new_len - suffix);

    let Some(ops) = myers_diff_ops(&old_mid, &new_mid, MAX_MYERS_EDIT_DISTANCE) else {
        return fallback_hunk_marks(prefix, old_mid.len(), new_mid.len());
    };

    let mut marks = Vec::new();
    let mut i = 0_usize;
    let mut new_cursor = prefix;

    while i < ops.len() {
        if ops[i] == DiffOp::Equal {
            new_cursor += 1;
            i += 1;
            continue;
        }
        let mut del_count = 0_usize;
        let mut ins_count = 0_usize;
        let hunk_start = new_cursor;
        while i < ops.len() && ops[i] != DiffOp::Equal {
            match ops[i] {
                DiffOp::Delete => del_count += 1,
                DiffOp::Insert => {
                    ins_count += 1;
                    new_cursor += 1;
                }
                DiffOp::Equal => {}
            }
            i += 1;
        }
        append_hunk_marks(&mut marks, hunk_start, del_count, ins_count);
    }

    marks
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiffOp {
    Equal,
    Delete,
    Insert,
}

fn append_hunk_marks(
    marks: &mut Vec<(u32, LineDiffMark)>,
    hunk_start: usize,
    del_count: usize,
    ins_count: usize,
) {
    if del_count == 0 {
        for offset in 0..ins_count {
            marks.push(((hunk_start + offset) as u32, LineDiffMark::Added));
        }
    } else if ins_count == 0 {
        let marker = hunk_start.saturating_sub(1) as u32;
        marks.push((marker, LineDiffMark::RemovedBelow));
    } else {
        let modified = del_count.min(ins_count);
        for offset in 0..modified {
            marks.push(((hunk_start + offset) as u32, LineDiffMark::Modified));
        }
        for offset in modified..ins_count {
            marks.push(((hunk_start + offset) as u32, LineDiffMark::Added));
        }
    }
}

fn fallback_hunk_marks(prefix: usize, old_len: usize, new_len: usize) -> Vec<(u32, LineDiffMark)> {
    let mut marks = Vec::with_capacity(new_len);
    append_hunk_marks(&mut marks, prefix, old_len, new_len);
    marks
}

fn find_changed_byte_window(old_rope: &Rope, new_rope: &Rope) -> (usize, usize) {
    let mut old_chunks = old_rope.chunks().map(str::as_bytes);
    let mut new_chunks = new_rope.chunks().map(str::as_bytes);
    let mut old_cur = old_chunks.next().unwrap_or(&[]);
    let mut new_cur = new_chunks.next().unwrap_or(&[]);
    let mut prefix = 0_usize;

    loop {
        if old_cur.is_empty() {
            match old_chunks.next() {
                Some(c) => old_cur = c,
                None => break,
            }
        }
        if new_cur.is_empty() {
            match new_chunks.next() {
                Some(c) => new_cur = c,
                None => break,
            }
        }
        let step = old_cur.len().min(new_cur.len());
        if old_cur[..step] == new_cur[..step] {
            prefix += step;
            old_cur = &old_cur[step..];
            new_cur = &new_cur[step..];
        } else {
            let diff = old_cur[..step]
                .iter()
                .zip(&new_cur[..step])
                .position(|(a, b)| a != b)
                .unwrap_or(0);
            prefix += diff;
            break;
        }
    }

    let old_rem = old_rope.len_bytes().saturating_sub(prefix);
    let new_rem = new_rope.len_bytes().saturating_sub(prefix);
    let max_suffix = old_rem.min(new_rem);
    let mut suffix = 0_usize;
    let mut old_tail = old_rope.len_bytes();
    let mut new_tail = new_rope.len_bytes();

    while suffix < max_suffix {
        let (oc, ob, _, _) = old_rope.chunk_at_byte(old_tail.saturating_sub(1));
        let (nc, nb, _, _) = new_rope.chunk_at_byte(new_tail.saturating_sub(1));
        let o_bytes = &oc.as_bytes()[..old_tail - ob];
        let n_bytes = &nc.as_bytes()[..new_tail - nb];
        let step = o_bytes.len().min(n_bytes.len()).min(max_suffix - suffix);
        if step == 0 {
            break;
        }
        let o_slice = &o_bytes[o_bytes.len() - step..];
        let n_slice = &n_bytes[n_bytes.len() - step..];
        if o_slice == n_slice {
            suffix += step;
            old_tail -= step;
            new_tail -= step;
        } else {
            let diff = o_slice
                .iter()
                .rev()
                .zip(n_slice.iter().rev())
                .position(|(a, b)| a != b)
                .unwrap_or(0);
            suffix += diff;
            break;
        }
    }

    (prefix, suffix)
}

fn collect_line_range_with_nl(
    rope: &Rope,
    start: usize,
    end: usize,
    logical_len: usize,
    ends_with_nl: bool,
) -> Vec<(Cow<'_, str>, bool)> {
    (start..end)
        .map(|i| {
            let slice = strip_trailing_line_break(rope.line(i));
            let text = match slice.as_str() {
                Some(s) => Cow::Borrowed(s),
                None => Cow::Owned(slice.to_string()),
            };
            (text, logical_line_has_newline(i, logical_len, ends_with_nl))
        })
        .collect()
}

fn collect_line_range(rope: &Rope, start: usize, end: usize) -> Vec<Cow<'_, str>> {
    (start..end)
        .map(|i| {
            let slice = strip_trailing_line_break(rope.line(i));
            match slice.as_str() {
                Some(s) => Cow::Borrowed(s),
                None => Cow::Owned(slice.to_string()),
            }
        })
        .collect()
}

/// Bounded Myers O((N+M)D) shortest edit script over comparable slices.
fn myers_diff_ops<T: PartialEq>(old: &[T], new: &[T], max_d: usize) -> Option<Vec<DiffOp>> {
    let n = old.len();
    let m = new.len();
    let max_sum = (n + m).min(max_d);
    let offset = max_sum as isize;
    let mut v = vec![0_isize; 2 * max_sum + 1];
    let mut trace: Vec<Vec<isize>> = Vec::new();

    let mut found_d = None;
    'outer: for d in 0..=max_sum {
        trace.push(v.clone());
        let d_i = d as isize;
        let mut k = -d_i;
        while k <= d_i {
            let idx = (k + offset) as usize;
            let mut x = if k == -d_i || (k != d_i && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = x - k;
            while (x as usize) < n && (y as usize) < m && old[x as usize] == new[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if (x as usize) >= n && (y as usize) >= m {
                found_d = Some(d);
                break 'outer;
            }
            k += 2;
        }
    }

    let d_final = found_d?;
    let mut ops = Vec::with_capacity(n + m);
    let mut x = n as isize;
    let mut y = m as isize;

    for d in (1..=d_final).rev() {
        let prev_v = &trace[d];
        let k = x - y;
        let d_i = d as isize;
        let idx = (k + offset) as usize;
        let prev_k = if k == -d_i || (k != d_i && prev_v[idx - 1] < prev_v[idx + 1]) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = prev_v[(prev_k + offset) as usize];
        let prev_y = prev_x - prev_k;

        while x > prev_x && y > prev_y {
            ops.push(DiffOp::Equal);
            x -= 1;
            y -= 1;
        }
        if x == prev_x {
            ops.push(DiffOp::Insert);
            y -= 1;
        } else {
            ops.push(DiffOp::Delete);
            x -= 1;
        }
    }

    while x > 0 && y > 0 {
        ops.push(DiffOp::Equal);
        x -= 1;
        y -= 1;
    }
    while x > 0 {
        ops.push(DiffOp::Delete);
        x -= 1;
    }
    while y > 0 {
        ops.push(DiffOp::Insert);
        y -= 1;
    }

    ops.reverse();
    Some(ops)
}
