//! Session actions shared by the terminal tab list, header and canvas.
use crate::WorkbenchApp;
use crate::notifications::{NotificationProgress, NotificationSeverity, NotificationSource};
use cpui::{Key, Ui};

impl WorkbenchApp {
    pub(crate) fn terminal_notice(&mut self, message: &str) {
        self.notifications.push(
            NotificationSeverity::Info,
            message.to_owned(),
            NotificationSource::System("Terminal".into()),
            NotificationProgress::None,
            vec![],
            vec![],
            false,
            None,
        );
    }

    pub(crate) fn terminal_width_notice(&mut self) {
        self.terminal_notice("The terminal grid fits its pane. Horizontal scrolling is unavailable. Maximize the panel for more columns.");
    }

    pub(crate) fn copy_terminal_selection(&mut self, ui: &mut Ui<'_>, html: bool) {
        let Some(sel) = self.terminal_selection.filter(|s| s.is_non_empty()) else {
            self.terminal_notice("Select text in the terminal before copying.");
            return;
        };
        let Some(session) = self.terminals.get(self.active_terminal_idx) else {
            return;
        };
        let (start, end) = sel.normalized();
        let mut text = session.selection_text(start, end);
        if html {
            text = as_html(&text);
        }
        ui.copy_text(&text);
        self.clipboard_mirror = Some(text);
    }

    pub(crate) fn terminal_rename_active(&self) -> bool {
        use crate::view_containers::{ViewContainerId, ViewSlot};
        if self.terminal_split.rename.is_none() {
            return false;
        }
        let slot = self.view_containers.slot_of(&ViewContainerId::Terminal);
        let visible = match slot {
            ViewSlot::PrimarySideBar => self.side_bar_visible,
            ViewSlot::SecondarySideBar => self.auxiliary_bar_visible,
            ViewSlot::Panel => self.panel_visible,
        };
        visible && self.view_containers.active_view(slot) == Some(&ViewContainerId::Terminal)
    }

    pub(crate) fn begin_terminal_rename(&mut self, index: usize) {
        if let Some(session) = self.terminals.get(index) {
            self.terminal_split.rename =
                Some((session.id, session.process_title().to_owned(), true));
            self.terminal_focused = false;
            self.focus_terminal_pending = false;
        }
    }

    pub(crate) fn render_terminal_rename(&mut self, ui: &mut Ui<'_>) {
        let Some((id, value, autofocus)) = self.terminal_split.rename.as_mut() else {
            return;
        };
        let Some(session) = self.terminals.iter_mut().find(|s| s.id == *id) else {
            self.terminal_split.rename = None;
            return;
        };
        let initial = std::mem::take(autofocus);
        let input =
            crate::vsc_ui::VscTextInput::show_sized(ui, value, "Terminal name", 0.0, 22.0, initial);
        if input.response.focused() && ui.take_key(Key::Enter) {
            let name = value.trim();
            if name.is_empty() || name.contains(char::is_control) {
                self.terminal_notice("Enter a non-empty, single-line terminal name.");
                return;
            }
            session.set_process_title(name);
        } else if initial || (input.response.focused() && !ui.take_key(Key::Escape)) {
            return;
        }
        self.terminal_split.rename = None;
        ui.request_repaint();
    }
}

fn as_html(text: &str) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!("<pre>{escaped}</pre>")
}

#[test]
fn terminal_html_preserves_spacing_without_interpreting_output_as_markup() {
    assert_eq!(
        as_html("a & b\n  </pre>"),
        "<pre>a &amp; b\n  &lt;/pre&gt;</pre>"
    );
}
