mod placement;

use crate::model::build_breadcrumbs_for_path;
use crate::{
    Arc, AutoSaveMode, Bitmap, BufferEntry, BufferId, DiffSource, EDITOR_TAB_WIDTH, EditorGroup,
    EditorLayout, EditorTab, LanguageId, Options, Path, PathBuf, Rect, Selection, SelectionSet,
    SvgIconCache, SyntaxEngine, SyntaxRequest, TabKind, TabViewState, TextBuffer, ThemePackage,
    ThemeRegistry, VsCodeIconTheme, WhenContext, WorkbenchApp, WorkbenchFontKinds, editor_canvas,
    editor_groups, empty_syntax_snapshot, fs,
};

impl WorkbenchApp {
    /// Sets the registered `WorkbenchFontKinds` returned by `configure_fonts`.
    pub fn set_font_kinds(&mut self, kinds: WorkbenchFontKinds) {
        self.font_kinds = kinds;
        crate::vsc_ui::system_font::activate(kinds.system);
        crate::vsc_ui::set_active_icon_fonts(kinds.codicon, kinds.seti);
    }

    /// Returns the currently active `WorkbenchFontKinds`.
    #[must_use]
    pub const fn font_kinds(&self) -> WorkbenchFontKinds {
        self.font_kinds
    }

    /// Imports pre-rasterized SVG icons from an `SvgIconCache` into cached `cpui::Bitmap` handles.
    pub fn cache_svg_bitmaps(&mut self, cache: &SvgIconCache, keys: impl IntoIterator<Item = u32>) {
        for key in keys {
            if let Some(bmp) = cache.get(key)
                && let Some(cpui_bmp) =
                    Bitmap::from_rgba(u32::from(bmp.width), u32::from(bmp.height), bmp.rgba.clone())
            {
                self.icon_bitmaps.insert(key, cpui_bmp);
            }
        }
    }

    /// Builds default window `Options` configured for pure-CPU desktop presentation and icon fonts.
    #[must_use]
    pub fn window_options() -> Options {
        Self::window_options_for_size(1280, 800)
    }

    /// Builds window `Options` sized from a saved session's `(width, height)`.
    #[must_use]
    pub fn window_options_for_size(width: u32, height: u32) -> Options {
        Self::window_options_with_fonts(width, height).0
    }

    /// Builds window `Options` together with the registered `WorkbenchFontKinds` so desktop
    /// startup activates the exact unified font handles loaded into `Options::fonts`.
    #[must_use]
    pub fn window_options_with_fonts(width: u32, height: u32) -> (Options, WorkbenchFontKinds) {
        let (fonts, kinds) = Self::desktop_fonts_with_kinds();
        let options = Options::new("rscode")
            .size(width.max(640), height.max(420))
            .min_size(640, 420)
            .integrated_title_bar(cfg!(target_os = "macos"))
            .fonts(fonts)
            .centered();
        (options, kinds)
    }

    /// Returns the most recently reported IME caret rectangle in window coordinates.
    #[must_use]
    pub const fn last_ime_window_rect(&self) -> Option<Rect> {
        self.last_ime_window_rect
    }

    /// Returns a reference to the open `BufferEntry` backing the active tab, if any.
    #[must_use]
    pub fn active_buffer_entry(&self) -> Option<&BufferEntry> {
        let tab = self.editor_groups.active_group()?.active_tab_ref()?;
        self.tab_buffer_entry(tab)
    }

    pub(crate) fn tab_buffer_entry(&self, tab: &EditorTab) -> Option<&BufferEntry> {
        let id = self.path_to_buffer.get(&tab.rel_path)?;
        self.buffers.get(id)
    }

    /// Returns a mutable reference to the open `BufferEntry` backing the active tab, if any.
    pub fn active_buffer_entry_mut(&mut self) -> Option<&mut BufferEntry> {
        let path = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.rel_path.clone())?;
        let id = *self.path_to_buffer.get(&path)?;
        self.buffers.get_mut(&id)
    }

    /// Returns the active buffer's `BufferId`, if any.
    #[must_use]
    pub fn active_buffer_id(&self) -> Option<BufferId> {
        let path = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| &t.rel_path)?;
        self.path_to_buffer.get(path).copied()
    }

    /// Returns the active tab's `TabViewState`, if any.
    #[must_use]
    pub fn active_tab_view(&self) -> Option<&TabViewState> {
        let tab_id = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.id)?;
        self.tab_views.get(&tab_id)
    }

    /// Returns a mutable reference to the active tab's `TabViewState`.
    pub fn active_tab_view_mut(&mut self) -> Option<&mut TabViewState> {
        let tab_id = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map(|t| t.id)?;
        Some(self.tab_views.entry(tab_id).or_default())
    }

    /// Computes the current `WhenContext` bitflags from live workbench state.
    #[must_use]
    pub fn when_context(&self) -> WhenContext {
        let tab = self.editor_groups.active_group().and_then(EditorGroup::active_tab_ref);
        let entry = tab.and_then(|t| self.tab_buffer_entry(t));
        let mut context = self.compute_live_when_context(tab, entry);
        context.set(
            WhenContext::FROZEN_VIEWS_ENABLED,
            self.resolved_settings().workbench_enable_frozen_views(),
        );
        context
    }

    /// Returns the loaded `ThemeRegistry`.
    #[must_use]
    pub fn theme_registry(&self) -> &ThemeRegistry {
        &self.theme_registry
    }

    /// Returns the active resolved `ThemePackage`.
    #[must_use]
    pub fn active_theme(&self) -> &ThemePackage {
        &self.active_theme
    }

    /// Returns the active `VsCodeIconTheme` for the current appearance.
    #[must_use]
    pub fn icon_theme(&self) -> &VsCodeIconTheme {
        if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        }
    }

    /// Overrides the active `VsCodeIconTheme` for deterministic integration tests.
    #[doc(hidden)]
    pub fn set_icon_theme_for_test(&mut self, icons: VsCodeIconTheme) {
        if self.is_dark_theme {
            self.icon_theme_dark = icons;
        } else {
            self.icon_theme_light = icons;
        }
    }

    /// Opens an in-memory buffer at `rel_path` (used for virtual buffers and benchmarks).
    pub fn open_memory_buffer(&mut self, rel_path: PathBuf, text: &str, preview: bool) -> BufferId {
        let lang = LanguageId::from_path(&rel_path);
        let id = BufferId(self.next_buffer_id);
        self.next_buffer_id += 1;
        let mut buf = TextBuffer::from_str(id, text);
        buf.set_path(Some(rel_path.clone()));
        let mut engine = SyntaxEngine::new();
        let is_tm = self.extensions.hot_reload.matches_textmate_path(&rel_path);
        let snap = if let Some(tm_snap) =
            self.extensions
                .hot_reload
                .highlight_if_matched(id, buf.version(), &rel_path, buf.rope())
        {
            tm_snap
        } else if text.len() <= 512 * 1024 {
            engine.parse_full(id, buf.version(), lang, buf.rope())
        } else {
            Arc::new(empty_syntax_snapshot(id, buf.version(), lang))
        };
        let ver = buf.version();
        let line_ending = buf.line_ending();
        let crumbs = build_breadcrumbs_for_path(&rel_path, &snap, 0);
        let title = rel_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("untitled")
            .to_owned();

        self.path_to_buffer.insert(rel_path.clone(), id);
        self.buffers.insert(id, BufferEntry::new(buf, lang, snap));
        if !is_tm
            && let Some(worker) = &self.syntax_worker
            && let Some(entry) = self.buffers.get(&id)
        {
            worker.send(SyntaxRequest::ParseFull {
                buffer_id: id,
                version: ver,
                language: lang,
                rope: entry.buffer.rope().clone(),
            });
            self.worker_seeded_buffers.insert(id);
        }

        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title,
            rel_path,
            language: lang,
            kind: TabKind::Text,
            is_preview: preview,
            is_sticky: false,
            is_dirty: false,
            cursor_line: 1,
            cursor_col: 1,
            line_ending,
            breadcrumbs: crumbs,
        };
        self.open_grid_tab(tab, preview, None);
        self.find_widget.mark_dirty();
        self.focus_editor_pending = true;
        self.sync_active_metadata();
        id
    }

    /// A background read may finish after another editor has opened and edited the file.
    pub(crate) fn cache_loaded_document(&mut self, rel_path: &Path, buf: TextBuffer) -> BufferId {
        if let Some(&existing) = self.path_to_buffer.get(rel_path) {
            return existing;
        }
        let lang = LanguageId::from_path(rel_path);
        if let Some(sup) = &self.lsp_supervisor {
            sup.notify_did_open(&buf, lang);
        }
        let id = self.cache_local_document(rel_path, buf, lang);
        self.request_inlay_hints_for_buffer(id);
        id
    }

    /// Preference files need local syntax too, without sending their contents to a language server.
    pub(crate) fn cache_local_document(
        &mut self, rel_path: &Path, buf: TextBuffer, lang: LanguageId,
    ) -> BufferId {
        let id = buf.id();
        let ver = buf.version();
        let snap = Arc::new(empty_syntax_snapshot(id, ver, lang));
        if let Some(worker) = &self.syntax_worker {
            worker.send(SyntaxRequest::ParseFull {
                buffer_id: id,
                version: ver,
                language: lang,
                rope: buf.rope().clone(),
            });
            self.worker_seeded_buffers.insert(id);
        }
        self.path_to_buffer.insert(rel_path.to_path_buf(), id);
        self.buffers.insert(id, BufferEntry::new(buf, lang, snap));
        id
    }

    pub(crate) fn load_buffer_if_needed(&mut self, rel_path: &Path) -> Option<BufferId> {
        if let Some(&id) = self.path_to_buffer.get(rel_path) {
            return Some(id);
        }
        if let Some(index) = &self.workspace_index {
            let abs = index.root().join(rel_path);
            let bytes = match fs::read(&abs) {
                Ok(b) => b,
                Err(err) => {
                    self.last_settings_error = Some(format!("failed to read {}: {err}", abs.display()));
                    return None;
                }
            };
            let id = BufferId(self.next_buffer_id);
            self.next_buffer_id += 1;
            let buf = TextBuffer::from_bytes_auto_detect(id, Some(abs), &bytes);
            return Some(self.cache_loaded_document(rel_path, buf));
        }
        // Fallback for seeded M1 mode.
        let file = self
            .workspace_files
            .iter()
            .find(|f| f.rel_path == rel_path)?;
        let id = BufferId(self.next_buffer_id);
        self.next_buffer_id += 1;
        let source = editor_groups::seeded_file_text(file);
        let mut buf = TextBuffer::from_str(id, &source);
        buf.set_path(Some(file.rel_path.clone()));
        buf.set_line_ending(file.line_ending);
        let ver = buf.version();
        let snap = Arc::new(empty_syntax_snapshot(id, ver, file.language));
        self.path_to_buffer.insert(rel_path.to_path_buf(), id);
        self.buffers.insert(id, BufferEntry::new(buf, file.language, snap));
        Some(id)
    }

    /// Opens a workspace file, respecting group locks (`preview = true` for single-click).
    pub fn open_file(&mut self, rel_path: &Path, preview: bool) -> bool {
        self.open_file_at(rel_path, preview, None)
    }

    pub(crate) fn open_file_at(&mut self, rel_path: &Path, preview: bool, target: Option<u64>) -> bool {
        if rel_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("code-workspace"))
            && !self.multi_root.pending_open_workspace.as_deref().is_some_and(|p| p == rel_path)
            && !matches!(self.multi_root.workspace.mode(), rscode_workspace::WorkspaceMode::WorkspaceFile(p) if p == rel_path)
        {
            if self.in_ui_frame {
                self.multi_root.pending_open_workspace = Some(rel_path.to_path_buf());
                return true;
            }
            return self.open_workspace_file(rel_path).is_ok();
        }
        self.open_file_with_history(rel_path, preview, true, target)
    }

    pub(super) fn open_file_with_history(
        &mut self,
        rel_path: &Path,
        preview: bool,
        record_nav: bool,
        target: Option<u64>,
    ) -> bool {
        let preview = preview && self.workbench_enable_preview;
        if self.auto_save.mode() == AutoSaveMode::OnFocusChange
            && let Some(prev_buf_id) = self.active_buffer_id()
            && self.buffers.get(&prev_buf_id).is_some_and(|e| e.buffer.is_dirty())
        {
            let _ = self.save_buffer_by_id(prev_buf_id);
        }
        let Some(buf_id) = self.load_buffer_if_needed(rel_path) else {
            return false;
        };
        self.show_loaded_document_at(rel_path, buf_id, preview, record_nav, target)
    }

    pub(crate) fn show_loaded_document(
        &mut self,
        rel_path: &Path,
        buf_id: BufferId,
        preview: bool,
        record_nav: bool,
    ) -> bool {
        self.show_loaded_document_at(rel_path, buf_id, preview, record_nav, None)
    }

    pub(crate) fn show_loaded_document_in_group(
        &mut self,
        rel_path: &Path,
        buf_id: BufferId,
        preview: bool,
        record_nav: bool,
        group_id: u64,
    ) -> bool {
        self.show_loaded_document_at(rel_path, buf_id, preview, record_nav, Some(group_id))
    }

    fn show_loaded_document_at(
        &mut self,
        rel_path: &Path,
        buf_id: BufferId,
        preview: bool,
        record_nav: bool,
        target: Option<u64>,
    ) -> bool {
        if record_nav
            && let Some(prev) = self.current_nav_location()
            && prev.path != rel_path
        {
            self.nav_history.record_jump(prev);
        }
        let Some(entry) = self.buffers.get(&buf_id) else {
            return false;
        };
        let title = rel_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("untitled")
            .to_owned();
        let tab_width = self.editor_settings_for_lang(entry.language).render.tab_width;
        let (line_1, col_1) = entry.buffer.primary_cursor_line_col_1based(tab_width);
        let line_ending = entry.buffer.line_ending();
        let is_dirty = entry.buffer.is_dirty();
        let lang = entry.language;
        let crumbs = build_breadcrumbs_for_path(rel_path, &entry.syntax, line_1.saturating_sub(1));

        let tab_id = self.editor_groups.alloc_tab_id();
        let tab = EditorTab {
            id: tab_id,
            title,
            rel_path: rel_path.to_path_buf(),
            language: lang,
            kind: TabKind::Text,
            is_preview: preview,
            is_sticky: false,
            is_dirty,
            cursor_line: line_1,
            cursor_col: col_1,
            line_ending,
            breadcrumbs: crumbs,
        };
        let Some(group_id) = self.place_text_tab(tab, preview, target) else {
            return false;
        };
        if self.editor_groups.active_group().is_none_or(|g| g.id != group_id) {
            return true;
        }
        if self.editor_groups.modal.is_none() {
            self.auto_reveal_in_explorer(rel_path);
        }
        self.nav_history.record_opened_file(rel_path);
        self.find_widget.mark_dirty();
        self.terminal_focused = false;
        self.focus_editor_pending = true;
        self.sync_active_metadata();
        true
    }

    /// Moves the active tab's primary cursor to a 1-based `(line, col)` coordinate and scrolls into view.
    pub fn goto_line_in_active_tab(&mut self, line: u32, col: Option<u32>) {
        let line_0 = line.saturating_sub(1);
        let col_0 = col.unwrap_or(1).saturating_sub(1);
        if let Some(entry) = self.active_buffer_entry_mut() {
            let max_line = entry.buffer.line_count().saturating_sub(1);
            let clamped = line_0.min(max_line);
            let char_idx = entry
                .buffer
                .char_index_at_visual_col(clamped, col_0, EDITOR_TAB_WIDTH);
            entry
                .buffer
                .set_selections(SelectionSet::single(Selection::caret(char_idx)));
        }
        if let Some(tab) = self
            .editor_groups
            .active_group_mut()
            .and_then(EditorGroup::active_tab_mut)
        {
            tab.cursor_line = line.max(1);
            if let Some(c) = col {
                tab.cursor_col = c.max(1);
            }
        }
        self.scroll_primary_caret_into_view();
        self.sync_active_metadata();
    }

    pub(crate) fn scroll_primary_caret_into_view(&mut self) {
        let Some((tab_id, buf_id)) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .and_then(|t| self.path_to_buffer.get(&t.rel_path).map(|&id| (t.id, id)))
        else {
            return;
        };
        let Some(entry) = self.buffers.get(&buf_id) else {
            return;
        };
        let eff = self
            .lang_editor_settings
            .get(&entry.language)
            .unwrap_or(&self.default_editor_settings);
        let view = self.tab_views.entry(tab_id).or_default();
        let rect = view.last_rect;
        if rect.w <= 1.0 || rect.h <= 1.0 {
            return;
        }
        let layout = EditorLayout::compute_with_metrics(
            entry.buffer.line_count(),
            self.last_cell_width,
            eff.render.line_height,
            eff.render.line_numbers,
        );
        let hidden = editor_canvas::hidden_ranges_from_folds(&entry.syntax.folds, &view.folded_lines);
        let (_, row, col) = layout.navigation_position(
            &entry.buffer, entry.buffer.selections().primary().head, &hidden, rect.w, &eff.render,
        );
        let caret = Rect::new(
            layout.code_origin_x + col as f32 * layout.cell_w - view.scroll_x,
            layout.pad_top + row as f32 * layout.line_h - view.scroll_y,
            2.0, layout.line_h,
        );
        let margin_y = layout.line_h;
        if caret.y < margin_y {
            view.scroll_y = (view.scroll_y + caret.y - margin_y).max(0.0);
        } else if caret.y + caret.h > rect.h - margin_y {
            view.scroll_y = (view.scroll_y + (caret.y + caret.h) - (rect.h - margin_y)).max(0.0);
        }
        let min_x = layout.code_origin_x;
        let max_x = rect.w - 24.0;
        if caret.x < min_x {
            view.scroll_x = (view.scroll_x + caret.x - min_x).max(0.0);
        } else if caret.x > max_x {
            view.scroll_x = (view.scroll_x + caret.x - max_x).max(0.0);
        }
    }

    pub(crate) fn sync_active_metadata(&mut self) {
        self.editor_group_count = self.editor_groups.leaf_count();
        let group = self.editor_groups.active_group();
        let tab = group.and_then(EditorGroup::active_tab_ref);
        self.nav_history.sync_active_tab(tab);
        let (Some(group), Some(tab)) = (group, tab) else {
            return;
        };
        let active_group_id = group.id;
        let tab_id = tab.id;
        let Some(&buf_id) = self.path_to_buffer.get(&tab.rel_path) else {
            return;
        };
        let Some(entry) = self.buffers.get_mut(&buf_id) else {
            return;
        };
        entry.refresh_gutter_diff();
        let (line_1, col_1) = entry.buffer.primary_cursor_line_col_1based(EDITOR_TAB_WIDTH);
        let is_dirty = entry.buffer.is_dirty();
        let ending = entry.buffer.line_ending();
        let lang = entry.language;
        let line_0 = line_1.saturating_sub(1);
        let crumbs_key = (tab_id, entry.syntax.version, line_0);
        let need_crumbs = self.last_synced_breadcrumbs_key != Some(crumbs_key);

        let updated_crumbs = if need_crumbs {
            let rel_path = self
                .editor_groups
                .find_group(active_group_id)
                .and_then(EditorGroup::active_tab_ref)
                .map(|t| t.rel_path.clone());
            rel_path.map(|rp| {
                let entry = self.buffers.get_mut(&buf_id).expect("buffer exists");
                entry.cached_breadcrumbs(&rp, line_0).to_vec()
            })
        } else {
            None
        };

        let entry_version = self.buffers.get(&buf_id).map_or(0, |e| e.buffer.version());
        self.active_language = lang;
        self.active_line_ending = ending;

        if let Some(tab) = self
            .editor_groups
            .find_group_mut(active_group_id)
            .and_then(EditorGroup::active_tab_mut)
        {
            tab.cursor_line = line_1;
            tab.cursor_col = col_1;
            tab.line_ending = ending;
            tab.language = lang;
            let is_diff = matches!(tab.kind, TabKind::Diff { .. });
            let is_writable_diff = match tab.kind {
                TabKind::Diff { diff_id } => self
                    .diff_tabs
                    .get(&diff_id)
                    .is_some_and(|d| d.source == DiffSource::WorkingTree),
                TabKind::Text => true,
                TabKind::Terminal { .. } | TabKind::MarkdownPreview | TabKind::SvgPreview | TabKind::SettingsEditor | TabKind::KeybindingsEditor | TabKind::ExtensionDetail { .. } => false,
            };
            if !is_diff && let Some(crumbs) = updated_crumbs {
                tab.breadcrumbs = crumbs;
                self.last_synced_breadcrumbs_key = Some(crumbs_key);
            }
            if is_writable_diff {
                if is_dirty {
                    tab.mark_dirty();
                } else if tab.is_dirty && entry_version > 0 && self.workspace_index.is_some() {
                    tab.is_dirty = false;
                }
            }
        }
    }
}
