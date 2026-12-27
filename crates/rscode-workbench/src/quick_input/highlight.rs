//! Zero-allocation stack-bitmask fuzzy/tokenized match highlighter for Quick Input rows
//! (`ADR-0008` Decision C / `DRS-343`).

use cpui::{Color, Font, Ui};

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
        if let Some((start_char, end_char)) =
            find_and_mark_contiguous_ci(label, tok, search_from, &mut mask)
        {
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
        let (_, spacing) = run_metrics(ui, text, text_size, false);
        ui.text(text)
            .text_size(text_size)
            .letter_spacing(spacing)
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
    let (width, spacing) = run_metrics(ui, slice, text_size, matched);
    // Inline spans share fractional advances. Rounding each one drifts at every highlight.
    ui.container(cpui::Style::row().w(width)).children(|ui| {
        let run = ui
            .text(slice)
            .w(width.ceil())
            .text_size(text_size)
            .letter_spacing(spacing);
        if matched {
            run.font_bold().text_color(highlight_fg);
        } else {
            run.text_color(base_fg);
        }
    });
}

// inputBox.css: inherit the workbench face, with 6px inline padding and ellipsis.
// Keep the native placeholder for accessibility. The editing core cannot track
// the system font's advances, so draw the visible text with the list's metrics.
pub(super) fn filter_input(
    ui: &mut Ui<'_>,
    query: &mut String,
    placeholder: &str,
) -> crate::vsc_ui::VscTextInputOutput {
    use crate::vsc_ui::{VscPalette, VscTextInput, set_active_vsc_palette};

    let pal = VscPalette::current();
    set_active_vsc_palette(VscPalette {
        input_placeholder_fg: crate::transparent(),
        ..pal
    });
    let input = VscTextInput::show(ui, query, placeholder, 0.0, true);
    set_active_vsc_palette(pal);
    if query.is_empty() && ui.input().preedit.is_empty() {
        ui.container(cpui::Style::row().absolute().inset(0).px(7).items_center())
            .children(|ui| {
                let (_, spacing) = run_metrics(ui, placeholder, 13.0, false);
                ui.text(placeholder)
                    .text_size(13)
                    .letter_spacing(spacing)
                    .truncate()
                    .text_color(pal.input_placeholder_fg);
            });
    }
    input
}

// quickInput.css:380. NSFont.systemFont tracking for printable ASCII grows
// by 96/8192 em per character between the 13px menu and 11px separator.
pub(super) fn separator_width(ui: &Ui<'_>, text: &str) -> f32 {
    if cfg!(target_os = "macos") && text.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        let em = crate::vsc_ui::floating_menu::text_width(ui, text) / 13.0;
        (em + text.len() as f32 * 96.0 / 8192.0) * 11.0
    } else {
        ui.font_system().measure(Font::ui(11.0), text)
    }
}

// iconlabel.css: add 0.5em after the name. Snap its end once rather than rounding up.
pub(super) fn description_gap(ui: &Ui<'_>, label: &str, matched: bool) -> f32 {
    let margin = 12.0 * 0.5;
    if matched {
        return margin;
    }
    let width = crate::vsc_ui::floating_menu::text_width(ui, label);
    margin + width.floor() - width.ceil()
}

// style.css uses -apple-system. Keep the inline runs on its advances even on a fallback face.
fn run_metrics(ui: &Ui<'_>, text: &str, size: f32, bold: bool) -> (f32, f32) {
    let font = Font::ui(size);
    let natural = ui
        .font_system()
        .measure(if bold { font.bold() } else { font }, text);
    if !cfg!(target_os = "macos")
        || size != 13.0
        || text.len() < 2
        || !text.bytes().all(|b| (b' '..=b'~').contains(&b))
    {
        return (natural, 0.0);
    }
    let mut width = crate::vsc_ui::floating_menu::text_width(ui, text);
    if bold {
        // quickInput.css .highlight: bold. U+0020..007e weight deltas in 1/8192 em,
        // NSString.size(NSFont.systemFont(ofSize: 13, weight: .bold)) minus regular.
        const DELTAS: [i32; 95] = [
            -192, 370, 748, 340, 340, 904, 270, 416, 384, 384, 104, 340, 416, 104, 416, 244, 448,
            392, 324, 344, 356, 370, 384, 288, 452, 384, 416, 416, 340, 340, 340, 364, 74, 480,
            296, 208, 170, 214, 206, 112, 336, 416, 516, 414, 220, 266, 212, 122, 314, 122, 336,
            310, 216, 188, 388, 340, 416, 432, 114, 219, 244, 219, 340, 358, 0, 310, 304, 228, 304,
            242, 378, 294, 358, 328, 330, 478, 344, 508, 358, 236, 300, 312, 444, 352, 404, 358,
            334, 596, 460, 444, 224, 384, 332, 384, 340,
        ];
        let delta: i32 = text.bytes().map(|b| DELTAS[(b - b' ') as usize]).sum();
        // Rounded lowercase kerning classes in 1/2048 em, relative to floating_menu.
        let kern: i32 = text
            .as_bytes()
            .windows(2)
            .map(|pair| match pair {
                [b'e', b'v' | b'y'] => -10,
                [b'e', b'w'] => -20,
                [b'e', b'x'] => -45,
                [b'b' | b'o' | b'p', b'v' | b'w' | b'y'] => -5,
                [b'b' | b'o' | b'p', b'x'] => -60,
                [b'b' | b'o' | b'p', b'z'] => -25,
                _ => 0,
            })
            .sum();
        width += (delta + 4 * kern) as f32 * size / 8192.0;
    }
    // Spread the weight adjustment across all glyphs, including the final side bearing.
    let gaps = if bold { text.len() } else { text.len() - 1 };
    (width, (width - natural) / gaps as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn separator_preserves_system_font_advances() {
        struct Probe;
        impl cpui::App for Probe {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                // NSFont.systemFont(ofSize: 11), before layout snaps to device pixels.
                assert_eq!(separator_width(ui, "Modes"), 35.234375);
                assert_eq!(separator_width(ui, "ABC"), 22.708984);
                assert_eq!(
                    separator_width(ui, "帮助"),
                    ui.font_system().measure(Font::ui(11.0), "帮助")
                );
            }
        }
        cpui_test::Harness::with(cpui_test::Setup::new().fonts(cpui_test::fonts()), Probe).settle();
    }

    #[test]
    fn quick_open_hint_yields_to_typing() {
        use crate::WorkbenchApp;
        use cpui_test::{Harness, Role, Setup};

        let mut app = WorkbenchApp::new(Vec::new());
        let mut fonts = cpui_test::fonts();
        app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
        let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
        h.settle();
        h.click_at((640.0, crate::vsc_ui::TITLE_BAR_HEIGHT * 0.5));
        h.settle();
        let hint =
            "Search files by name (append : to go to line or @ to go to symbol), or paste a link";
        assert!(h.find(Role::Label, hint).is_some());
        h.click_at((500.0, 25.0));
        h.type_text(">View:");
        h.settle();
        assert!(h.find(Role::Label, hint).is_none());
        assert!(h.find(Role::Label, "Go to File").is_none());
    }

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
