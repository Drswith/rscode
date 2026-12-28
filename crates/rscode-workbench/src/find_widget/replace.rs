//! Scoped replacement: findModel.ts, replacePattern.ts and base/common/search.ts.
use super::{FindWidgetAction, FindWidgetState};
use rscode_core::{EditCommand, EditDelta, TextBuffer};

impl FindWidgetAction {
    pub(super) fn bind(&self, ui: &mut cpui::Ui<'_>, response: &cpui::Response) {
        let (id, title) = match self {
            Self::NextMatch => ("editor.action.nextMatchFindAction", "Next Match"),
            Self::PrevMatch => ("editor.action.previousMatchFindAction", "Previous Match"),
            Self::ToggleScope => ("toggleFindInSelection", "Find in Selection"),
            Self::ReplaceCurrent => ("editor.action.replaceOne", "Replace"),
            Self::ReplaceAll => ("editor.action.replaceAll", "Replace All"),
            Self::Close => ("closeFindWidget", "Close"),
            Self::None | Self::QueryChanged => return,
        };
        crate::vsc_ui::action::bind(ui, response, id, title);
    }
}

impl FindWidgetState {
    pub(crate) fn toggle_scope(&mut self, buffer: &TextBuffer) {
        if self.scope.is_empty() {
            self.scope.extend(
                buffer
                    .selections()
                    .as_slice()
                    .iter()
                    .filter(|s| !s.is_caret())
                    .map(|s| s.start()..s.end()),
            );
        } else {
            self.scope.clear();
        }
        self.mark_dirty();
        self.refresh_for_buffer(buffer);
    }

    pub(crate) fn replace(
        &mut self,
        buffer: &mut TextBuffer,
        all: bool,
    ) -> Result<Option<EditDelta>, String> {
        self.refresh_for_buffer(buffer);
        let Some(current) = self.matches.get(self.active_match) else {
            return Ok(None);
        };
        let matches = if all {
            self.matches.as_slice()
        } else {
            std::slice::from_ref(current)
        };
        let mut edits =
            buffer.replacement_edits(&self.query, &self.replace_text, self.options())?;
        edits.retain(|(range, _)| {
            matches
                .binary_search_by_key(&range.start, |r| r.start)
                .is_ok()
        });
        if edits.is_empty() {
            return Ok(None);
        }
        if self.preserve_case {
            for (range, replacement) in &mut edits {
                *replacement =
                    preserve_case(&buffer.rope().slice(range.clone()).to_string(), replacement);
            }
        }
        // Selections are distinct from the active match. Keep their original offsets
        // through edits from right to left, including replacements of different lengths.
        for (range, replacement) in edits.iter().rev() {
            let delta = replacement.chars().count() as isize - range.len() as isize;
            for scope in &mut self.scope {
                if scope.start >= range.end {
                    scope.start = scope.start.saturating_add_signed(delta);
                }
                if scope.end >= range.end {
                    scope.end = scope.end.saturating_add_signed(delta);
                }
            }
        }
        let delta = buffer.apply_edit(EditCommand::ReplaceRanges { edits });
        self.refresh_for_buffer(buffer);
        Ok(Some(delta))
    }
}

fn preserve_case(source: &str, text: &str) -> String {
    if source.is_empty() || text.is_empty() {
        return text.to_owned();
    }
    let matches =
        |sep| source.contains(sep) && source.matches(sep).count() == text.matches(sep).count();
    if matches('-') != matches('_') {
        let separator = if matches('-') { '-' } else { '_' };
        let mut joined = String::new();
        for (index, (part, to)) in source
            .split(separator)
            .zip(text.split(separator))
            .enumerate()
        {
            if index != 0 {
                joined.push(separator);
            }
            joined.push_str(&preserve_case(part, to));
        }
        return joined;
    }
    if source.to_uppercase() == source {
        return text.to_uppercase();
    }
    if source.to_lowercase() == source {
        return text.to_lowercase();
    }
    let mut out = String::new();
    let mut chars = text.chars();
    let first = chars.next().unwrap();
    if source.starts_with(char::is_uppercase) {
        out.extend(first.to_uppercase());
    } else if source.starts_with(char::is_lowercase) {
        out.extend(first.to_lowercase());
    } else {
        out.push(first);
    }
    out.push_str(chars.as_str());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rscode_core::{BufferId, Selection, SelectionSet};

    #[test]
    fn scope_casing_and_regex_captures_use_one_undo_transaction() {
        let mut buf = TextBuffer::from_str(BufferId(1), "foo1 FOO2 Foo3 foo4");
        buf.set_selections(SelectionSet::single(Selection::range(5, 14)));
        let mut widget = FindWidgetState::default();
        widget.open_widget(true, Some(r"foo(\d)".into()));
        widget.is_regex = true;
        widget.preserve_case = true;
        widget.replace_text = "longer$1".into();
        widget.refresh_for_buffer(&buf);
        widget.toggle_scope(&buf);
        assert_eq!(widget.matches(), &[5..9, 10..14]);
        widget.replace(&mut buf, true).unwrap();
        assert_eq!(buf.text(), "foo1 LONGER2 Longer3 foo4");
        assert_eq!(widget.scope.first(), Some(&(5..20)));
        buf.undo().unwrap();
        assert_eq!(buf.text(), "foo1 FOO2 Foo3 foo4");
        assert_eq!(preserve_case("Foo_BAR", "new_name"), "New_NAME");
    }
}
