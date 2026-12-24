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
