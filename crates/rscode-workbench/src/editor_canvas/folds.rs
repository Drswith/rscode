//! Collapsed fold range helpers and O(folds) display-row <-> buffer-line projections.

use std::collections::BTreeSet;

use rscode_syntax::FoldRange;

/// Builds sorted, merged hidden 0-based line ranges into `out` without reallocating.
pub fn hidden_ranges_into(
    folds: &[FoldRange],
    folded_starts: &BTreeSet<u32>,
    out: &mut Vec<(u32, u32)>,
) {
    out.clear();
    if folded_starts.is_empty() || folds.is_empty() {
        return;
    }
    for fold in folds {
        if folded_starts.contains(&fold.start_line) && fold.end_line > fold.start_line {
            out.push((fold.start_line + 1, fold.end_line));
        }
    }
    if out.len() <= 1 {
        return;
    }
    out.sort_unstable();
    let mut write_idx = 0_usize;
    for read_idx in 1..out.len() {
        let (s, e) = out[read_idx];
        if s <= out[write_idx].1.saturating_add(1) {
            out[write_idx].1 = out[write_idx].1.max(e);
        } else {
            write_idx += 1;
            out[write_idx] = (s, e);
        }
    }
    out.truncate(write_idx + 1);
}

/// Builds sorted, merged hidden 0-based line ranges `(first_hidden, last_hidden)` from collapsed folds.
#[must_use]
pub fn hidden_ranges_from_folds(
    folds: &[FoldRange],
    folded_starts: &BTreeSet<u32>,
) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    hidden_ranges_into(folds, folded_starts, &mut out);
    out
}

/// Maps a 0-based visual display row (after collapsing folds) to a 0-based buffer line.
///
/// Runs in `O(1)` when `hidden_ranges` is empty and `O(active_folds)` otherwise.
#[must_use]
pub fn display_row_to_buffer_line(
    display_row: u32,
    line_count: u32,
    hidden_ranges: &[(u32, u32)],
) -> Option<u32> {
    if line_count == 0 {
        return None;
    }
    if hidden_ranges.is_empty() {
        return (display_row < line_count).then_some(display_row);
    }
    let mut target = display_row;
    for &(s, e) in hidden_ranges {
        if target < s {
            break;
        }
        let span = e.saturating_sub(s).saturating_add(1);
        target = target.saturating_add(span);
    }
    (target < line_count).then_some(target)
}

/// Maps a 0-based buffer line to its 0-based visual display row (skipping hidden lines).
///
/// Returns `None` if `line` itself lies inside a collapsed fold region.
#[must_use]
pub fn buffer_line_to_display_row(line: u32, hidden_ranges: &[(u32, u32)]) -> Option<u32> {
    if hidden_ranges.is_empty() {
        return Some(line);
    }
    let mut hidden_before = 0_u32;
    for &(s, e) in hidden_ranges {
        if line < s {
            break;
        }
        if line <= e {
            return None;
        }
        hidden_before = hidden_before.saturating_add(e - s + 1);
    }
    Some(line.saturating_sub(hidden_before))
}

/// Returns total visible display rows after subtracting collapsed fold regions.
#[must_use]
pub fn total_display_rows(line_count: u32, hidden_ranges: &[(u32, u32)]) -> u32 {
    let hidden: u32 = hidden_ranges
        .iter()
        .map(|&(s, e)| {
            if s >= line_count {
                0
            } else {
                e.min(line_count - 1).saturating_sub(s).saturating_add(1)
            }
        })
        .sum();
    line_count.saturating_sub(hidden).max(1)
}

/// Collects up to `max_rows` visible 0-based buffer lines into `out` without reallocating.
pub fn collect_visible_lines_into(
    first_display_row: u32,
    max_rows: usize,
    line_count: u32,
    hidden_ranges: &[(u32, u32)],
    out: &mut Vec<(u32, u32)>,
) {
    out.clear();
    let Some(mut line) = display_row_to_buffer_line(first_display_row, line_count, hidden_ranges)
    else {
        return;
    };
    let mut range_idx = hidden_ranges.partition_point(|&(_, e)| e < line);
    for row_offset in 0..max_rows {
        while range_idx < hidden_ranges.len() && line >= hidden_ranges[range_idx].0 {
            if line <= hidden_ranges[range_idx].1 {
                line = hidden_ranges[range_idx].1.saturating_add(1);
            }
            range_idx += 1;
        }
        if line >= line_count {
            break;
        }
        out.push((first_display_row + row_offset as u32, line));
        line = line.saturating_add(1);
    }
}

/// Collects up to `max_rows` visible 0-based buffer lines starting at `first_display_row`.
#[must_use]
pub fn collect_visible_lines(
    first_display_row: u32,
    max_rows: usize,
    line_count: u32,
    hidden_ranges: &[(u32, u32)],
) -> Vec<(u32, u32)> {
    let mut out = Vec::with_capacity(max_rows);
    collect_visible_lines_into(first_display_row, max_rows, line_count, hidden_ranges, &mut out);
    out
}
