//! Editor-language bridge helpers for mounted `.vsix` declarative extensions
//! (TextMate rehighlighting, `language-configuration.json` comments/auto-closing, and snippets).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ropey::Rope;
use rscode_core::snippets::{SnippetContext, apply_snippet_to_buffer};
use rscode_core::{BufferId, CursorMotion, EditCommand, Selection, SelectionSet};
use rscode_syntax::SyntaxRequest;

use crate::{EDITOR_TAB_WIDTH, WorkbenchApp, empty_syntax_snapshot};

impl WorkbenchApp {
    /// Dispatches non-blocking `SyntaxRequest::ParseTextMate` jobs to `SyntaxWorker` for all
    /// open buffers matching active TextMate grammars (zero `syntect` work on `ui()` thread).
    pub(crate) fn schedule_open_buffers_textmate_rehighlight(&mut self) {
        let ids: Vec<(BufferId, PathBuf, u64, Rope)> = self
            .buffers
            .iter()
            .filter_map(|(&id, entry)| {
                entry.buffer.path().map(|p| {
                    (
                        id,
                        p.to_path_buf(),
                        entry.buffer.version(),
                        entry.buffer.rope().clone(),
                    )
                })
            })
            .collect();
        for (buf_id, path, ver, rope) in ids {
            if !self.submit_textmate_parse(buf_id, ver, &path, &rope)
                && let Some(entry) = self.buffers.get_mut(&buf_id)
                && entry.language == rscode_syntax::LanguageId::PlainText
                && !entry.syntax.line_highlights.is_empty()
            {
                entry.syntax = Arc::new(empty_syntax_snapshot(buf_id, ver, entry.language));
            }
        }
    }

    /// Enqueues a coalesced TextMate parse on `SyntaxWorker` if `path` matches a mounted grammar.
    pub(crate) fn submit_textmate_parse(
        &self,
        buffer_id: BufferId,
        version: u64,
        path: &Path,
        rope: &Rope,
    ) -> bool {
        let Some((scope_name, registry)) = self
            .extensions
            .hot_reload
            .compiled_textmate_for_path(path)
        else {
            return false;
        };
        if let Some(worker) = &self.syntax_worker {
            worker.send(SyntaxRequest::ParseTextMate {
                buffer_id,
                version,
                scope_name,
                registry,
                rope: rope.clone(),
            });
        }
        true
    }

    /// Re-runs `syntect` TextMate highlighting across all open matching buffers.
    pub fn rehighlight_open_buffers_with_textmate(&mut self) {
        let ids: Vec<(BufferId, PathBuf)> = self
            .buffers
            .iter()
            .filter_map(|(&id, entry)| entry.buffer.path().map(|p| (id, p.to_path_buf())))
            .collect();
        for (buf_id, path) in ids {
            let Some(entry) = self.buffers.get_mut(&buf_id) else {
                continue;
            };
            let ver = entry.buffer.version();
            if let Some(snap) = self.extensions.hot_reload.highlight_if_matched(
                buf_id,
                ver,
                &path,
                entry.buffer.rope(),
            ) {
                entry.syntax = snap;
            } else if entry.language == rscode_syntax::LanguageId::PlainText
                && !entry.syntax.line_highlights.is_empty()
            {
                entry.syntax = Arc::new(empty_syntax_snapshot(buf_id, ver, entry.language));
            }
        }
    }

    /// Resolves the active buffer's line-comment prefix (extension `language-configuration.json` first).
    #[must_use]
    pub fn comment_prefix_for_active(&self) -> String {
        if let Some(entry) = self.active_buffer_entry()
            && let Some(path) = entry.buffer.path()
            && let Some(prefix) = self
                .extensions
                .hot_reload
                .comment_prefix_for_path(path, entry.language)
        {
            return prefix;
        }
        comment_prefix_for_language(self.active_language).to_owned()
    }

    /// Returns the active buffer's extension-contributed auto-closing string for `open`, if any.
    #[must_use]
    pub fn auto_closing_pair_for_active(&self, open: &str) -> Option<String> {
        let entry = self.active_buffer_entry()?;
        let path = entry.buffer.path()?;
        self.extensions
            .hot_reload
            .auto_closing_pair_for_path(path, entry.language, open)
            .map(str::to_owned)
    }

    /// Handles extension-contributed `autoClosingPairs` (collapsed carets only, stepping left
    /// by `close.chars().count()`) and `surroundingPairs` (wrapping non-empty selections).
    pub(crate) fn try_auto_close_or_surround(&mut self, committed: &str) -> bool {
        let (all_carets, close_opt, wrap_edits) = {
            let Some(entry) = self.active_buffer_entry() else {
                return false;
            };
            let Some(path) = entry.buffer.path() else {
                return false;
            };
            let sels = entry.buffer.selections();
            let all_carets = sels.as_slice().iter().copied().all(Selection::is_caret);
            if all_carets {
                let close = self
                    .extensions
                    .hot_reload
                    .auto_closing_pair_for_path(path, entry.language, committed)
                    .map(str::to_owned);
                (true, close, Vec::new())
            } else {
                let Some(close) = self
                    .extensions
                    .hot_reload
                    .surrounding_pair_for_path(path, entry.language, committed)
                    .map(str::to_owned)
                else {
                    return false;
                };
                let rope = entry.buffer.rope();
                let edits: Vec<(std::ops::Range<usize>, String)> = sels
                    .as_slice()
                    .iter()
                    .map(|sel| {
                        let range = sel.start()..sel.end();
                        let selected = rope.slice(range.clone()).to_string();
                        (range, format!("{committed}{selected}{close}"))
                    })
                    .collect();
                (false, Some(close), edits)
            }
        };
        let Some(close) = close_opt else {
            return false;
        };
        if all_carets {
            let pair = format!("{committed}{close}");
            let _ = self.apply_editor_command(EditCommand::InsertText(pair));
            let steps = close.chars().count();
            if let Some(entry) = self.active_buffer_entry_mut() {
                for _ in 0..steps {
                    entry
                        .buffer
                        .move_cursors(CursorMotion::Left, false, EDITOR_TAB_WIDTH);
                }
            }
            true
        } else {
            self.apply_editor_command(EditCommand::ReplaceRanges { edits: wrap_edits })
        }
    }

    /// Attempts to expand an active `.vsix` snippet whose prefix immediately precedes the caret(s).
    /// Replaces the typed prefix token(s) atomically and leaves selection on `$1` (or `$0`).
    pub(crate) fn try_expand_snippet_on_tab(&mut self) -> bool {
        let Some(buf_id) = self.active_buffer_id() else {
            return false;
        };
        let (prefix_len, body, ctx) = {
            let Some(entry) = self.buffers.get(&buf_id) else {
                return false;
            };
            let Some(path) = entry.buffer.path() else {
                return false;
            };
            let sels = entry.buffer.selections();
            if !sels.as_slice().iter().copied().all(Selection::is_caret) {
                return false;
            }
            let rope = entry.buffer.rope();
            let prefix = word_prefix_before_char(rope, sels.primary().head);
            if prefix.is_empty() {
                return false;
            }
            let Some(def) =
                self.extensions
                    .hot_reload
                    .find_snippet_by_prefix(path, entry.language, &prefix)
            else {
                return false;
            };
            let prefix_chars = prefix.chars().count();
            let all_match = sels.as_slice().iter().all(|sel| {
                sel.head >= prefix_chars
                    && rope.slice(sel.head - prefix_chars..sel.head) == prefix.as_str()
            });
            if !all_match {
                return false;
            }
            (prefix_chars, def.body.clone(), SnippetContext::from_path(path))
        };
        let Some(entry) = self.buffers.get_mut(&buf_id) else {
            return false;
        };
        let sels_slice = entry.buffer.selections().as_slice();
        let primary_sel = entry.buffer.selections().primary();
        let primary_idx = sels_slice
            .iter()
            .position(|s| *s == primary_sel)
            .unwrap_or(0);
        let replaced_sels: Vec<Selection> = sels_slice
            .iter()
            .map(|sel| Selection::range(sel.head - prefix_len, sel.head))
            .collect();
        entry
            .buffer
            .set_selections(SelectionSet::from_selections(replaced_sels, primary_idx));
        let res = apply_snippet_to_buffer(&mut entry.buffer, &body, &ctx);
        entry.refresh_gutter_diff();
        if let Some(first_sels) = res.step_selections.first() {
            entry.buffer.set_selections(first_sels.clone());
        }
        let changed = res.delta.changed;
        if changed {
            self.finish_editor_edit(buf_id, &res.delta);
            self.focus_editor_pending = true;
        }
        changed
    }

    /// Expands a snippet matching `prefix` (or raw snippet body if no prefix matches) across active cursors.
    pub fn expand_snippet_at_active_cursor(&mut self, prefix_or_body: &str) -> bool {
        if self.try_expand_snippet_on_tab() {
            return true;
        }
        let Some(buf_id) = self.active_buffer_id() else {
            return false;
        };
        let (body, ctx) = {
            let Some(entry) = self.buffers.get(&buf_id) else {
                return false;
            };
            let path = entry.buffer.path();
            let resolved_body = path
                .and_then(|p| {
                    self.extensions
                        .hot_reload
                        .find_snippet_by_prefix(p, entry.language, prefix_or_body)
                })
                .map_or_else(|| prefix_or_body.to_owned(), |s| s.body.clone());
            let ctx = path.map_or_else(SnippetContext::default, SnippetContext::from_path);
            (resolved_body, ctx)
        };
        let Some(entry) = self.buffers.get_mut(&buf_id) else {
            return false;
        };
        let res = apply_snippet_to_buffer(&mut entry.buffer, &body, &ctx);
        entry.refresh_gutter_diff();
        if let Some(first_sels) = res.step_selections.first() {
            entry.buffer.set_selections(first_sels.clone());
        }
        let changed = res.delta.changed;
        if changed {
            self.finish_editor_edit(buf_id, &res.delta);
            self.focus_editor_pending = true;
        }
        changed
    }

    /// Toggles line comments in the active editor using dynamic `language-configuration.json` rules.
    pub(crate) fn toggle_comment_active(&mut self) {
        let prefix = self.comment_prefix_for_active();
        let _ = self.apply_editor_command(EditCommand::ToggleLineCommentDynamic { prefix });
    }
}

fn comment_prefix_for_language(lang: rscode_syntax::LanguageId) -> &'static str {
    match lang {
        rscode_syntax::LanguageId::Python
        | rscode_syntax::LanguageId::Toml
        | rscode_syntax::LanguageId::Bash => "# ",
        rscode_syntax::LanguageId::Css => "/* ",
        rscode_syntax::LanguageId::Html | rscode_syntax::LanguageId::Markdown => "<!-- ",
        rscode_syntax::LanguageId::PlainText => "",
        rscode_syntax::LanguageId::Rust
        | rscode_syntax::LanguageId::TypeScript
        | rscode_syntax::LanguageId::Tsx
        | rscode_syntax::LanguageId::JavaScript
        | rscode_syntax::LanguageId::Json => "// ",
    }
}

fn word_prefix_before_char(rope: &Rope, char_idx: usize) -> String {
    let mut start = char_idx.min(rope.len_chars());
    while start > 0 {
        let ch = rope.char(start - 1);
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            start -= 1;
        } else {
            break;
        }
    }
    rope.slice(start..char_idx.min(rope.len_chars())).to_string()
}
