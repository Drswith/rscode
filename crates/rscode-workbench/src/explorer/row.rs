//! Shared workbench list hit routing. cpui's children_with_response() captures
//! clicks even on purely decorative slots. VS Code listView.ts delegates those
//! to the list row, while actionbar.ts consumes events on its own buttons.
use crate::menus::{MenuId, MenuWhenEnv, builders::contributions::append_entries};
use crate::vsc_ui::floating_menu::{is_context_menu_open, vsc_context_menu};
use cpui::{Response, Ui};

#[derive(Default)]
pub(crate) struct RowInteraction {
    delegate: Option<Response>,
    on_action: bool,
    overflow: bool,
}

impl RowInteraction {
    pub(crate) fn with_overflow() -> Self {
        Self { overflow: true, ..Self::default() }
    }

    // scm.css:372-389 and searchview.css show inline actions only on the
    // focused or hovered row. Remember the container, not the last child.
    pub(crate) fn reveal(ui: &mut Ui<'_>, key: u64, focused: bool) -> bool {
        focused || ui.local_mut(("row-actions", key), || false, |v| *v)
    }

    pub(crate) fn track(&self, ui: &mut Ui<'_>, key: u64, row: &Response) {
        let show = self.revealed(row);
        if ui.local_mut(
            ("row-actions", key),
            || false,
            |v| std::mem::replace(v, show),
        ) != show
        {
            ui.request_repaint();
        }
    }

    pub(crate) fn revealed(&self, row: &Response) -> bool {
        row.hovered() || self.on_action || is_context_menu_open(self.target(*row).id())
    }

    /// cpui bubbles hover to the ancestor even when its inline action owns the pointer.
    pub(crate) fn row_hovered(&self, row: &Response) -> bool {
        row.hovered() && !self.on_action
    }

    // The tree twistie shares row clicks but sits outside the resource label.
    pub(super) fn twistie(&mut self, r: Response) -> cpui::Rect {
        self.on_action |= r.hovered();
        self.decoration(r)
    }

    pub(super) fn resource_hover(&self, ui: &mut Ui<'_>, row: &Response, path: impl std::fmt::Display) {
        if !self.on_action {
            crate::vsc_ui::VscHoverTooltip::show_explorer_row(ui, row, path);
        }
    }

    /// A layout probe for an icon or twistie is not a separate action. Keep its
    /// menu owner alive even as the mouse crosses from that slot to the menu.
    pub(crate) fn decoration(&mut self, r: Response) -> cpui::Rect {
        if r.clicked()
            || r.double_clicked()
            || r.secondary_clicked()
            || is_context_menu_open(r.id())
        {
            self.delegate = Some(r);
        }
        crate::vsc_ui::hit::pixel_bounds(r.rect())
    }

    pub(crate) fn target(&self, row: Response) -> Response {
        self.delegate.unwrap_or(row)
    }

    /// actionbar.css reserves a 16px codicon plus 2px padding on each side.
    /// Drive the hit boxes and toolbar context menu from the same ordered actions.
    pub(crate) fn toolbar<const N: usize>(
        &mut self,
        ui: &mut Ui<'_>,
        group: &'static str,
        actions: [(&'static str, &'static str, &'static str, &'static str); N],
        icons: &rscode_theme::VsCodeIconTheme,
        fonts: crate::WorkbenchFontKinds,
        color: cpui::Color,
    ) -> Option<&'static str> {
        let mut bar = crate::vsc_ui::action::Toolbar::new(ui, group, actions.map(|a| a.0))
            .with_titles(actions.map(|a| a.1));
        if self.overflow {
            bar = bar.with_overflow();
        }
        let mut clicked = None;
        let mut hidden = false;
        for (i, (command, title, icon, fallback)) in actions.into_iter().enumerate() {
            if !bar.visible(i) {
                hidden = true;
                continue;
            }
            let button = action_button(ui, icons, fonts, color, icon, fallback);
            self.action(ui, &button, title);
            if bar.attach(ui, &button, i) {
                clicked = Some(command);
            }
        }
        if hidden && self.overflow {
            return self.more(ui, &bar, icons, fonts, color).or(clicked);
        }
        clicked
    }

    pub(crate) fn more<const N: usize>(
        &mut self,
        ui: &mut Ui<'_>,
        bar: &crate::vsc_ui::action::Toolbar<N>,
        icons: &rscode_theme::VsCodeIconTheme,
        fonts: crate::WorkbenchFontKinds,
        color: cpui::Color,
    ) -> Option<&'static str> {
        let more = action_button(ui, icons, fonts, color, "ellipsis", "⋯");
        self.action(ui, &more, "More Actions...");
        let chosen = bar.hidden_menu(ui, &more);
        // Moving onto a dropdown leaves the row. Keep its trigger mounted until dismissal.
        self.on_action |= crate::vsc_ui::floating_menu::is_dropdown_open(&more);
        chosen
    }

    /// Inline controls without their own context menu retain the row's secondary action.
    pub(crate) fn inline(&mut self, ui: &mut Ui<'_>, r: &Response, tip: &str) {
        if r.secondary_clicked() || is_context_menu_open(r.id()) {
            self.delegate = Some(*r);
        }
        self.action(ui, r, tip);
    }

    pub(crate) fn action(&mut self, ui: &mut Ui<'_>, r: &Response, tip: &str) {
        self.on_action |= r.hovered() || is_context_menu_open(r.id());
        crate::vsc_ui::action::bind(ui, r, "", tip);
    }
}

fn action_button(
    ui: &mut Ui<'_>,
    icons: &rscode_theme::VsCodeIconTheme,
    fonts: crate::WorkbenchFontKinds,
    color: cpui::Color,
    icon: &str,
    fallback: &str,
) -> Response {
    let (_, button) = ui
        .container(cpui::Style::row().size(20, 20).rounded(3).center())
        .hover(|s| s.bg(crate::vsc_ui::VscPalette::current().toolbar_hover_bg))
        .children_with_response(|ui| {
            crate::render_codicon(ui, icons, fonts, icon, fallback, 16., color);
        });
    if button.hovered() {
        ui.set_cursor(cpui::CursorIcon::Pointer);
    }
    button
}

/// Only expose commands wired for this row. Labels and ordering come from the
/// pinned workbench registry, including context-specific command contributions.
pub(crate) fn row_menu(
    ui: &mut Ui<'_>,
    r: &Response,
    menu: MenuId,
    applicable: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    let view = match menu {
        MenuId::DebugWatchContext => "workbench.debug.watchesView",
        MenuId::DebugBreakpointsContext => "workbench.debug.breakPointsView",
        MenuId::ScmHistoryItemChangeContext => "workbench.scm.history",
        _ => return None,
    };
    row_menu_with_env(
        ui,
        r,
        menu,
        MenuWhenEnv::for_context_menu().with_view(view),
        None,
        applicable,
    )
}

pub(crate) fn row_menu_with_env(
    ui: &mut Ui<'_>,
    r: &Response,
    menu: MenuId,
    env: MenuWhenEnv,
    keymap: Option<&rscode_workspace::KeychordMachine>,
    applicable: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    let mut routes = Vec::new();
    let selected = vsc_context_menu(ui, r, |builder| {
        append_entries(
            builder,
            menu,
            &env,
            &[],
            keymap,
            |id| applicable(id).then_some((id, true)),
            &mut routes,
        );
    })?;
    routes
        .into_iter()
        .find_map(|(item, id)| (selected == item).then_some(id))
}

/// ListView uses a single row height for its scroll extent, row positions and hit regions.
pub(crate) use crate::vsc_ui::EXPLORER_TREE_ROW_HEIGHT as ROW_HEIGHT;

/// Keep clipped runs in the layout as two spacers. The response and the pointer
/// both describe cpui's last completed layout. Overscan one row at either edge.
#[derive(Clone, Copy, Default)]
pub(crate) struct RowViewport {
    offset: f32,
    height: f32,
}

impl RowViewport {
    pub(crate) fn new(offset: f32, height: f32) -> Self {
        Self { offset, height }
    }

    pub(crate) fn scroll(
        ui: &mut Ui<'_>,
        key: &'static str,
        render: impl FnOnce(&mut Ui<'_>, Self),
    ) {
        let initial = Self::new(0., ui.window_size().1);
        let viewport = ui.local(key, || initial);
        let (_, scroll) = crate::vsc_ui::VscScrollArea::new()
            .fill()
            .children_with_response(ui, |ui| render(ui, viewport));
        let offset = ui.scroll_offset(&scroll);
        let height = scroll.rect().h;
        if viewport.offset != offset || viewport.height != height {
            ui.local_mut(key, Self::default, |v| *v = Self::new(offset, height));
            ui.request_repaint();
        }
    }

    pub(crate) fn rows(
        self,
        ui: &mut Ui<'_>,
        top: f32,
        height: f32,
        count: usize,
        render: impl FnOnce(&mut Ui<'_>, std::ops::Range<usize>),
    ) {
        let range = self.range(top, height, count);
        if range.start > 0 {
            ui.container(cpui::Style::row().h(range.start as f32 * height));
        }
        let rest = count - range.end;
        render(ui, range);
        if rest > 0 {
            ui.container(cpui::Style::row().h(rest as f32 * height));
        }
    }

    pub(crate) fn range(self, top: f32, height: f32, count: usize) -> std::ops::Range<usize> {
        if self.height <= 0. {
            return 0..count;
        }
        let start = ((self.offset - top) / height).floor() as usize;
        if top >= self.offset + self.height + height {
            return 0..0;
        }
        let end = ((self.offset + self.height - top) / height).ceil() as usize;
        start.saturating_sub(1).min(count)..end.saturating_add(1).min(count)
    }
}

#[test]
fn clipped_runs_preserve_rows_at_fractional_edges_and_after_shrink() {
    let v = RowViewport::new(3. * ROW_HEIGHT + 0.5, 2. * ROW_HEIGHT);
    assert_eq!(v.range(0., ROW_HEIGHT, 5000), 2..7);
    assert_eq!(v.range(0.5, ROW_HEIGHT, 5000), 2..6);
    assert_eq!(v.range(0., ROW_HEIGHT, 2), 2..2);
    assert_eq!(v.range(0., ROW_HEIGHT, 0), 0..0);
}
