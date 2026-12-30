//! Zero-allocation stack-bitmask fuzzy/tokenized match highlighter for Quick Input rows
//! (`ADR-0008` Decision C / `DRS-343`).

use crate::vsc_ui::system_font::system_font;
use cpui::{Color, Font, Ui};

// quickInput.css: --vscode-bodyFontSize-xSmall.
pub(super) const SEPARATOR_FONT: Font = Font::ui(11.0);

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
            {
                // The separator belongs to the preceding match even when the next word is skipped.
                for (k, ch) in label.chars().enumerate().take(start_char).skip(pe) {
                    if !ch.is_whitespace() {
                        break;
                    }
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
        let font = system_font();
        // Snap the inline advance once. The text node itself rounds its width up.
        let width = crate::vsc_ui::floating_menu::text_width(ui, text);
        let intrinsic = ui.font_system().measure(font, text).ceil();
        ui.row().w(width.floor()).children(|ui| {
            ui.text(text)
                .font(font.kind)
                .letter_spacing(font.letter_spacing)
                .w(intrinsic)
                .text_size(text_size)
                .truncate()
                .text_color(base_fg);
        });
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
                emit_run(
                    ui,
                    &text[run_start..byte_idx],
                    run_matched,
                    base_fg,
                    highlight_fg,
                    text_size,
                );
                run_start = byte_idx;
                run_matched = is_hit;
            }
        }
        if started && run_start < text.len() {
            emit_run(
                ui,
                &text[run_start..],
                run_matched,
                base_fg,
                highlight_fg,
                text_size,
            );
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
    let mut font = system_font();
    font.size = text_size;
    // quickInput.css `.highlight { font-weight: bold }`
    let font = if matched { font.bold() } else { font };
    // Snap complete words to the device grid. Keep fractional gaps and inline spans.
    let scale = ui.scale_factor();
    let fonts = ui.font_system();
    let mut advance = 0.0;
    let mut words = slice.split_inclusive(char::is_whitespace).peekable();
    while let Some(token) = words.next() {
        let word = token.trim_end();
        if words.peek().is_none() {
            advance += fonts.measure(font, token) + font.letter_spacing;
        } else {
            advance += (fonts.measure(font, word) * scale).round() / scale;
            advance += fonts.measure(font, &token[word.len()..]) + font.letter_spacing;
        }
    }
    let intrinsic = fonts.measure(font, slice).ceil();
    ui.container(cpui::Style::row().w(advance)).children(|ui| {
        // Inline CSS does not clip glyph AA to the advance box.
        ui.text(slice)
            .w(intrinsic)
            .text_size(text_size)
            .font(font.kind)
            .font_weight(font.weight)
            .letter_spacing(font.letter_spacing)
            .text_color(if matched { highlight_fg } else { base_fg });
    });
}

pub(super) fn placeholder(
    mode: super::QuickInputMode,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> &str {
    use super::QuickInputMode;
    match mode {
        QuickInputMode::Files => {
            "Search files by name (append : to go to line or @ to go to symbol), or paste a link"
        }
        QuickInputMode::EditorPicker => "Select editor...",
        QuickInputMode::RemoveRootFolder => "Select workspace folder",
        QuickInputMode::Profiles => "Select a profile action",
        QuickInputMode::Snippets => "Select a snippet action",
        QuickInputMode::Commands => "Type the name of a command to run.",
        QuickInputMode::Symbols => "Search symbols in active file...",
        QuickInputMode::CategorizedSymbols => {
            "Categorized symbols (Up/Down peek scroll, Escape revert)..."
        }
        QuickInputMode::GotoLine => "Type line number (e.g. :15 or :15:8)",
        QuickInputMode::WorkspaceSymbols => "Search symbols in workspace (#)...",
        QuickInputMode::Help => "Select a Quick Open prefix...",
        QuickInputMode::Views => "Open a workbench view (view )...",
        QuickInputMode::MoveView => "Select a View to Move",
        QuickInputMode::MoveViewDestination => "Select a Destination for the View",
        QuickInputMode::Terminals => "Switch to or create a terminal (term )...",
        QuickInputMode::TerminalColor(_) => "Select a color for the terminal",
        QuickInputMode::TerminalIcon(_) => "Search icons",
        QuickInputMode::Tasks | QuickInputMode::TaskPicker => "Select a workspace task to run...",
        QuickInputMode::Extensions => "Filter installed extensions (ext )...",
        QuickInputMode::InstallVsixPath => "Enter path to local .vsix file...",
        QuickInputMode::ThemePicker => "Select Color Theme (Up/Down preview, Enter save)",
        QuickInputMode::ConfigureLocale => nls.lookup_plain(crate::nls::keys::LOCALE_PICKER_TITLE),
        QuickInputMode::LocalHistoryPicker => "Select Local History entry to restore",
        QuickInputMode::SettingsImport => {
            "Select editor & assets to import (Space toggle, Enter confirm)"
        }
        QuickInputMode::CustomizeLayout => "",
        QuickInputMode::RemotePicker => "Select a remote window action...",
        QuickInputMode::BranchPicker => "Select a branch to checkout or type a new name...",
        QuickInputMode::IndentationPicker => "Select Action",
        QuickInputMode::EncodingPicker => "Select encoding for active file...",
        QuickInputMode::EolPicker => "Select End of Line sequence...",
        QuickInputMode::LanguagePicker => "Select Language Mode...",
    }
}

pub(super) fn filter_input(
    ui: &mut Ui<'_>,
    query: &mut String,
    hint: &str,
) -> crate::vsc_ui::VscTextInputOutput {
    use crate::vsc_ui::{INPUT_BOX_HEIGHT, VscTextInput, text_input::InputHint};
    // cpui's native placeholder cannot use the system face. Label the input for
    // assistive technology and lay out the hint only once, inside inputBox.css padding.
    let input = VscTextInput::show_inner(
        ui,
        query,
        InputHint::Label(hint),
        0.0,
        INPUT_BOX_HEIGHT,
        true,
        None,
        &[],
        |_, _| {},
    );
    if hint.is_empty() || !query.is_empty() || !ui.input().preedit.is_empty() {
        return input;
    }
    let font = system_font();
    ui.container(cpui::Style::row().absolute().inset(0).px(7).items_center())
        .children(|ui| {
            ui.text(hint)
                .font(font.kind)
                .letter_spacing(font.letter_spacing)
                .text_size(font.size)
                .truncate()
                .text_color(crate::vsc_ui::VscPalette::current().input_placeholder_fg);
        });
    input
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separator_uses_the_rendered_font_width() {
        use crate::WorkbenchApp;
        use cpui_test::{Harness, Role, Setup};

        let mut app = WorkbenchApp::new(Vec::new());
        let mut fonts = cpui_test::fonts();
        app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
        let metrics = cpui_render::FontSystem::new(&fonts).unwrap();
        app.execute_command(rscode_workspace::CommandId::CUSTOMIZE_LAYOUT);
        let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
        h.settle();
        for label in ["Visibility", "Panel Alignment", "Quick Input Position"] {
            let actual = h.find(Role::Label, label).unwrap().rect().w;
            assert_eq!(actual, metrics.measure(SEPARATOR_FONT, label).ceil());
        }
        let modes = h.find(Role::Label, "Modes").unwrap();
        assert_eq!(
            modes.rect().w,
            metrics.measure(SEPARATOR_FONT, "Modes").round()
        );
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
        let labels = |h: &Harness<WorkbenchApp>| {
            h.all(Role::Label)
                .iter()
                .filter(|el| el.name() == Some(hint))
                .count()
        };
        assert_eq!(labels(&h), 1);
        let input = h
            .find(Role::TextInput, hint)
            .expect("accessible quick input");
        assert_ne!(input.node.placeholder(), Some(hint));
        let dwell = std::time::Duration::from_millis(1600);
        h.advance(dwell);
        h.settle();
        assert_eq!(labels(&h), 2);
        h.click_at((500.0, 25.0));
        h.type_text(">View:");
        h.settle();
        assert!(h.find(Role::Label, hint).is_none());
        assert!(h.find(Role::Label, "Go to File").is_none());

        let command_hint = "Type the name of a command to run.";
        let point = h.find(Role::TextInput, command_hint).unwrap().center();
        let picker = h.app.quick_input_rect().unwrap();
        h.move_to((picker.x + 7., point.1)); // input border
        h.settle();
        h.advance(dwell);
        h.settle();
        assert!(h.find(Role::Label, command_hint).is_none());
        h.move_to(point);
        h.settle();
        assert!(h.find(Role::Label, command_hint).is_none());
        h.advance(dwell);
        h.settle();
        assert!(h.find(Role::Label, command_hint).is_some());
        h.type_text(" Close");
        h.settle();
        h.advance(dwell);
        h.settle();
        assert!(h.find(Role::Label, command_hint).is_none());
        h.move_to((point.0 + 10., point.1));
        h.settle();
        h.advance(dwell);
        h.settle();
        assert!(h.find(Role::Label, command_hint).is_some());
        h.secondary_click_at((point.0 + 10., point.1));
        h.settle();
        // The edit popup owns this click, never the title bar behind the picker.
        assert!(h.find(Role::MenuItem, "Paste").is_some());
        assert!(crate::vsc_ui::floating_menu::active_menu_rect().is_none());
        h.key(cpui::Key::Escape);
        h.settle();
        assert!(h.all(Role::MenuItem).is_empty());
        h.advance(dwell);
        h.settle();
        assert!(h.app.quick_input_open);
        assert!(h.find(Role::Label, command_hint).is_none());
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
        assert!(m2.is_set("View: Close".len()));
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
