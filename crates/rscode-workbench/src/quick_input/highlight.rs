//! Zero-allocation stack-bitmask fuzzy/tokenized match highlighter for Quick Input rows
//! (`ADR-0008` Decision C / `DRS-343`).

use cpui::{Color, Ui};

/// Stack-allocated 128-character match bitmask (zero heap allocations per rendered row).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MatchMask {
    bits: u128,
}

impl MatchMask {
    /// Empty match mask with no highlighted characters.
    pub const EMPTY: Self = Self { bits: 0 };

    /// Marks character index `idx` (`0..128`) as matched.
    #[inline]
    pub fn set(&mut self, idx: usize) {
        if idx < 128 {
            self.bits |= 1_u128 << idx;
        }
    }

    /// Returns `true` when character index `idx` (`0..128`) is marked as matched.
    #[inline]
    #[must_use]
    pub const fn is_set(self, idx: usize) -> bool {
        if idx < 128 {
            (self.bits & (1_u128 << idx)) != 0
        } else {
            false
        }
    }

    /// Returns `true` when no character indices are marked.
    #[inline]
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.bits == 0
    }
}

/// Computes a stack-allocated [`MatchMask`] for `label` against the stripped Quick Input `query`.
///
/// Strategy (matches VS Code `1.151.1` Command Palette highlighting with zero heap allocations):
/// 1. Full case-insensitive contiguous substring match (e.g. `"View: Close All"` -> exact span).
/// 2. Whitespace-tokenized contiguous substring match per token (e.g. `"View: Close All"` on
///    `"View: Close Editor in All Groups"` highlights `"View: Close"` and `"All"`).
/// 3. Ordered character-subsequence fallback for single-word fuzzy queries.
#[must_use]
pub fn compute_match_mask(label: &str, query: &str) -> MatchMask {
    let trimmed = query.trim();
    if trimmed.is_empty() || label.is_empty() {
        return MatchMask::EMPTY;
    }

    let mut mask = MatchMask::EMPTY;
    if mark_contiguous_ci(label, trimmed, 0, &mut mask) {
        return mask;
    }

    // filters.ts charactersMatch permits a space for a colon but only paints exact matches.
    if let Some(word) = trimmed.strip_suffix(':')
        && mark_contiguous_ci(label, word, 0, &mut mask)
    {
        return mask;
    }

    // Tokenized pass (preserves exact multi-word spans like "View: Close" + "All").
    let mut matched_any = false;
    let mut search_from = 0usize;
    let mut prev_end: Option<usize> = None;
    let mut token_count = 0usize;
    for tok in trimmed.split_whitespace() {
        token_count += 1;
        if let Some((start_char, end_char)) = find_and_mark_contiguous_ci(label, tok, search_from, &mut mask) {
            if let Some(pe) = prev_end
                && start_char > pe
                && label
                    .chars()
                    .skip(pe)
                    .take(start_char - pe)
                    .all(char::is_whitespace)
            {
                for k in pe..start_char {
                    mask.set(k);
                }
            }
            prev_end = Some(end_char);
            search_from = end_char;
            matched_any = true;
        } else if find_and_mark_contiguous_ci(label, tok, 0, &mut mask).is_some() {
            matched_any = true;
        }
    }
    if matched_any {
        return mask;
    }

    // Fuzzy subsequence fallback for single-token queries.
    if token_count == 1 {
        mark_subsequence_ci(label, trimmed, &mut mask);
    }
    mask
}

#[inline]
fn char_eq_ci(a: char, b: char) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(&b)
    } else {
        a.to_lowercase().eq(b.to_lowercase())
    }
}

fn mark_contiguous_ci(label: &str, needle: &str, start_char: usize, mask: &mut MatchMask) -> bool {
    find_and_mark_contiguous_ci(label, needle, start_char, mask).is_some()
}

fn find_and_mark_contiguous_ci(
    label: &str,
    needle: &str,
    start_char: usize,
    mask: &mut MatchMask,
) -> Option<(usize, usize)> {
    let needle_len = needle.chars().count();
    if needle_len == 0 {
        return None;
    }
    let mut idx = 0usize;
    let mut label_iter = label.chars();
    while idx < start_char {
        label_iter.next()?;
        idx += 1;
    }

    let mut cur_start = idx;
    let mut remaining = label_iter;
    loop {
        let mut l = remaining.clone();
        let n = needle.chars();
        let mut matched = 0usize;
        let mut ok = true;
        for nc in n {
            match l.next() {
                Some(lc) if char_eq_ci(lc, nc) => matched += 1,
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && matched == needle_len {
            for k in cur_start..(cur_start + needle_len) {
                mask.set(k);
            }
            return Some((cur_start, cur_start + needle_len));
        }
        if remaining.next().is_none() {
            break;
        }
        cur_start += 1;
    }
    None
}

fn mark_subsequence_ci(label: &str, needle: &str, mask: &mut MatchMask) -> bool {
    let mut temp = MatchMask::EMPTY;
    let mut n = needle.chars().peekable();
    for (idx, lc) in label.chars().enumerate() {
        let Some(&nc) = n.peek() else {
            break;
        };
        if char_eq_ci(lc, nc) {
            temp.set(idx);
            n.next();
        }
    }
    if n.peek().is_none() {
        *mask = temp;
        true
    } else {
        false
    }
}

/// Renders `text` with contiguous matched runs styled in bold `highlight_fg` and unmatched
/// runs in regular `base_fg`, performing **zero heap allocations**.
pub fn render_highlighted_label(
    ui: &mut Ui<'_>,
    text: &str,
    mask: MatchMask,
    base_fg: Color,
    highlight_fg: Color,
    text_size: f32,
) {
    if mask.is_empty() {
        ui.text(text)
            .text_size(text_size)
            .truncate()
            .text_color(base_fg);
        return;
    }

    ui.row().items_center().children(|ui| {
        let mut run_start = 0usize;
        let mut run_matched = false;
        let mut started = false;

        for (char_idx, (byte_idx, _)) in text.char_indices().enumerate() {
            let is_hit = mask.is_set(char_idx);
            if !started {
                started = true;
                run_start = byte_idx;
                run_matched = is_hit;
            } else if is_hit != run_matched {
                let slice = &text[run_start..byte_idx];
                emit_run(ui, slice, run_matched, base_fg, highlight_fg, text_size);
                run_start = byte_idx;
                run_matched = is_hit;
            }
        }
        if started && run_start < text.len() {
            let slice = &text[run_start..];
            emit_run(ui, slice, run_matched, base_fg, highlight_fg, text_size);
        }
    });
}

#[inline]
fn emit_run(
    ui: &mut Ui<'_>,
    slice: &str,
    matched: bool,
    base_fg: Color,
    highlight_fg: Color,
    text_size: f32,
) {
    if matched {
        ui.text(slice)
            .text_size(text_size)
            .font_bold()
            .text_color(highlight_fg);
    } else {
        ui.text(slice).text_size(text_size).text_color(base_fg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_tokenized_command_highlights() {
        let m1 = compute_match_mask("View: Close All Editor Groups", "View: Close All");
        for i in 0.."View: Close All".len() {
            assert!(m1.is_set(i), "expected char {i} highlighted");
        }
        assert!(!m1.is_set("View: Close All".len() + 1));

        let label = "View: Close Editor in All Groups";
        let m2 = compute_match_mask(label, "View: Close All");
        for i in 0.."View: Close".len() {
            assert!(m2.is_set(i), "expected prefix char {i} highlighted");
        }
        let all_pos = label.find("All").unwrap();
        for i in all_pos..all_pos + 3 {
            assert!(m2.is_set(i), "expected token char {i} highlighted");
        }
        assert!(!m2.is_set(label.find("Editor").unwrap()));
    }

    #[test]
    fn fuzzy_subsequence_fallback_works() {
        let m = compute_match_mask("Toggle Sidebar", "tsb");
        assert!(m.is_set(0)); // T
        assert!(m.is_set(7)); // S
        assert!(m.is_set(11)); // b
        assert!(!m.is_set(1));
    }
}
