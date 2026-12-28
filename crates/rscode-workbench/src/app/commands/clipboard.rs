//! Editor clipboard operations shared by shortcuts, NSMenu and the canvas menu.
use crate::{EditCommand, Ui, WorkbenchApp};

impl WorkbenchApp {
    pub(crate) fn copy_editor_text(&mut self, ui: Option<&mut Ui<'_>>, cut: bool) {
        let env = self.menu_when_env();
        if !env.can_copy_editor_text() || (cut && !env.editor_writable) {
            return;
        }
        let Some(entry) = self.active_buffer_entry() else {
            return;
        };
        let buffer = &entry.buffer;
        let rope = buffer.rope();
        let selections = buffer.selections().as_slice();
        let mut parts = Vec::new();
        let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        let mut previous_line = None;
        // viewModelImpl.getPlainTextToCopy and cursorDeleteOperations.cut.
        for selection in selections {
            let line = rope.char_to_line(selection.start());
            let mut range = selection.start()..selection.end();
            if selection.is_caret() {
                if !env.empty_selection_clipboard || previous_line == Some(line) {
                    continue;
                }
                range = buffer.line_range_at(line as u32);
                let mut part = rope.slice(range.clone()).to_string();
                part.push('\n');
                parts.push(part);
                if line + 1 < rope.len_lines() {
                    range.end = rope.line_to_char(line + 1);
                } else if line > 0 && edits.last().is_none_or(|(r, _)| r.end < range.start) {
                    range.start = buffer.line_range_at(line as u32 - 1).end;
                }
            } else {
                parts.push(rope.slice(range.clone()).to_string());
            }
            previous_line = Some(line);
            if cut && !range.is_empty() {
                edits.push((range, String::new()));
            }
        }
        // clipboardUtils.ts joins fragments with EOL, including line copies which already end in EOL.
        let text = parts.join("\n");
        if let Some(ui) = ui {
            ui.copy_text(&text);
        }
        self.copied_parts =
            if parts.len() > 1 || (selections.len() == 1 && selections[0].is_caret()) {
                parts
            } else {
                Vec::new()
            };
        self.clipboard_mirror = Some(text);
        if !edits.is_empty() {
            self.apply_editor_command(EditCommand::ReplaceRanges { edits });
        }
    }

    pub(crate) fn paste_editor_text(&mut self, text: Option<String>) {
        let Some(text) = text.filter(|s| !s.is_empty()) else {
            return;
        };
        let env = self.menu_when_env();
        if !env.editor_writable {
            return;
        }
        // InMemoryClipboardMetadataManager invalidates metadata on the first mismatched paste.
        if !self.copied_parts.is_empty() && self.copied_parts.join("\n") != text {
            self.copied_parts.clear();
        }
        let Some(entry) = self.active_buffer_entry() else {
            return;
        };
        let selections = entry.buffer.selections().as_slice();
        let edits = if self.copied_parts.len() > 1 && self.copied_parts.len() == selections.len() {
            selections
                .iter()
                .zip(&self.copied_parts)
                .map(|(s, part)| (s.start()..s.end(), part.clone()))
                .collect()
        } else if env.empty_selection_clipboard
            && self.copied_parts.len() == 1
            && selections.iter().all(|s| s.is_caret())
        {
            // PasteOperation._simplePaste preserves the caret's column for whole-line copies.
            let rope = entry.buffer.rope();
            let mut starts: Vec<_> = selections
                .iter()
                .map(|s| rope.line_to_char(rope.char_to_line(s.head)))
                .collect();
            starts.dedup();
            starts
                .into_iter()
                .map(|start| (start..start, text.clone()))
                .collect()
        } else {
            self.apply_editor_command(EditCommand::InsertText(text));
            return;
        };
        self.apply_editor_command(EditCommand::ReplaceRanges { edits });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CommandId, MenubarAction, MenubarItem, Platform};
    use rscode_core::{Selection, SelectionSet, TextBuffer};

    fn editor(text: &str, caret: usize) -> WorkbenchApp {
        let mut app = WorkbenchApp::with_platform(Vec::new(), Platform::MacOs);
        let buffer = &mut app.active_buffer_entry_mut().unwrap().buffer;
        *buffer = TextBuffer::from_str(buffer.id(), text);
        buffer.set_selections(SelectionSet::single(Selection::caret(caret)));
        app
    }

    fn text(app: &WorkbenchApp) -> String {
        app.active_buffer_entry().unwrap().buffer.text()
    }

    #[test]
    fn line_copy_and_paste_preserve_the_column_and_selection_paste_replaces() {
        let mut app = editor("前🙂\nsecond", 1);
        let model = app.build_menubar_model();
        for action in [
            MenubarAction::EditCut,
            MenubarAction::EditCopy,
            MenubarAction::EditPaste,
        ] {
            assert!(
                model
                    .menus
                    .iter()
                    .flat_map(|m| &m.items)
                    .any(|i| matches!(i,
                MenubarItem::Action { action: a, disabled: false, .. } if a == &action))
            );
        }
        app.execute_menubar_action(None, MenubarAction::EditCopy);
        assert_eq!(app.clipboard_mirror.as_deref(), Some("前🙂\n"));
        app.execute_menubar_action(None, MenubarAction::EditPaste);
        assert_eq!(text(&app), "前🙂\n前🙂\nsecond");
        let buf = &mut app.active_buffer_entry_mut().unwrap().buffer;
        assert_eq!(buf.selections().primary().head, 4);
        buf.set_selections(SelectionSet::single(Selection::range(6, 12)));
        app.execute_menubar_action(None, MenubarAction::EditPaste);
        assert_eq!(text(&app), "前🙂\n前🙂\n前🙂\n");
    }

    #[test]
    fn cut_whole_lines_once_and_undo_as_one_operation() {
        for (src, caret, expected, clip) in [
            ("one\ntwo\nthree", 5, "one\nthree", "two\n"),
            ("one\ntwo", 7, "one", "two\n"),
            ("one\r\ntwo", 7, "one", "two\n"),
            ("one\n", 4, "one", "\n"),
            ("one", 1, "", "one\n"),
        ] {
            let mut app = editor(src, caret);
            app.execute_menubar_action(None, MenubarAction::EditCut);
            assert_eq!(text(&app), expected);
            assert_eq!(app.clipboard_mirror.as_deref(), Some(clip));
            app.execute_command(CommandId::UNDO);
            assert_eq!(text(&app), src.replace("\r\n", "\n"));
        }
        let mut app = editor("ab\ncd\nef", 0);
        let buf = &mut app.active_buffer_entry_mut().unwrap().buffer;
        buf.set_selections(SelectionSet::from_selections(
            vec![
                Selection::caret(0),
                Selection::caret(1),
                Selection::caret(4),
            ],
            0,
        ));
        app.copy_editor_text(None, true);
        assert_eq!(text(&app), "ef");
        assert_eq!(app.clipboard_mirror.as_deref(), Some("ab\n\ncd\n"));
        app.execute_command(CommandId::UNDO);
        assert_eq!(text(&app), "ab\ncd\nef");
        app.active_buffer_entry_mut()
            .unwrap()
            .buffer
            .set_selections(SelectionSet::from_selections(
                vec![Selection::caret(0), Selection::caret(3)],
                0,
            ));
        app.execute_menubar_action(None, MenubarAction::EditPaste);
        assert_eq!(text(&app), "ab\nab\ncd\ncd\nef");
    }

    #[test]
    fn disabling_empty_selection_clipboard_still_allows_selected_text() {
        let mut app = editor("first\nline", 2);
        app.apply_settings_jsonc(Some(r#"{"editor.emptySelectionClipboard": false}"#), None)
            .unwrap();
        assert!(!app.menu_when_env().can_copy_editor_text());
        app.copy_editor_text(None, true);
        assert_eq!(text(&app), "first\nline");
        app.active_buffer_entry_mut()
            .unwrap()
            .buffer
            .set_selections(SelectionSet::single(Selection::range(1, 4)));
        app.copy_editor_text(None, true);
        assert_eq!(text(&app), "ft\nline");
        assert_eq!(app.clipboard_mirror.as_deref(), Some("irs"));
        app.paste_editor_text(Some("external\n".into()));
        assert_eq!(text(&app), "fexternal\nt\nline");
    }
}
