//! Diff editor mouse targets, following contextmenu.ts and breakpointEditorContribution.ts.
use cpui::{Response, Ui};
use rscode_core::{Selection, SelectionSet};
use rscode_vsix::MenuLocation;
use rscode_workspace::{CommandId, WhenContext, nls::NlsKey};

use super::{append_ext_menu_section, pick_route, render_diff_context_menu, shortcut_text};
use crate::WorkbenchApp;
use crate::diff_editor::DiffTarget;
use crate::menus::{EditorContextAction, vsc_menu_item_for_cmd};
use crate::nls::keys as nk;
use crate::vsc_ui::{floating_menu, vsc_context_menu};

impl WorkbenchApp {
    pub(crate) fn breakpoint_menu(
        &self, ui: &mut Ui<'_>, resp: &Response, path: &std::path::Path, line: u32,
    ) -> bool {
        let exists = self.debug.breakpoints_for_path(path).is_some_and(|b| b.contains(&line));
        let key = if exists {
            NlsKey::new(
                "vs/workbench/contrib/debug/browser/breakpointsView",
                "removeBreakpoint",
                "Remove Breakpoint",
            )
        } else {
            NlsKey::new(
                "vs/workbench/contrib/debug/browser/breakpointEditorContribution",
                "addBreakpoint",
                "Add Breakpoint",
            )
        };
        vsc_context_menu(ui, resp, |menu| {
            menu.item(self.tr(key));
        })
        .is_some()
    }

    pub(crate) fn diff_canvas_menu(
        &mut self,
        ui: &mut Ui<'_>,
        resp: &Response,
        group_id: u64,
        diff_id: u64,
        line_h: f32,
        tab_width: u32,
    ) {
        let opening = resp.secondary_clicked() && floating_menu::active_menu_rect().is_none();
        if !opening && !floating_menu::is_context_menu_open(resp.id()) {
            return;
        }
        let Some(diff) = self.diff_tabs.get(&diff_id) else {
            return;
        };
        let buffer = self.path_to_buffer.get(&diff.rel_path).and_then(|id| self.buffers.get(id));
        let point = ui.pointer();
        let rect = resp.rect();
        // Keep the original target while the pointer moves over the floating menu.
        let target = ui.local_mut(
            ("diff-context", resp.id(), diff_id),
            || None,
            |saved| {
                if opening {
                    *saved = point.and_then(|(x, y)| {
                        diff.context_target(x - rect.x, y - rect.y, buffer.map(|e| &e.buffer), line_h, tab_width)
                    });
                }
                *saved
            },
        );
        let Some(target) = target else { return };
        if opening {
            self.editor_groups.focus_group(group_id);
        }
        match target {
            DiffTarget::Gutter(Some(line)) => {
                if self.breakpoint_menu(ui, resp, &diff.rel_path, line)
                {
                    self.toggle_breakpoint_at(&diff.rel_path.clone(), line);
                }
                return;
            }
            DiffTarget::Gutter(None) => {
                let action = render_diff_context_menu(
                    ui,
                    resp,
                    &diff.rel_path,
                    &self.keymap,
                    self.when_context(),
                    Some(&self.extensions),
                    &self.nls_catalog,
                );
                self.apply_diff_context_action(group_id, diff_id, action);
                return;
            }
            DiffTarget::Editable(pos) if opening => {
                // contextmenu.ts keeps an existing selection when the click is inside it.
                if let Some(entry) = self.active_buffer_entry_mut()
                    && !entry.buffer.selections().as_slice().iter().any(|s| (s.start()..=s.end()).contains(&pos))
                {
                    entry.buffer.set_selections(SelectionSet::single(Selection::caret(pos)));
                }
                ui.focus(resp);
            }
            _ => {}
        }

        let Some(action) = self.diff_text_menu(ui, resp, target) else { return };
        if action == EditorContextAction::Copy
            && let DiffTarget::Snapshot { right, line } = target
        {
            self.copy_diff_line(ui, diff_id, right, line);
        } else {
            self.apply_editor_context_action(ui, group_id, action);
        }
    }

    fn diff_text_menu(&self, ui: &mut Ui<'_>, resp: &Response, target: DiffTarget) -> Option<EditorContextAction> {
        let env = self.menu_when_env();
        let editable = matches!(target, DiffTarget::Editable(_)) && env.editor_writable;
        let can_copy = if editable { env.can_copy_editor_text() } else { env.empty_selection_clipboard };
        let mut ctx = env.base;
        if !editable {
            ctx.insert(WhenContext::EDITOR_READONLY);
            ctx.remove(WhenContext::EDITOR_HAS_SELECTION | WhenContext::HAS_MULTI_CURSOR);
        }
        let mut routes = Vec::new();
        let chosen = vsc_context_menu(ui, resp, |menu| {
            for (label, key, action, show, enabled) in [
                (nk::MI_CUT, 'x', EditorContextAction::Cut, editable, can_copy),
                (nk::MI_COPY, 'c', EditorContextAction::Copy, true, can_copy),
                (nk::MI_PASTE, 'v', EditorContextAction::Paste, editable, true),
            ] {
                if show {
                    let id = menu
                        .item(self.tr(label))
                        .shortcut(shortcut_text(self.keymap.platform(), key))
                        .disabled(!enabled)
                        .id();
                    if enabled {
                        routes.push((id, action));
                    }
                }
            }
            menu.separator();
            let id = vsc_menu_item_for_cmd(
                menu,
                self.tr(nk::MI_COMMAND_PALETTE),
                Some(CommandId::SHOW_COMMANDS),
                &self.keymap,
                ctx,
                true,
            );
            routes.push((id, EditorContextAction::CommandPalette));
            for (id, cmd) in append_ext_menu_section(menu, Some(&self.extensions), MenuLocation::EditorContext, ctx) {
                routes.push((id, EditorContextAction::ExtensionCommand(cmd)));
            }
        });
        pick_route(chosen, routes)
    }

    fn copy_diff_line(&mut self, ui: &mut Ui<'_>, diff_id: u64, right: bool, line: u32) {
        let Some(diff) = self.diff_tabs.get(&diff_id) else {
            return;
        };
        let rope = if right {
            diff.right_rope_override.as_ref().or_else(|| self.active_buffer_entry().map(|e| e.buffer.rope()))
        } else {
            Some(&diff.left_rope)
        };
        let Some(line) = rope.and_then(|r| r.get_line(line as usize)) else {
            return;
        };
        let mut text = line.to_string();
        text.truncate(text.trim_end_matches(['\r', '\n']).len());
        text.push('\n');
        ui.copy_text(&text);
        self.copied_parts = vec![text.clone()];
        self.clipboard_mirror = Some(text);
    }
}
