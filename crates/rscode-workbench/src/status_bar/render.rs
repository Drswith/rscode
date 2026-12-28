//! Pure-CPU `22px` Status Bar renderer using `vsc_ui` locked item metrics (`ADR-0005` Decision C).
//!
//! Zero heap allocations on steady frames (stack buffers for cursor and indentation labels).

use cpui::{Color, CursorIcon, Side, Style, Ui};
use rscode_core::LineEnding;
use rscode_workspace::CommandId;

use super::visibility::{
    StatusBarItemId, status_bar_item_visibility, toggle_status_bar_item,
};
use super::{active_buffer_indentation, format_cursor_label, format_indentation_label};
use crate::editor_groups::EditorGroup;
use crate::ext_ui::render::render_extension_status_bar_items;
use crate::menus::builders::{StatusBarContextAction, render_status_bar_entry_menu};
use crate::quick_input::QuickInputMode;
use crate::tooltip::workbench_tooltip;
use crate::vsc_ui::{STATUS_BAR_ITEM_RADIUS, pixel_bounds};
use crate::{WorkbenchApp, render_codicon, to_cpui_color};

impl WorkbenchApp {
    // extensions/git/src/statusbar.ts selects Publish or Sync from HEAD.upstream.
    pub(crate) fn status_bar_upstream(&self) -> Option<bool> {
        if !self.git_enabled || self.resolved_settings().effective_value("git.enableStatusBarSync", None)
            .and_then(|v| v.as_bool()) == Some(false)
        {
            return None;
        }
        self.scm_view.status_branch_label().or(self.git_branch.as_deref())?;
        self.git_scm_worker.as_ref()?.branch_has_upstream()
    }

    /// Renders the `22px` Status Bar with interactive QuickPick items and reserved bell slot.
    pub(crate) fn render_status_bar(&mut self, ui: &mut Ui<'_>) {
        let metrics = self.shell_metrics;
        let is_modern = metrics.is_modern();
        let hard_borders = metrics.has_hard_chrome_borders();
        // Live Electron `1.151.1` keeps Status Bar directly on `statusBar.background`
        // (`#191A1B` Dark 2026, `#FAFAFD` Light 2026, `#181818` Dark Modern) rather than `shell_bg`.
        // statusbarColorProvider.ts excludes initialization and honors the user opt-out.
        use crate::debug::DebugSessionStatus::{Running, Stopped};
        let debugging = matches!(self.debug.status, Running | Stopped)
            && ui.local(("debug-status-color", self.settings_revision), || {
                self.resolved_settings().effective_value("debug.enableStatusBarColor", None)
                    .and_then(|v| v.as_bool()).unwrap_or(true)
            });
        let (bg, fg) = if debugging {
            (self.colors.status_bar_debugging_bg, self.colors.status_bar_debugging_fg)
        } else {
            (self.colors.status_bar_bg, self.colors.status_bar_fg)
        };
        let (bg, fg) = (to_cpui_color(bg), to_cpui_color(fg));
        let border = to_cpui_color(self.colors.status_bar_border);
        let hover_fg = to_cpui_color(self.colors.status_bar_item_hover_fg);
        let hover_bg = to_cpui_color(self.colors.status_bar_item_hover_bg);
        let normal = (crate::transparent(), fg, hover_fg, hover_bg);
        let bar_h = metrics.status_bar_height();
        let item_h = metrics.status_bar_item_height();

        let (cursor_line, cursor_col, ending, lang) = self
            .editor_groups
            .active_group()
            .and_then(EditorGroup::active_tab_ref)
            .map_or(
                (1, 1, self.active_line_ending, self.active_language),
                |tab| (tab.cursor_line, tab.cursor_col, tab.line_ending, tab.language),
            );
        let ending_str = match ending {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
        };
        let sel_count = self
            .active_buffer_entry()
            .map_or(1, |e| e.buffer.selections().as_slice().len());
        let encoding_name = self
            .active_buffer_entry()
            .map_or("UTF-8", |e| e.buffer.encoding().name());
        let (insert_spaces, tab_size) = active_buffer_indentation(self);
        let syntax_language = self.active_buffer_entry()
            .map(|e| e.language)
            .filter(|lang| *lang != rscode_syntax::LanguageId::PlainText);

        let (show_blame, screen_reader) = ui.local(("status-config", self.settings_revision), || {
            let settings = self.resolved_settings();
            let enabled = settings.effective_value("git.blame.statusBarItem.enabled", None);
            let support = settings.effective_value("editor.accessibilitySupport", None);
            (enabled.and_then(|v| v.as_bool()).unwrap_or(true),
             support.as_ref().and_then(|v| v.as_str()) == Some("on"))
        });
        let sb_vis = status_bar_item_visibility();
        let sync_upstream = self.status_bar_upstream();
        let compact_git = sync_upstream.is_some() && sb_vis.is_visible(StatusBarItemId::Sync)
            && sb_vis.is_visible(StatusBarItemId::Checkout);
        let compact_language = syntax_language.is_some() && sb_vis.is_visible(StatusBarItemId::EditorLanguageStatus)
            && sb_vis.is_visible(StatusBarItemId::EditorLanguage);
        // The built-in sample uses a compact row and 12px icons.
        let sample = self.workspace_index.is_none();
        let left_gap = if !sample { 0 } else if is_modern { 4 } else { 6 };
        // statusbarpart.css:97–134. One declaration drives both the label's CSS
        // margins and the surrounding item that receives hover and context events.
        let insets = |id| {
            use StatusBarItemId::*;
            match id {
                RemoteHost | Checkout | Sync | Problems if sample => (0, 0, 5),
                RemoteHost | ScreenReaderMode | Notifications => (0, 0, 8),
                Checkout if compact_git => (5, 0, 3),
                Sync if compact_git => (0, 5, 3),
                EditorLanguageStatus if compact_language => (5, 0, 3),
                EditorLanguage if compact_language => (0, 5, 3),
                _ => (3, 3, 5),
            }
        };
        // Preserve the Classic one-stroke baseline lift on centered text only.
        let baseline_inset = if hard_borders { 2.0 * crate::vsc_ui::STROKE_THICKNESS } else { 0.0 };
        let font = crate::vsc_ui::system_font::system_font_at(12.0).tabular_nums();
        let label_text = |ui: &mut Ui<'_>, text: &str, fg: Color| {
            let width = ui.font_system().measure(font, text) + font.letter_spacing;
            ui.text(text).font(font.kind).text_size(font.size).line_height(16).mb(baseline_inset).tabular_nums(true)
                .letter_spacing(font.letter_spacing).w(width).text_color(status_ink(text, fg));
        };
        // statusbarItem.ts renders Codicon spans interleaved with preformatted text.
        // Preserve the measured advance of each literal space, including its fraction.
        let gap = if sample { 4.0 } else { ui.font_system().measure(font, " ") + font.letter_spacing };
        // The built-in sample uses the host font for its compact icon-and-text row.
        let icon_label = |ui: &mut Ui<'_>, text: &str, color: Color| {
            if sample {
                ui.text(text).text_size(12).text_color(status_ink(text, color));
            } else {
                label_text(ui, text, color);
            }
        };
        let item_style = |id| {
            let (left, right, padding) = insets(id);
            let item = Style::row().gap(gap).h(item_h).ml(left).mr(right).px(padding).items_center();
            if is_modern { item.rounded(STATUS_BAR_ITEM_RADIUS) } else { item }
        };
        let item_hit_rect = |id, rect: cpui::Rect| {
            if rect.w <= 0.0 { return rect; }
            let (left, right, _) = insets(id);
            pixel_bounds(cpui::Rect::new(rect.x - left as f32, rect.y, rect.w + (left + right) as f32, rect.h))
        };
        let attribution = if show_blame && sb_vis.is_visible(StatusBarItemId::Blame) {
            super::blame::current(self, ui, cursor_line)
        } else {
            None
        };

        crate::menus::builders::set_blame_available(attribution.is_some());

        let mut indent_buf = [0u8; 24];
        let indent_label = format_indentation_label(insert_spaces, tab_size, &mut indent_buf);
        let mut cursor_buf = [0u8; 48];
        let cursor_label = format_cursor_label(cursor_line, cursor_col, sel_count, &mut cursor_buf);

        let when_ctx = self.when_context();

        let mut ext_cmd_clicked: Option<String> = None;
        let mut open_picker: Option<(QuickInputMode, &'static str)> = None;
        let mut show_problems = false;
        let mut toggle_notifications = false;

        let icons = if self.is_dark_theme {
            &self.icon_theme_dark
        } else {
            &self.icon_theme_light
        };
        let font_kinds = self.font_kinds;
        let nls = std::sync::Arc::clone(&self.nls_catalog);

        // statusbarPart.ts getContextMenuActions resolves the entry at the
        // original event, even after the pointer has moved into its menu.
        let mut target = None;
        let pointer = ui.pointer();
        // The label receives the pointer. Its outer item (including margins)
        // receives the context menu and hover service, even over its child icon.
        let mut track = |ui: &mut Ui<'_>, id, rect: cpui::Rect| {
            let outer = item_hit_rect(id, rect);
            if let Some((x, y)) = pointer.filter(|&(x,y)| outer.contains(x, y)) {
                target = Some(id);
                if rect.x.floor() <= x && x < rect.right().ceil() && rect.y <= y && y < rect.bottom()
                    && !matches!(id, StatusBarItemId::ScreenReaderMode | StatusBarItemId::Blame)
                {
                    ui.set_cursor(CursorIcon::Pointer);
                }
            }
        };
        let (_, status_resp) = ui
            .container(Style::column().w_fill().h(bar_h).bg(bg))
            .children_with_response(|ui| {
                // statusbarpart.css:31–42 paints the top border without consuming layout height.
                if hard_borders {
                    ui.container(Style::row().absolute().top(0).w_fill().h(1).bg(border));
                }
                ui.container(Style::row().w_fill().h(bar_h)
                    .pl(if is_modern { 12 } else { 8 })
                    .pr(if is_modern { 12 } else { 2 })
                    .pb(if is_modern { 4 } else { 0 }).items_center().justify_between())
                .children(|ui| {
                    // Left group: Remote, Git Branch, Problems, active chord/LSP status, ext items.
                    ui.row().gap(left_gap).items_center().children(|ui| {
                        // 1. Remote / Window capsule
                        if sb_vis.is_visible(StatusBarItemId::RemoteHost) {
                            let remote_badge = self.remote.status_badge();
                            let remote = if remote_badge.is_some() && self.colors.status_bar_remote_bg.a != 0 {
                                (to_cpui_color(self.colors.status_bar_remote_bg), to_cpui_color(self.colors.status_bar_remote_fg),
                                 to_cpui_color(self.colors.status_bar_remote_hover_fg), to_cpui_color(self.colors.status_bar_remote_hover_bg))
                            } else {
                                normal
                            };
                            let (_, rem_resp) = status_item_box(ui, 0x5b00_0001_u64, item_style(StatusBarItemId::RemoteHost), remote, |ui, item_fg| {
                                render_codicon(ui, icons, font_kinds, "remote", "⇄", 12.0, item_fg);
                                if let Some(badge) = remote_badge {
                                    ui.text(badge).text_size(12).font_semibold().text_color(status_ink(badge, item_fg));
                                }
                            });
                            track(ui, StatusBarItemId::RemoteHost, rem_resp.rect());
                            crate::vsc_ui::VscHoverTooltip::show_status_item(
                                ui, &rem_resp, item_hit_rect(StatusBarItemId::RemoteHost, rem_resp.rect()), "Open a Remote Window", None::<&str>,
                            );
                            if rem_resp.clicked() {
                                open_picker = Some((QuickInputMode::RemotePicker, ""));
                            }
                        }

                        // 2. Git Branch & sync
                        // The built-in sample workspace retains its compact branch item.
                        let branch_label = if sample { self.scm_view.status_branch_label() } else { self.scm_view.head_label() }
                            .or(self.git_branch.as_deref())
                            .or(sample.then_some("main"));
                        if let Some(branch) = branch_label.filter(|_| sb_vis.is_visible(StatusBarItemId::Checkout)) {
                            let (_, br_resp) = status_item_box(ui, 0x5b00_0002_u64, item_style(StatusBarItemId::Checkout), normal, |ui, item_fg| {
                                // extensions/git/src/statusbar.ts: detached HEAD has no branch.
                                let icon = match self.scm_view.snapshot() {
                                    _ if sample => "git-branch",
                                    Some(s) if s.branch.is_none() => "git-commit",
                                    Some(_) if self.scm_view.has_conflicts => "git-branch-conflicts",
                                    Some(s) if !s.staged.is_empty() => "git-branch-staged-changes",
                                    Some(s) if !s.working_tree.is_empty() => "git-branch-changes",
                                    _ => "git-branch",
                                };
                                render_codicon(ui, icons, font_kinds, icon, "⎇", if sample { 12.0 } else { 16.0 }, item_fg);
                                icon_label(ui, branch, item_fg);
                            });
                            track(ui, StatusBarItemId::Checkout, br_resp.rect());
                            crate::vsc_ui::VscHoverTooltip::show_status_item(
                                ui, &br_resp, item_hit_rect(StatusBarItemId::Checkout, br_resp.rect()), "Checkout Branch", None::<&str>,
                            );
                            if br_resp.clicked() {
                                open_picker = Some((QuickInputMode::BranchPicker, ""));
                            }
                        }

                        if sb_vis.is_visible(StatusBarItemId::Sync)
                            && let Some(upstream) = sync_upstream
                        {
                            let (icon, title) = if upstream {
                                ("sync", "Sync Changes (unavailable)")
                            } else {
                                ("cloud-upload", "Publish Branch (unavailable)")
                            };
                            let (_, resp) = status_item_box(ui, 0x5b00_0003_u64, item_style(StatusBarItemId::Sync), normal, |ui, item_fg| {
                                render_codicon(ui, icons, font_kinds, icon, "⇅", 16.0, item_fg);
                            });
                            track(ui, StatusBarItemId::Sync, resp.rect());
                            crate::vsc_ui::VscHoverTooltip::show_status_item(
                                ui, &resp, item_hit_rect(StatusBarItemId::Sync, resp.rect()), title, None::<&str>,
                            );
                        }

                        // 3. Problems counter
                        if sb_vis.is_visible(StatusBarItemId::Problems) {
                            let (_, diag_resp) = status_item_box(ui, 0x5b00_0004_u64, item_style(StatusBarItemId::Problems), normal, |ui, item_fg| {
                                let size = if sample { 12.0 } else { 16.0 };
                                render_codicon(ui, icons, font_kinds, "error", "⊗", size, item_fg);
                                icon_label(ui, self.diagnostics.error_count_str(), item_fg);
                                render_codicon(ui, icons, font_kinds, "warning", "△", size, item_fg);
                                icon_label(ui, self.diagnostics.warning_count_str(), item_fg);
                            });
                            track(ui, StatusBarItemId::Problems, diag_resp.rect());
                            let chord = crate::tooltip::resolve_command_chord(
                                &self.keymap, CommandId::VIEW_PROBLEMS, when_ctx,
                            ).map(|ch| crate::tooltip::DisplayChord::new(ch, self.keymap.platform()));
                            crate::vsc_ui::VscHoverTooltip::show_status_item(
                                ui, &diag_resp, item_hit_rect(StatusBarItemId::Problems, diag_resp.rect()), "Show Problems", chord,
                            );
                            if diag_resp.clicked() {
                                show_problems = true;
                            }
                        }

                        // 4. Active chord banner / LSP status message only (zero "Ready · Pure CPU").
                        if let Some(banner) = &self.pending_chord_banner {
                            ui.text(banner.as_str()).text_size(12).text_color(fg);
                        } else if let Some(status) = &self.lsp_status_message {
                            ui.text(status.as_str()).text_size(12).text_color(fg);
                        }

                        // 5. Extension-contributed Status Bar items.
                        if let Some(cmd) = render_extension_status_bar_items(
                            &self.ext_ui,
                            ui,
                            fg,
                            hover_fg,
                            hover_bg,
                            &self.keymap,
                            when_ctx,
                        ) {
                            ext_cmd_clicked = Some(cmd);
                        }
                    });

                    // Right group: Cursor, Indentation, Encoding, EOL, Language, Bell slot.
                    ui.row().items_center().children(|ui| {
                        let entry = item_style(StatusBarItemId::EditorSelection);
                        // GitBlameStatusBarItem (priority 200) precedes accessibilityStatus.ts (100.6).
                        if let Some(label) = attribution.as_deref() {
                            // blame.ts preserves a space. Keep its fractional advance in the text box.
                            let space = ui.font_system().measure(font, " ") + font.letter_spacing;
                            // statusbarpart.css caps the item at 40vw including icon, padding and margins.
                            let available = ui.window_size().0 * 0.4 - 16.0 - 2.0 * (3.0 + 5.0) - space.floor();
                            let width = (ui.font_system().measure(font, label) + font.letter_spacing + space.fract())
                                .min(available.max(0.0));
                            let (blame_hov, blame_prev) = status_item_hover_state(ui, 0x5b00_0010_u64);
                            let blame_fg = if blame_hov { hover_fg } else { fg };
                            let (_, resp) = ui.container(entry.gap(space.floor()))
                                .hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| {
                                    // statusbarpart.css inherits the label ink, codicon.css uses grayscale smoothing.
                                    render_codicon(ui, icons, font_kinds, "git-commit", "●", 16.0, crate::vsc_ui::codicon_ink(blame_fg));
                                    ui.text(label).font(font.kind).w(width).text_size(font.size).line_height(16).mb(baseline_inset).tabular_nums(true)
                                        .letter_spacing(font.letter_spacing).truncate().text_color(blame_fg);
                                });
                            record_status_item_rect(ui, 0x5b00_0010_u64, blame_prev, resp.rect());
                            track(ui, StatusBarItemId::Blame, resp.rect());
                            workbench_tooltip(ui, &resp, "Git Blame Information", None, Side::Top, &self.keymap, when_ctx);
                        }
                        if screen_reader && sb_vis.is_visible(StatusBarItemId::ScreenReaderMode) {
                            let prominent = to_cpui_color(self.colors.status_bar_prominent_bg);
                            let key = 0x5b00_0012_u64;
                            let (hovered, prev) = status_item_hover_state(ui, key);
                            let text = if hovered {
                                to_cpui_color(self.colors.status_bar_prominent_hover_fg)
                            } else {
                                self.colors.status_bar_prominent_fg.map_or(fg, to_cpui_color)
                            };
                            // statusbarpart.css: .has-background-color absorbs both 3px margins.
                            // Align the 12px label baseline with the adjacent Codicon line box.
                            let (_, resp) = ui.container(entry.mx(0).px(8).bg(prominent))
                                .hover(|s| s.bg(to_cpui_color(self.colors.status_bar_prominent_hover_bg)))
                                .children_with_response(|ui| label_text(ui, "Screen Reader Optimized", text));
                            track(ui, StatusBarItemId::ScreenReaderMode, resp.rect());
                            record_status_item_rect(ui, key, prev, resp.rect());
                        }
                        if sb_vis.is_visible(StatusBarItemId::EditorSelection) {
                            let (cur_hov, cur_prev) = status_item_hover_state(ui, 0x5b00_0011_u64);
                            let cur_fg = if cur_hov { hover_fg } else { fg };
                            let (_, cur_resp) = ui.container(entry).hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| label_text(ui, cursor_label, cur_fg));
                            record_status_item_rect(ui, 0x5b00_0011_u64, cur_prev, cur_resp.rect());
                            track(ui, StatusBarItemId::EditorSelection, cur_resp.rect());
                            let chord = crate::tooltip::resolve_command_chord(
                                &self.keymap, CommandId::GOTO_LINE, when_ctx,
                            ).map(|ch| crate::tooltip::DisplayChord::new(ch, self.keymap.platform()));
                            crate::vsc_ui::VscHoverTooltip::show_status_item(
                                ui, &cur_resp, item_hit_rect(StatusBarItemId::EditorSelection, cur_resp.rect()),
                                nls.lookup_plain(crate::nls::keys::SB_SELECTION), chord,
                            );
                            if cur_resp.clicked() {
                                open_picker = Some((QuickInputMode::GotoLine, ":"));
                            }
                        }

                        for (item_id, label, tip, mode) in [
                            (StatusBarItemId::EditorIndentation, indent_label, nls.lookup_plain(crate::nls::keys::SB_INDENTATION), QuickInputMode::IndentationPicker),
                            (StatusBarItemId::EditorEncoding, encoding_name, nls.lookup_plain(crate::nls::keys::SB_ENCODING), QuickInputMode::EncodingPicker),
                            (StatusBarItemId::EditorEndOfLine, ending_str, nls.lookup_plain(crate::nls::keys::SB_EOL), QuickInputMode::EolPicker),
                            (StatusBarItemId::EditorLanguage, lang.display_name(), nls.lookup_plain(crate::nls::keys::SB_LANGUAGE), QuickInputMode::LanguagePicker),
                        ] {
                            // languageStatus.ts:199–226,369. Report the active syntax provider.
                            let style = item_style(item_id);
                            if item_id == StatusBarItemId::EditorLanguage
                                && sb_vis.is_visible(StatusBarItemId::EditorLanguageStatus)
                                && let Some(language) = syntax_language
                            {
                                let (ls_hov, ls_prev) = status_item_hover_state(ui, 0x5b00_001f_u64);
                                let ls_fg = if ls_hov { hover_fg } else { fg };
                                let (_, status) = ui.container(item_style(StatusBarItemId::EditorLanguageStatus)).hover(|s| s.bg(hover_bg)).children_with_response(|ui| {
                                    render_codicon(ui, icons, font_kinds, "bracket", "{}", 16.0, ls_fg);
                                });
                                record_status_item_rect(ui, 0x5b00_001f_u64, ls_prev, status.rect());
                                track(ui, StatusBarItemId::EditorLanguageStatus, status.rect());
                                crate::vsc_ui::VscHoverTooltip::show_status_item(
                                    ui, &status, item_hit_rect(StatusBarItemId::EditorLanguageStatus, status.rect()),
                                    language.display_name(), None::<&str>,
                                );
                            }
                            if !sb_vis.is_visible(item_id) {
                                continue;
                            }
                            let key = 0x5b00_0020_u64 + item_id as u64;
                            let (item_hov, item_prev) = status_item_hover_state(ui, key);
                            let item_fg = if item_hov { hover_fg } else { fg };
                            let (_, r) = ui.container(style).hover(|s| s.bg(hover_bg))
                                .children_with_response(|ui| label_text(ui, label, item_fg));
                            track(ui, item_id, r.rect());
                            record_status_item_rect(ui, key, item_prev, r.rect());
                            crate::vsc_ui::VscHoverTooltip::show_status_item(
                                ui, &r, item_hit_rect(item_id, r.rect()), tip, None::<&str>,
                            );
                            if r.clicked() {
                                open_picker = Some((mode, ""));
                            }
                        }

                        // Rightmost Notifications Bell slot (`DRS-327`).
                        if sb_vis.is_visible(StatusBarItemId::Notifications)
                            && crate::notifications::render_bell_item(
                                &mut self.notifications,
                                ui,
                                item_h,
                                is_modern,
                                hover_bg,
                                fg,
                                hover_fg,
                                icons,
                                font_kinds,
                                &self.keymap,
                                when_ctx,
                            )
                        {
                            toggle_notifications = true;
                        }
                    });
                });
            });

        if toggle_notifications {
            self.notifications.toggle_center();
        }
        if show_problems {
            self.execute_command(CommandId::VIEW_PROBLEMS);
        }
        if let Some((mode, seed)) = open_picker {
            self.open_quick_input(mode, seed.to_owned());
        }

        if sb_vis.is_visible(StatusBarItemId::Notifications)
            && let Some(rect) = self.notifications.rects.bell_rect
        {
            track(ui, StatusBarItemId::Notifications, rect);
        }
        match render_status_bar_entry_menu(ui, &status_resp, sb_vis, target) {
            StatusBarContextAction::None => {}
            StatusBarContextAction::HideStatusBar => {
                self.status_bar_visible = false;
            }
            StatusBarContextAction::ToggleItem(item_id) => {
                toggle_status_bar_item(item_id);
            }
        }

        if let Some(cmd) = ext_cmd_clicked {
            self.invoke_extension_command(&cmd);
        }
    }
}

fn status_item_hover_state(ui: &mut Ui<'_>, key: u64) -> (bool, cpui::Rect) {
    let last_rect = ui.local_mut(key, || cpui::Rect::new(0.0, 0.0, 0.0, 0.0), |r| *r);
    let hovered = ui
        .input()
        .pointer
        .is_some_and(|(px, py)| last_rect.w > 0.0 && pixel_bounds(last_rect).contains(px, py));
    (hovered, last_rect)
}

fn record_status_item_rect(ui: &mut Ui<'_>, key: u64, prev: cpui::Rect, next: cpui::Rect) {
    if next.w > 0.0 && next != prev {
        ui.local_mut(key, || next, |r| *r = next);
    }
}

fn status_item_box(
    ui: &mut Ui<'_>,
    key: u64,
    style: Style,
    (bg, fg, hover_fg, hover_bg): (Color, Color, Color, Color),
    content: impl FnOnce(&mut Ui<'_>, Color),
) -> ((), cpui::Response) {
    let (hovered, prev) = status_item_hover_state(ui, key);
    let item_fg = if hovered { hover_fg } else { fg };
    let out = ui
        .container(style.bg(bg))
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| content(ui, item_fg));
    record_status_item_rect(ui, key, prev, out.1.rect());
    out
}

// cpui-test exposes label geometry and pixels but omits the original text color.
#[cfg(test)]
thread_local! {
    static WATCH_LABEL: std::cell::Cell<(&'static str, Option<Color>)> = const {
        std::cell::Cell::new(("", None))
    };
}

fn status_ink(_label: &str, ink: Color) -> Color {
    #[cfg(test)]
    {
        let (label, _) = WATCH_LABEL.get();
        if label == _label {
            WATCH_LABEL.set((label, Some(ink)));
        }
    }
    ink
}

#[test]
fn language_status_visibility_is_independent_of_the_mode_picker() {
    use cpui_test::{Harness, Role, Setup};
    use rscode_theme::IconThemeProvider;

    let mut app = WorkbenchApp::new(Vec::new());
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let bracket = app.icon_theme_dark.codicon_char("bracket").unwrap().to_string();
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    let visible = |h: &Harness<WorkbenchApp>, name: &str| {
        h.all(Role::Label).iter().any(|el| el.name() == Some(name) && bar.contains(el.center().0, el.center().1))
    };
    assert!(visible(&h, &bracket));
    toggle_status_bar_item(StatusBarItemId::EditorLanguageStatus);
    h.frame();
    let hidden = !visible(&h, &bracket);
    toggle_status_bar_item(StatusBarItemId::EditorLanguageStatus);
    assert!(hidden && visible(&h, "Rust"));
}

#[test]
fn status_picker_does_not_inherit_a_warm_command_center_hover() {
    use cpui_test::{Harness, Role, Setup};
    use std::time::Duration;

    let mut app = WorkbenchApp::with_platform(Vec::new(), rscode_workspace::Platform::MacOs);
    app.apply_settings_jsonc(Some(r#"{ "workbench.hover.delay": 300 }"#), None).unwrap();
    let mut fonts = cpui_test::fonts();
    app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
    let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
    h.settle();
    let picker = h.find(Role::Label, "Rust").unwrap().center();
    h.move_to((640.0, crate::vsc_ui::TITLE_BAR_HEIGHT * 0.5));
    h.advance(Duration::from_millis(350));
    assert!(crate::vsc_ui::active_tooltip_id().is_some());
    h.move_to(picker);
    h.advance(Duration::from_millis(200));
    assert!(crate::vsc_ui::active_tooltip_id().is_none());
    h.advance(Duration::from_millis(150));
    assert!(crate::vsc_ui::active_tooltip_id().is_some());
}

#[test]
fn status_label_hover_colors_and_remote_badge_pixels_match_theme() {
    use cpui_test::{Harness, Role, Setup};
    use rscode_theme::Rgba8;

    for theme in ["Light 2026", "Dark 2026", "Light Modern", "Dark Modern"] {
        let mut app = WorkbenchApp::new(Vec::new());
        let settings = format!(r#"{{"workbench.colorTheme":"{theme}","editor.accessibilitySupport":"on"}}"#);
        app.apply_settings_jsonc(Some(&settings), None).unwrap();
        app.open_memory_buffer("sample.rs".into(), "fn main() {}", false);
        app.remote.status_badge = Some("SSH: host".into());
        let mut fonts = cpui_test::fonts();
        app.set_font_kinds(WorkbenchApp::configure_fonts(&mut fonts));
        let mut h = Harness::with(Setup::new().size(1280, 800).fonts(fonts).motion(false), app);
        h.settle();
        let badge = h.find(Role::Label, "SSH: host").unwrap();
        let r = badge.rect();
        let pixels = |h: &Harness<WorkbenchApp>| {
            let s = h.snapshot();
            let mut out = Vec::new();
            for y in r.y.ceil() as usize..r.bottom().floor() as usize {
                for x in r.x.ceil() as usize - 16..r.right().floor() as usize {
                    out.push(s.pixels[y * s.width as usize + x] & 0xffffff);
                }
            }
            out
        };
        let c = h.app.colors.clone();
        assert_eq!(c.status_bar_remote_fg, Rgba8::rgb(0xffffff));
        let (ink, bg) = match theme {
            "Light 2026" => (0xffffff, 0x0063c1ff),
            "Dark 2026" => (0xffffff, 0x2b718fff),
            "Light Modern" => (0, 0x1f1f1f11),
            "Dark Modern" => (0xffffff, 0xf1f1f133),
            _ => unreachable!(),
        };
        assert_eq!(c.status_bar_remote_hover_fg, Rgba8::rgb(ink));
        assert_eq!(c.status_bar_remote_hover_bg, Rgba8::rgba(bg));
        assert!(pixels(&h).contains(&c.status_bar_remote_bg.to_rgb_u32()));
        let normal = if theme.starts_with("Light") { 0 } else { 0xffffff };
        for (label, expected) in [
            ("Rust", normal),
            ("Ln 1, Col 1", normal),
            ("main", normal),
            ("Screen Reader Optimized", ink),
            ("SSH: host", ink),
        ] {
            let bar = h.app.last_layout.status_bar_rect.unwrap();
            let pos = h.all(Role::Label).into_iter()
                .find(|el| el.name() == Some(label) && bar.contains(el.center().0, el.center().1))
                .unwrap_or_else(|| panic!("{theme} missing {label}")).center();
            h.move_to(pos);
            WATCH_LABEL.set((label, None));
            h.frame();
            assert_eq!(WATCH_LABEL.get().1, Some(Color::hex(expected)), "{theme} {label}");
        }
        h.move_to(badge.center());
        h.frame();
        let hovered = pixels(&h);
        let surface = Rgba8::rgba(bg).blend_over(c.status_bar_bg);
        assert!(hovered.contains(&surface.to_rgb_u32()), "{theme} {surface:?}");
        h.move_to((640.0, 400.0));
        h.app.colors.status_bar_remote_bg = c.status_bar_remote_hover_bg;
        h.app.colors.status_bar_remote_fg = Rgba8::rgb(ink);
        h.frame();
        assert_eq!(pixels(&h), hovered, "{theme}");
        h.app.colors.status_bar_remote_fg = surface;
        h.frame();
        assert!(pixels(&h).iter().all(|&p| p == surface.to_rgb_u32()));

        h.app.debug.status = crate::debug::DebugSessionStatus::Running;
        h.settle();
        h.move_to(h.find(Role::Label, "Rust").unwrap().center());
        WATCH_LABEL.set(("Rust", None));
        h.frame();
        assert_eq!(WATCH_LABEL.get().1, Some(Color::hex(normal)), "{theme} Debug");
    }
}
