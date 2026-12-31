//! editorGroupWatermark.ts and editorgroupview.css:100–229, workspace shortcuts.
use super::{CommandId, GroupEvents, GroupRenderCtx, Style, Ui, to_cpui_color};
use crate::tooltip::DisplayChord;
use crate::vsc_ui::{VscKeybindingLabel, VscPalette};
use rscode_workspace::nls::NlsKey;

pub(super) fn render(
    ui: &mut Ui<'_>,
    group: u64,
    ctx: &GroupRenderCtx<'_>,
    events: &mut GroupEvents,
) {
    let pal = VscPalette::current();
    let fg = to_cpui_color(ctx.theme.colors.foreground);
    ui.container(Style::column().fill().px(24).center().overflow_hidden())
        .children(|ui| {
            ui.container(Style::column().w_fill().max_w(320).gap(24).items_center())
                .children(|ui| {
                    ui.container(Style::row().size(256, 256).center())
                        .children(|ui| {
                            ui.text("rscode")
                                .font_semibold()
                                .text_size(24)
                                .text_color(pal.muted_fg);
                        });
                    if !ctx.show_tips {
                        return;
                    }
                    // Keep the upstream declaration order for stable tips across frames.
                    let entries = [
                        (
                            CommandId::SHOW_COMMANDS,
                            "list-selection",
                            "watermark.showCommands",
                            "Show All Commands",
                        ),
                        (
                            CommandId::QUICK_OPEN,
                            "go-to-file",
                            "watermark.quickAccess",
                            "Go to File",
                        ),
                        (
                            CommandId::VIEW_SEARCH,
                            "search",
                            "watermark.findInFiles",
                            "Find in Files",
                        ),
                        (
                            CommandId::DEBUG_START_CONTINUE,
                            "run",
                            "watermark.startDebugging",
                            "Start Debugging",
                        ),
                        (
                            CommandId::TOGGLE_TERMINAL,
                            "terminal",
                            "watermark.toggleTerminal",
                            "Toggle Terminal",
                        ),
                        (
                            CommandId::OPEN_SETTINGS,
                            "settings",
                            "watermark.openSettings",
                            "Open Settings",
                        ),
                    ];
                    ui.column().w_fill().children(|ui| {
                        let shortcuts =
                            entries.into_iter().filter_map(|(cmd, icon, key, label)| {
                                if cmd == CommandId::DEBUG_START_CONTINUE
                                    && !ctx.when_ctx.contains(rscode_workspace::WhenContext::FROZEN_VIEWS_ENABLED)
                                {
                                    return None;
                                }
                                let chord = ctx.keymap.chord_for(cmd, ctx.when_ctx)?;
                                let title = NlsKey::new(
                                    "vs/workbench/browser/parts/editor/editorGroupWatermark",
                                    key,
                                    label,
                                );
                                Some((
                                    cmd,
                                    icon,
                                    title,
                                    DisplayChord::new(chord, ctx.keymap.platform()),
                                ))
                            });
                        for (cmd, icon, title, chord) in shortcuts.take(3) {
                            let (_, response) = ui
                                .container(
                                    Style::row()
                                        .w_fill()
                                        .h(28)
                                        .px(8)
                                        .gap(8)
                                        .rounded(4)
                                        .items_center(),
                                )
                                .hover(|s| s.bg(pal.toolbar_hover_bg))
                                .children_with_response(|ui| {
                                    crate::render_codicon(
                                        ui,
                                        ctx.icons,
                                        ctx.font_kinds,
                                        icon,
                                        "",
                                        16.0,
                                        pal.description_fg,
                                    );
                                    ui.text(ctx.nls.lookup_plain(title))
                                        .text_size(13)
                                        .text_color(fg)
                                        .w_fill()
                                        .truncate();
                                    VscKeybindingLabel::show_formatted(ui, chord);
                                });
                            if response.hovered() {
                                ui.set_cursor(cpui::CursorIcon::Pointer);
                            }
                            if response.clicked() {
                                events.more_menu_command = Some((group, cmd));
                            }
                        }
                    });
                });
        });
}
