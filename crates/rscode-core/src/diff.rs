//! Saved-baseline vs current-rope gutter line diffing.

use std::borrow::Cow;

use ropey::Rope;

use crate::buffer::{TextBuffer, strip_trailing_line_break};

const MAX_MYERS_EDIT_DISTANCE: usize = 512;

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

fn diff_ropes(old_rope: &Rope, new_rope: &Rope) -> Vec<(u32, LineDiffMark)> {
    let old_lines = collect_lines(old_rope);
    let new_lines = collect_lines(new_rope);
    let old_len = old_lines.len();
    let new_len = new_lines.len();

    let mut prefix = 0_usize;
    while prefix < old_len && prefix < new_len && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }

    let mut suffix = 0_usize;
    while suffix < (old_len - prefix)
        && suffix < (new_len - prefix)
        && old_lines[old_len - 1 - suffix] == new_lines[new_len - 1 - suffix]
    {
        suffix += 1;
    }

    let old_mid = &old_lines[prefix..(old_len - suffix)];
    let new_mid = &new_lines[prefix..(new_len - suffix)];

    if old_mid.is_empty() && new_mid.is_empty() {
        return Vec::new();
    }
    if old_mid.is_empty() {
        return (0..new_mid.len())
            .map(|i| ((prefix + i) as u32, LineDiffMark::Added))
            .collect();
    }
    if new_mid.is_empty() {
        let marker_line = prefix.saturating_sub(1) as u32;
        return vec![(marker_line, LineDiffMark::RemovedBelow)];
    }

    let Some(ops) = myers_diff_ops(old_mid, new_mid, MAX_MYERS_EDIT_DISTANCE) else {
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

fn collect_lines(rope: &Rope) -> Vec<Cow<'_, str>> {
    (0..rope.len_lines())
        .map(|i| {
            let slice = strip_trailing_line_break(rope.line(i));
            match slice.as_str() {
                Some(s) => Cow::Borrowed(s),
                None => Cow::Owned(slice.to_string()),
            }
        })
        .collect()
}

/// Bounded Myers O((N+M)D) shortest edit script over line slices.
fn myers_diff_ops(old: &[Cow<'_, str>], new: &[Cow<'_, str>], max_d: usize) -> Option<Vec<DiffOp>> {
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
