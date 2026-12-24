//! High-speed bitmask-prefiltered fuzzy file matcher for Quick Open (`Cmd/Ctrl+P`).

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;
use std::path::{Path, PathBuf};

use rscode_syntax::LanguageId;

/// Ranked Quick Open (`Cmd/Ctrl+P`) fuzzy match candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickOpenCandidate {
    /// Workspace-relative file path.
    pub rel_path: PathBuf,
    /// File basename.
    pub name: String,
    /// Relevance score (higher is better).
    pub score: i32,
    /// Matched character indices within the normalized (`/`-separated) relative path string.
    pub match_positions: Vec<usize>,
    /// Detected language ID for icon and syntax hints.
    pub language: LanguageId,
}

/// Pre-indexed metadata for one workspace file.
#[derive(Clone, Debug)]
pub(crate) struct FuzzyEntry {
    pub(crate) rel_path: PathBuf,
    pub(crate) rel_path_str: String,
    pub(crate) path_lower: Vec<u8>,
    pub(crate) name: String,
    pub(crate) name_start: usize,
    pub(crate) mask: u32,
    pub(crate) name_mask: u32,
    pub(crate) is_ascii: bool,
    pub(crate) language: LanguageId,
}

impl FuzzyEntry {
    pub(crate) fn new(rel_path: PathBuf) -> Self {
        let rel_path_str = normalize_rel_path(&rel_path);
        let name = rel_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| rel_path_str.clone());
        let name_start = rel_path_str.rfind('/').map_or(0, |idx| idx + 1);
        let is_ascii = rel_path_str.is_ascii();
        let path_lower = if is_ascii {
            rel_path_str
                .bytes()
                .map(|b| b.to_ascii_lowercase())
                .collect()
        } else {
            rel_path_str.to_lowercase().into_bytes()
        };
        let mask = compute_str_mask(&rel_path_str);
        let name_mask = compute_str_mask(&rel_path_str[name_start..]);
        let language = LanguageId::from_path(&rel_path);
        Self {
            rel_path,
            rel_path_str,
            path_lower,
            name,
            name_start,
            mask,
            name_mask,
            is_ascii,
            language,
        }
    }
}

/// Contiguous fuzzy search index backing `Cmd/Ctrl+P` Quick Open.
#[derive(Clone, Debug, Default)]
pub(crate) struct FuzzyIndex {
    entries: Vec<FuzzyEntry>,
}

impl FuzzyIndex {
    pub(crate) fn from_rel_paths(mut paths: Vec<PathBuf>) -> Self {
        paths.sort_by(|a, b| {
            let sa = normalize_rel_path(a);
            let sb = normalize_rel_path(b);
            sa.cmp(&sb)
        });
        paths.dedup();
        let entries = paths.into_iter().map(FuzzyEntry::new).collect();
        Self { entries }
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn rel_paths_snapshot(&self) -> Vec<PathBuf> {
        self.entries.iter().map(|e| e.rel_path.clone()).collect()
    }

    pub(crate) fn insert(&mut self, rel_path: PathBuf) {
        if self.entries.iter().any(|e| e.rel_path == rel_path) {
            return;
        }
        self.entries.push(FuzzyEntry::new(rel_path));
    }

    pub(crate) fn remove(&mut self, rel_path: &Path) {
        if let Some(pos) = self.entries.iter().position(|e| e.rel_path == rel_path) {
            self.entries.swap_remove(pos);
        }
    }

    pub(crate) fn remove_dir_prefix(&mut self, dir_rel: &Path) {
        self.entries.retain(|e| !e.rel_path.starts_with(dir_rel));
    }

    pub(crate) fn rename_entry(&mut self, old_rel: &Path, new_rel: &Path) {
        let mut updated = Vec::new();
        for entry in &self.entries {
            if entry.rel_path == old_rel {
                updated.push((entry.rel_path.clone(), new_rel.to_path_buf()));
            } else if let Ok(suffix) = entry.rel_path.strip_prefix(old_rel) {
                updated.push((entry.rel_path.clone(), new_rel.join(suffix)));
            }
        }
        if updated.is_empty() {
            return;
        }
        for (old, new) in updated {
            if let Some(entry) = self.entries.iter_mut().find(|e| e.rel_path == old) {
                *entry = FuzzyEntry::new(new);
            }
        }
    }

    pub(crate) fn search(&self, raw_query: &str, limit: usize) -> Vec<QuickOpenCandidate> {
        if limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }

        let trimmed = raw_query.trim();
        if trimmed.is_empty() {
            let take = limit.min(self.entries.len());
            let mut indices: Vec<usize> = (0..self.entries.len()).collect();
            if self.entries.len() > take {
                indices.select_nth_unstable_by(take, |&a, &b| {
                    cmp_entry_path(&self.entries[a], &self.entries[b])
                });
                indices.truncate(take);
            }
            indices.sort_by(|&a, &b| cmp_entry_path(&self.entries[a], &self.entries[b]));
            return indices
                .into_iter()
                .map(|idx| {
                    let e = &self.entries[idx];
                    QuickOpenCandidate {
                        rel_path: e.rel_path.clone(),
                        name: e.name.clone(),
                        score: 0,
                        match_positions: Vec::new(),
                        language: e.language,
                    }
                })
                .collect();
        }

        let normalized_query = normalize_query(trimmed);
        let query_is_ascii = normalized_query.is_ascii();
        let query_has_slash = normalized_query.contains('/');
        let query_lower_bytes = normalized_query.as_bytes();
        let query_mask = compute_ascii_lower_mask(query_lower_bytes);

        let mut heap: BinaryHeap<Reverse<HeapHit>> = BinaryHeap::with_capacity(limit + 1);

        if query_is_ascii {
            for (idx, entry) in self.entries.iter().enumerate() {
                if (entry.mask & query_mask) != query_mask {
                    continue;
                }
                let score_opt = if entry.is_ascii {
                    score_ascii_entry(entry, query_lower_bytes, query_mask, query_has_slash)
                } else {
                    let q_chars: Vec<char> = normalized_query.chars().collect();
                    score_unicode_entry(entry, &q_chars, query_has_slash)
                };
                if let Some(score) = score_opt {
                    push_top_k(
                        &mut heap,
                        HeapHit {
                            score,
                            path_len: entry.rel_path_str.len(),
                            idx,
                        },
                        limit,
                    );
                }
            }
        } else {
            let q_chars: Vec<char> = normalized_query.chars().collect();
            for (idx, entry) in self.entries.iter().enumerate() {
                if (entry.mask & query_mask) != query_mask {
                    continue;
                }
                if let Some(score) = score_unicode_entry(entry, &q_chars, query_has_slash) {
                    push_top_k(
                        &mut heap,
                        HeapHit {
                            score,
                            path_len: entry.rel_path_str.len(),
                            idx,
                        },
                        limit,
                    );
                }
            }
        }

        let mut winners: Vec<HeapHit> = heap.into_iter().map(|r| r.0).collect();
        winners.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.path_len.cmp(&b.path_len))
                .then_with(|| {
                    self.entries[a.idx]
                        .rel_path_str
                        .cmp(&self.entries[b.idx].rel_path_str)
                })
        });

        let q_chars: Option<Vec<char>> = if query_is_ascii {
            None
        } else {
            Some(normalized_query.chars().collect())
        };

        winners
            .into_iter()
            .map(|hit| {
                let entry = &self.entries[hit.idx];
                let match_positions = if query_is_ascii && entry.is_ascii {
                    positions_ascii_entry(entry, query_lower_bytes, query_mask, query_has_slash)
                } else if let Some(ref chars) = q_chars {
                    positions_unicode_entry(entry, chars, query_has_slash)
                } else {
                    let chars: Vec<char> = normalized_query.chars().collect();
                    positions_unicode_entry(entry, &chars, query_has_slash)
                };
                QuickOpenCandidate {
                    rel_path: entry.rel_path.clone(),
                    name: entry.name.clone(),
                    score: hit.score,
                    match_positions,
                    language: entry.language,
                }
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HeapHit {
    score: i32,
    path_len: usize,
    idx: usize,
}

impl Ord for HeapHit {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score
            .cmp(&other.score)
            .then_with(|| other.path_len.cmp(&self.path_len))
            .then_with(|| other.idx.cmp(&self.idx))
    }
}

impl PartialOrd for HeapHit {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline]
fn push_top_k(heap: &mut BinaryHeap<Reverse<HeapHit>>, hit: HeapHit, limit: usize) {
    if heap.len() < limit {
        heap.push(Reverse(hit));
    } else if let Some(mut min_entry) = heap.peek_mut()
        && hit > min_entry.0
    {
        *min_entry = Reverse(hit);
    }
}

fn cmp_entry_path(a: &FuzzyEntry, b: &FuzzyEntry) -> Ordering {
    a.rel_path_str
        .len()
        .cmp(&b.rel_path_str.len())
        .then_with(|| a.rel_path_str.cmp(&b.rel_path_str))
}

pub(crate) fn normalize_rel_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if raw.contains('\\') {
        raw.replace('\\', "/")
    } else {
        raw.into_owned()
    }
}

fn normalize_query(trimmed: &str) -> String {
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch == '\\' {
            out.push('/');
        } else if ch.is_ascii() {
            out.push(ch.to_ascii_lowercase());
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

#[inline]
fn byte_mask_bit(b: u8) -> u32 {
    match b {
        b'a'..=b'z' => 1u32 << (b - b'a'),
        b'A'..=b'Z' => 1u32 << (b - b'A'),
        b'0'..=b'9' => 1u32 << 26,
        b'/' | b'\\' => 1u32 << 27,
        b'.' => 1u32 << 28,
        b'_' => 1u32 << 29,
        b'-' => 1u32 << 30,
        _ => 1u32 << 31,
    }
}

fn compute_str_mask(s: &str) -> u32 {
    let mut mask = 0u32;
    if s.is_ascii() {
        for &b in s.as_bytes() {
            mask |= byte_mask_bit(b);
        }
    } else {
        for ch in s.chars() {
            if ch.is_ascii() {
                mask |= byte_mask_bit(ch as u8);
            } else {
                mask |= 1u32 << 31;
            }
        }
    }
    mask
}

fn compute_ascii_lower_mask(bytes: &[u8]) -> u32 {
    let mut mask = 0u32;
    for &b in bytes {
        mask |= byte_mask_bit(b);
    }
    mask
}

#[inline]
fn is_separator(b: u8) -> bool {
    matches!(b, b'/' | b'\\' | b'_' | b'-' | b'.' | b' ')
}

#[inline]
fn is_boundary_ascii(orig: &[u8], pos: usize, name_start: usize) -> bool {
    if pos == 0 || pos == name_start {
        return true;
    }
    let prev = orig[pos - 1];
    is_separator(prev) || (orig[pos].is_ascii_uppercase() && prev.is_ascii_lowercase())
}

#[inline]
fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let nlen = needle.len();
    if nlen == 0 || nlen > hay.len() {
        return None;
    }
    let first = needle[0];
    let last_start = hay.len() - nlen;
    let mut i = 0;
    while i <= last_start {
        if hay[i] == first && &hay[i..i + nlen] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[inline]
fn is_subsequence_ascii(hay: &[u8], needle: &[u8]) -> bool {
    let nlen = needle.len();
    let hlen = hay.len();
    if nlen > hlen {
        return false;
    }
    let mut ni = 0;
    let mut target = needle[0];
    let mut hi = 0;
    while hi < hlen {
        if hay[hi] == target {
            ni += 1;
            if ni == nlen {
                return true;
            }
            target = needle[ni];
        }
        hi += 1;
    }
    false
}

/// Computes the exact-substring bonus scaled with query length so a contiguous match
/// always beats a gapped subsequence match of the same query.
#[inline]
fn exact_match_bonus(query_len: usize, path_orig: &[u8], pos: usize, name_start: usize) -> i32 {
    let mut bonus = 400 + (query_len as i32) * 32;
    if pos == name_start {
        bonus += 160;
    } else if is_boundary_ascii(path_orig, pos, name_start) {
        bonus += 60;
    }
    if pos + query_len == path_orig.len() {
        bonus += 80;
    }
    bonus - (pos as i32).min(40)
}

fn score_ascii_entry(
    entry: &FuzzyEntry,
    query: &[u8],
    query_mask: u32,
    query_has_slash: bool,
) -> Option<i32> {
    let path_lower = entry.path_lower.as_slice();
    let path_orig = entry.rel_path_str.as_bytes();
    let name_start = entry.name_start;
    let len_penalty = (path_lower.len() as i32) / 2;

    // Fast path: match purely inside basename when query contains no `/`.
    if !query_has_slash && (entry.name_mask & query_mask) == query_mask {
        let name_lower = &path_lower[name_start..];
        if name_lower == query {
            return Some(1600 + (query.len() as i32) * 32 - len_penalty);
        }
        if is_subsequence_ascii(name_lower, query) {
            if let Some(rel_pos) = find_subslice(name_lower, query) {
                let mut bonus =
                    exact_match_bonus(query.len(), path_orig, name_start + rel_pos, name_start)
                        + 120;
                bonus -= ((name_lower.len() - query.len()) as i32).min(60);
                return Some(bonus - len_penalty);
            }
            if let Some(base_score) =
                score_ascii_subsequence(path_lower, path_orig, query, name_start, name_start)
            {
                return Some(base_score + 120 - len_penalty);
            }
        }
    }

    // Feasibility check before any substring or boundary-aware scoring.
    if !is_subsequence_ascii(path_lower, query) {
        return None;
    }

    // Exact contiguous substring in full path (e.g. "workbench/lib.rs").
    if let Some(pos) = find_subslice(path_lower, query) {
        return Some(exact_match_bonus(query.len(), path_orig, pos, name_start) - len_penalty);
    }

    score_ascii_subsequence(path_lower, path_orig, query, 0, name_start).map(|s| s - len_penalty)
}

fn score_ascii_subsequence(
    path_lower: &[u8],
    path_orig: &[u8],
    query: &[u8],
    search_from: usize,
    name_start: usize,
) -> Option<i32> {
    let first = query[0];
    let len = path_lower.len();

    // Pick at most two starts: the earliest occurrence and the earliest boundary occurrence.
    let mut first_any: Option<usize> = None;
    let mut first_boundary: Option<usize> = None;
    let mut i = search_from;
    while i < len {
        if path_lower[i] == first {
            if first_any.is_none() {
                first_any = Some(i);
            }
            if is_boundary_ascii(path_orig, i, name_start) {
                first_boundary = Some(i);
                break;
            }
        }
        i += 1;
    }

    let mut best = None;
    if let Some(b_start) = first_boundary
        && let Some(s) = score_from_start_ascii(path_lower, path_orig, query, b_start, name_start)
    {
        best = Some(s);
    }
    if let Some(a_start) = first_any
        && Some(a_start) != first_boundary
        && let Some(s) = score_from_start_ascii(path_lower, path_orig, query, a_start, name_start)
        && best.is_none_or(|prev| s > prev)
    {
        best = Some(s);
    }
    best
}

fn score_from_start_ascii(
    path_lower: &[u8],
    path_orig: &[u8],
    query: &[u8],
    start: usize,
    name_start: usize,
) -> Option<i32> {
    let mut score = 0i32;
    let mut pos = start;
    let mut prev_match: Option<usize> = None;
    let mut consecutive_run = 0i32;
    let hlen = path_lower.len();

    for (qi, &qb) in query.iter().enumerate() {
        let mut found = None;
        let mut fallback = None;
        let mut i = pos;
        while i < hlen {
            if path_lower[i] == qb {
                if fallback.is_none() {
                    fallback = Some(i);
                }
                if qi == 0
                    || prev_match == Some(i - 1)
                    || is_boundary_ascii(path_orig, i, name_start)
                {
                    found = Some(i);
                    break;
                }
            }
            i += 1;
        }
        let matched = found.or(fallback)?;

        score += 10;
        if matched >= name_start {
            score += 6;
        }
        if matched == name_start {
            score += 24;
        } else if matched == 0 {
            score += 14;
        } else if prev_match == Some(matched - 1) {
            consecutive_run += 1;
            score += 14 + consecutive_run.min(8) * 2;
        } else {
            consecutive_run = 0;
            if is_boundary_ascii(path_orig, matched, name_start) {
                score += 18;
            }
            if let Some(pm) = prev_match {
                let gap = (matched - pm - 1) as i32;
                score -= gap.min(18);
            }
        }

        prev_match = Some(matched);
        pos = matched + 1;
    }

    if prev_match == Some(hlen - 1) {
        score += 12;
    }
    Some(score)
}

fn positions_ascii_entry(
    entry: &FuzzyEntry,
    query: &[u8],
    query_mask: u32,
    query_has_slash: bool,
) -> Vec<usize> {
    let path_lower = entry.path_lower.as_slice();
    let path_orig = entry.rel_path_str.as_bytes();
    let name_start = entry.name_start;

    if !query_has_slash && (entry.name_mask & query_mask) == query_mask {
        let name_lower = &path_lower[name_start..];
        if let Some(rel_pos) = find_subslice(name_lower, query) {
            return (name_start + rel_pos..name_start + rel_pos + query.len()).collect();
        }
        if is_subsequence_ascii(name_lower, query) {
            return collect_positions_ascii(path_lower, path_orig, query, name_start, name_start);
        }
    }

    if let Some(pos) = find_subslice(path_lower, query) {
        return (pos..pos + query.len()).collect();
    }

    collect_positions_ascii(path_lower, path_orig, query, 0, name_start)
}

fn collect_positions_ascii(
    path_lower: &[u8],
    path_orig: &[u8],
    query: &[u8],
    search_from: usize,
    name_start: usize,
) -> Vec<usize> {
    let first = query[0];
    let len = path_lower.len();
    let mut first_any: Option<usize> = None;
    let mut first_boundary: Option<usize> = None;
    let mut i = search_from;
    while i < len {
        if path_lower[i] == first {
            if first_any.is_none() {
                first_any = Some(i);
            }
            if is_boundary_ascii(path_orig, i, name_start) {
                first_boundary = Some(i);
                break;
            }
        }
        i += 1;
    }

    let chosen_start = match (first_boundary, first_any) {
        (Some(b), Some(a)) if b != a => {
            let sb = score_from_start_ascii(path_lower, path_orig, query, b, name_start);
            let sa = score_from_start_ascii(path_lower, path_orig, query, a, name_start);
            match (sb, sa) {
                (Some(vb), Some(va)) if va > vb => a,
                (Some(_), _) => b,
                (None, Some(_)) => a,
                (None, None) => return Vec::new(),
            }
        }
        (Some(b), _) => b,
        (None, Some(a)) => a,
        (None, None) => return Vec::new(),
    };

    let mut out = Vec::with_capacity(query.len());
    let mut pos = chosen_start;
    let mut prev_match: Option<usize> = None;
    for (qi, &qb) in query.iter().enumerate() {
        let mut fallback = None;
        let mut found = None;
        let mut i = pos;
        while i < len {
            if path_lower[i] == qb {
                if fallback.is_none() {
                    fallback = Some(i);
                }
                if qi == 0
                    || prev_match == Some(i - 1)
                    || is_boundary_ascii(path_orig, i, name_start)
                {
                    found = Some(i);
                    break;
                }
            }
            i += 1;
        }
        let Some(m) = found.or(fallback) else {
            break;
        };
        out.push(m);
        prev_match = Some(m);
        pos = m + 1;
    }
    out
}

fn score_unicode_entry(entry: &FuzzyEntry, query: &[char], query_has_slash: bool) -> Option<i32> {
    let lower_str = entry.rel_path_str.to_lowercase();
    let lower_chars: Vec<char> = lower_str.chars().collect();
    let name_char_start = entry.rel_path_str[..entry.name_start].chars().count();
    let len_penalty = (lower_chars.len() as i32) / 2;

    let search_from =
        if !query_has_slash && is_subsequence_chars(&lower_chars[name_char_start..], query) {
            name_char_start
        } else if is_subsequence_chars(&lower_chars, query) {
            0
        } else {
            return None;
        };

    let mut score = if search_from == name_char_start && !query_has_slash {
        120
    } else {
        0
    };
    let mut pos = search_from;
    let mut prev: Option<usize> = None;
    for &qc in query {
        let mut found = None;
        for (i, &hc) in lower_chars.iter().enumerate().skip(pos) {
            if hc == qc {
                found = Some(i);
                break;
            }
        }
        let m = found?;
        score += 10;
        if m >= name_char_start {
            score += 6;
        }
        if prev == Some(m - 1) {
            score += 14;
        } else if m == 0 || m == name_char_start {
            score += 20;
        } else if matches!(lower_chars[m - 1], '/' | '_' | '-' | '.' | ' ') {
            score += 16;
        }
        prev = Some(m);
        pos = m + 1;
    }
    Some(score - len_penalty)
}

fn positions_unicode_entry(
    entry: &FuzzyEntry,
    query: &[char],
    query_has_slash: bool,
) -> Vec<usize> {
    let lower_str = entry.rel_path_str.to_lowercase();
    let lower_chars: Vec<char> = lower_str.chars().collect();
    let name_char_start = entry.rel_path_str[..entry.name_start].chars().count();
    let search_from =
        if !query_has_slash && is_subsequence_chars(&lower_chars[name_char_start..], query) {
            name_char_start
        } else {
            0
        };
    let mut pos = search_from;
    let mut out = Vec::with_capacity(query.len());
    for &qc in query {
        if let Some((offset, _)) = lower_chars[pos..]
            .iter()
            .enumerate()
            .find(|&(_, &c)| c == qc)
        {
            let m = pos + offset;
            out.push(m);
            pos = m + 1;
        } else {
            break;
        }
    }
    out
}

fn is_subsequence_chars(hay: &[char], needle: &[char]) -> bool {
    let mut ni = 0;
    for &ch in hay {
        if ch == needle[ni] {
            ni += 1;
            if ni == needle.len() {
                return true;
            }
        }
    }
    false
}
