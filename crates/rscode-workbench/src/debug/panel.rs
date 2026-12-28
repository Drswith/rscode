//! Pure-CPU `ActivityView::Debug` (Run & Debug) sidebar panel and floating session toolbar
//! (`M8-AC3`, `ADR-0009` Decision D / `DRS-350`).
//!
//! Aligned with upstream `Code - OSS 1.151.1`:
//! - `src/vs/workbench/contrib/debug/browser/debugViewlet.ts`
//! - `src/vs/workbench/contrib/debug/browser/welcomeView.ts`

use crate::explorer::row::ROW_HEIGHT;
use std::path::PathBuf;

use cpui::{Color, CursorIcon, Key, Style, Ui};
use rscode_dap::DapVariable;
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};

use crate::debug::DebugState;
use crate::explorer::row::{RowInteraction, row_menu};
use crate::menus::MenuId;
use crate::{WorkbenchFontKinds, render_codicon, to_cpui_color};

/// Action emitted by the Run & Debug sidebar view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugSidebarAction {
    /// No user action this frame.
    None,
    /// Cycle to the next parsed `.vscode/launch.json` configuration.
    SelectNextConfig,
    /// Reload `.vscode/launch.json` from disk.
    ReloadConfigs,
    /// Create and open `.vscode/launch.json` from the Run & Debug welcome view.
    CreateLaunchJson,
    /// Start debugging or continue execution (`F5`).
    StartOrContinue,
    /// Step over (`F10`).
    StepOver,
    /// Step into (`F11`).
    StepInto,
    /// Step out (`Shift+F11`).
    StepOut,
    /// Stop active debug session (`Shift+F5`).
    Stop,
    /// Toggle a collapsible sidebar section (`"watch"`, `"variables"`, `"callstack"`, `"breakpoints"`).
    ToggleSection(&'static str),
    /// Add a new watch expression.
    AddWatch(String),
    /// Remove watch expression at index.
    RemoveWatch(usize),
    /// Toggle expansion of a scope or variable reference.
    ToggleVarExpand(i64),
    /// Select a call stack frame and jump to its source location.
    JumpToFrame(usize),
    /// Jump to a breakpoint's source location.
    JumpToBreakpoint {
        /// Workspace-relative or absolute source path.
        path: PathBuf,
        /// 1-based line number.
        line_1: u32,
    },
    /// Remove a breakpoint entry.
    RemoveBreakpoint {
        /// Workspace-relative or absolute source path.
        path: PathBuf,
        /// 1-based line number.
        line_1: u32,
    },
}

/// Renders the Run & Debug sidebar panel and returns any user-triggered action.
pub fn render_debug_sidebar(
    state: &mut DebugState,
    ui: &mut Ui<'_>,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    nls: &rscode_workspace::nls::NlsCatalog,
) -> DebugSidebarAction {
    let fg = to_cpui_color(theme.colors.side_bar_fg);
    let muted = to_cpui_color(theme.colors.tab_inactive_fg);
    let border = to_cpui_color(theme.colors.side_bar_border);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let active_bg = to_cpui_color(theme.colors.list_active_selection_bg);
    let pal_dbg = crate::vsc_ui::VscPalette::current();
    let accent = if pal_dbg.modern_ui {
        if pal_dbg.is_dark {
            Color::hex(0x48A0C7)
        } else {
            Color::hex(0x0069CC)
        }
    } else if pal_dbg.is_dark {
        // `dark_modern.json` `textLink.foreground` (`#4DAAFC`).
        Color::hex(0x4DAAFC)
    } else {
        to_cpui_color(theme.colors.tab_active_border_top)
    };
    let stop_fg = to_cpui_color(theme.colors.editor_error_fg);

    let is_active = state.is_session_active();
    let show_welcome = state.launch_configs.is_empty() && !is_active;

    let mut action = DebugSidebarAction::None;

            if show_welcome {
        ui.container(Style::column().fill().justify_between().overflow_hidden())
            .children(|ui| {
                ui.container(
                    Style::column()
                        .w_fill()
                        .px(if pal_dbg.modern_ui { 21 } else { 20 })
                        .pt(if pal_dbg.modern_ui { 14 } else { 13 })
                        .gap(14),
                )
                    .children(|ui| {
                        // `views.css:92-115`: full-width primary welcome button (`max-width: 300px`, no border).
                        let pal = crate::vsc_ui::VscPalette::current();
                        let btn_border = if !pal.modern_ui && pal.is_dark {
                            // `rgba(255,255,255,0.10)` composited over `#0078D4` (`dark_modern.json` `button.border`).
                            cpui::Color::hex(0x1A86D8)
                        } else {
                            cpui::Color::hex(0x000000).alpha(0.0)
                        };
                        let btn_border_w = if !pal.modern_ui && pal.is_dark { 1.0 } else { 0.0 };
                        let (_, run_r) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(26)
                                    .rounded(crate::vsc_ui::CORNER_RADIUS_SMALL)
                                    .bg(pal.btn_bg)
                                    .border(btn_border_w, btn_border)
                                    .center(),
                            )
                            .hover(|s| s.bg(pal.btn_hover_bg))
                            .children_with_response(|ui| {
                                ui.text("Run and Debug")
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(pal.btn_fg);
                            });
                        crate::vsc_ui::action::bind(ui, &run_r, "workbench.action.debug.start", "Run and Debug");
                        if run_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if crate::vsc_ui::VscButton::clicked_inside(ui, &run_r, true) {
                            action = DebugSidebarAction::StartOrContinue;
                        }
                        ui.column().w_fill().gap(2).children(|ui| {
                            ui.row().w_fill().gap(0.0).items_center().children(|ui| {
                                ui.text("To customize Run and Debug")
                                    .text_size(13)
                                    .text_color(fg);
                                let (_, link_top) = ui
                                    .container(Style::row().items_center())
                                    .children_with_response(|ui| {
                                        ui.text("create a")
                                            .text_size(13)
                                            .text_color(accent);
                                    });
                                crate::vsc_ui::action::bind(ui, &link_top, "workbench.action.debug.configure", "Create a launch.json file");
                                if link_top.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if link_top.clicked() {
                                    action = DebugSidebarAction::CreateLaunchJson;
                                }
                            });
                            ui.row().w_fill().items_center().children(|ui| {
                                let (_, link_r) = ui
                                    .container(Style::row().items_center())
                                    .children_with_response(|ui| {
                                        ui.text("launch.json file")
                                            .text_size(12.6)
                                            .text_color(accent);
                                    });
                                crate::vsc_ui::action::bind(ui, &link_r, "workbench.action.debug.configure", "Create a launch.json file");
                                if link_r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if link_r.clicked() {
                                    action = DebugSidebarAction::CreateLaunchJson;
                                }
                                ui.container(
                                    Style::row()
                                        .absolute()
                                        .left(90.77)
                                        .top(0.2)
                                        .items_center(),
                                )
                                .children(|ui| {
                                    ui.text(".")
                                        .text_size(13)
                                        .text_color(fg);
                                });
                            });
                        });
                        // `debugViewlet.ts` / `welcomeView.ts` (`08_04` golden):
                        // Secondary welcome actions for JS Debug Terminal & Debug URL.
                        let (_, js_btn) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(26)
                                    .rounded(crate::vsc_ui::CORNER_RADIUS_SMALL)
                                    .bg(pal.btn_bg)
                                    .border(btn_border_w, btn_border)
                                    .center(),
                            )
                            .hover(|s| s.bg(pal.btn_hover_bg))
                            .children_with_response(|ui| {
                                ui.text("JavaScript Debug Terminal")
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(pal.btn_fg);
                            });
                        if js_btn.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if crate::vsc_ui::VscButton::clicked_inside(ui, &js_btn, true) {
                            action = DebugSidebarAction::CreateLaunchJson;
                        }
                        ui.column().w_fill().gap(12.4).children(|ui| {
                            // `views.css`: `13px * 1.4 = 18.2px` line height (`y = 174.41, 192.61, 210.81`).
                            ui.column().w_fill().gap(0.0).children(|ui| {
                                for line in [
                                    "You can use the JavaScript Debug",
                                    "Terminal to debug Node.js processes run",
                                    "on the command line.",
                                ] {
                                    ui.container(Style::row().w_fill().h(18.2).items_center())
                                        .children(|ui| {
                                            ui.text(line).text_size(13).text_color(fg);
                                        });
                                }
                            });
                            let (_, url_btn) = ui
                            .container(
                                Style::row()
                                    .w_fill()
                                    .h(26)
                                    .rounded(crate::vsc_ui::CORNER_RADIUS_SMALL)
                                    .bg(pal.btn_bg)
                                    .border(btn_border_w, btn_border)
                                    .center(),
                            )
                            .hover(|s| s.bg(pal.btn_hover_bg))
                            .children_with_response(|ui| {
                                ui.text("Debug URL")
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(pal.btn_fg);
                            });
                        if url_btn.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if crate::vsc_ui::VscButton::clicked_inside(ui, &url_btn, true) {
                            action = DebugSidebarAction::CreateLaunchJson;
                        }
                        });
                        if let Some(err) = state.last_error.as_deref() {
                            ui.text(err).text_size(11).w_fill().text_color(stop_fg);
                        }
                    });

                // Bottom Breakpoints accordion kept accessible in welcome state (`welcomeView.ts`).
                ui.container(Style::column().w_fill().px(4).py(2))
                    .children(|ui| {
                        ui.container(Style::row().w_fill().h(1).bg(border))
                            .children(|_| {});
                        let bp_title = if nls.is_empty() {
                            "BREAKPOINTS"
                        } else {
                            nls.lookup_plain(crate::nls::keys::DEBUG_BREAKPOINTS)
                        };
                        if section_header(
                            ui,
                            bp_title,
                            state.breakpoints_open,
                            icons,
                            font_kinds,
                            fg,
                            muted,
                            hover_bg,
                        ) {
                            action = DebugSidebarAction::ToggleSection("breakpoints");
                        }
                        if state.breakpoints_open {
                            if state.breakpoint_rows.is_empty() {
                                ui.text("Click line gutter or press F9.")
                                    .text_size(11)
                                    .mx(8)
                                    .mb(6)
                                    .text_color(muted);
                            } else {
                                let selected = render_breakpoint_rows(
                                    ui, state, icons, font_kinds, fg, muted, stop_fg, hover_bg,
                                );
                                if selected != DebugSidebarAction::None {
                                    action = selected;
                                }
                            }
                        }
                    });
            });
        return action;
    }

    ui.container(Style::column().fill().px(8).gap(6).overflow_hidden())
        .children(|ui| {
            // Launch config selector and launch.json button (NO permanent fake sidebar debug toolbar!).
            ui.container(Style::row().w_fill().h(26).gap(4).items_center())
                .children(|ui| {
                    let play_fg = to_cpui_color(if theme.is_dark {
                        Rgba8::rgb(0x89D185)
                    } else {
                        Rgba8::rgb(0x388A34)
                    });
                    if icon_btn(ui, icons, font_kinds, "debug-start", "▶", play_fg, hover_bg) {
                        action = DebugSidebarAction::StartOrContinue;
                    }

                    let config_label = state
                        .selected_config()
                        .map_or("Select launch config", |c| c.name.as_str());
                    let (_, sel_resp) = ui
                        .container(
                            Style::row()
                                .fill()
                                .h(24)
                                .px(6)
                                .rounded(3)
                                .border(1, border)
                                .items_center()
                                .justify_between()
                                .overflow_hidden(),
                        )
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            ui.text(config_label)
                                .text_size(11)
                                .truncate()
                                .w_fill()
                                .text_color(fg);
                            render_codicon(
                                ui,
                                icons,
                                font_kinds,
                                "chevron-down",
                                "▾",
                                12.0,
                                muted,
                            );
                        });
                    crate::vsc_ui::action::bind(ui, &sel_resp, "", "Select and Start Debugging");
                    if sel_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if sel_resp.clicked() {
                        action = DebugSidebarAction::SelectNextConfig;
                    }

                    if icon_btn(ui, icons, font_kinds, "gear", "⚙", muted, hover_bg) {
                        action = DebugSidebarAction::CreateLaunchJson;
                    }
                });

            if let Some(err) = state.last_error.as_deref() {
                ui.text(err)
                    .text_size(11)
                    .w_fill()
                    .text_color(stop_fg);
            }

            // Scrollable collapsible sections.
            crate::vsc_ui::VscScrollArea::new().fill().children(ui, |ui| {
                ui.container(Style::column().w_fill().gap(4).pb(8))
                    .children(|ui| {
                        // VARIABLES
                        if section_header(
                            ui,
                            if nls.is_empty() { "VARIABLES" } else { nls.lookup_plain(crate::nls::keys::DEBUG_VARIABLES) },
                            state.variables_open,
                            icons,
                            font_kinds,
                            fg,
                            muted,
                            hover_bg,
                        ) {
                            action = DebugSidebarAction::ToggleSection("variables");
                        }
                        if state.variables_open {
                            if state.scopes.is_empty() {
                                ui.text("Not paused.")
                                    .text_size(11)
                                    .mx(8)
                                    .text_color(muted);
                            } else {
                                for scope in &state.scopes {
                                    let expanded = state.expanded_vars.contains(&scope.variables_ref);
                                    let chev = if expanded { "chevron-down" } else { "chevron-right" };
                                    let (_, sr) = ui
                                        .container(
                                            Style::row()
                                                .w_fill()
                                                .h(ROW_HEIGHT)
                                                .px(6)
                                                .gap(5)
                                                .items_center()
                                                .rounded(2),
                                        )
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_codicon(ui, icons, font_kinds, chev, "▸", 12.0, muted);
                                            ui.text(scope.name.as_str())
                                                .text_size(11)
                                                .font_semibold()
                                                .text_color(fg);
                                        });
                                    if sr.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if sr.clicked() && scope.variables_ref > 0 {
                                        action = DebugSidebarAction::ToggleVarExpand(scope.variables_ref);
                                    }
                                    if expanded
                                        && let Some(vars) = state.variables_by_ref.get(&scope.variables_ref)
                                    {
                                        render_var_list(
                                            ui,
                                            vars,
                                            state,
                                            1,
                                            icons,
                                            font_kinds,
                                            fg,
                                            muted,
                                            accent,
                                            hover_bg,
                                            &mut action,
                                        );
                                    }
                                }
                            }
                        }

                        // WATCH
                        if section_header(
                            ui,
                            if nls.is_empty() { "WATCH" } else { nls.lookup_plain(crate::nls::keys::DEBUG_WATCH) },
                            state.watch_open,
                            icons,
                            font_kinds,
                            fg,
                            muted,
                            hover_bg,
                        ) {
                            action = DebugSidebarAction::ToggleSection("watch");
                        }
                        if state.watch_open {
                            let w_resp = crate::vsc_ui::VscTextInput::show(
                                ui,
                                &mut state.watch_input,
                                "Add watch expression...",
                                0.0,
                                false,
                            )
                            .response;
                            state.watch_input_focused = w_resp.focused();
                            if w_resp.focused() && ui.take_key(Key::Enter) {
                                let expr = state.watch_input.trim().to_owned();
                                if !expr.is_empty() {
                                    state.watch_input.clear();
                                    action = DebugSidebarAction::AddWatch(expr);
                                }
                            }
                            for (idx, w) in state.watches.iter().enumerate() {
                                let key = 0x10000_u64 + idx as u64;
                                let reveal = RowInteraction::reveal(ui, key, false);
                                let mut hit = RowInteraction::default();
                                let (_, row) = ui.key((key, &w.expression), |ui| {
                                    ui.container(
                                        Style::row()
                                            .w_fill()
                                            .h(ROW_HEIGHT)
                                            .px(6)
                                            .gap(5)
                                            .items_center()
                                            .justify_between()
                                            .overflow_hidden(),
                                    )
                                    .hover(|s| s.bg(hover_bg))
                                    .children_with_response(|ui| {
                                        ui.text(w.display_line.as_str())
                                            .mono()
                                            .text_size(11)
                                            .truncate()
                                            .w_fill()
                                            .text_color(fg);
                                        if reveal && remove_action(ui, icons, font_kinds, muted, &mut hit, true) {
                                            action = DebugSidebarAction::RemoveWatch(idx);
                                        }
                                    })
                                });
                                hit.track(ui, key, &row);
                                if hit.row_hovered(&row) {
                                    crate::vsc_ui::action::bind(ui, &row, "", &w.display_line);
                                }
                                match row_menu(ui, &row, MenuId::DebugWatchContext, |cmd| matches!(cmd,
                                    "debug.copyWatchExpression" | "workbench.debug.viewlet.action.copyAllWatchExpressions")) {
                                    Some("debug.copyWatchExpression") => ui.copy_text(&w.expression),
                                    Some(_) => {
                                        let lines: Vec<_> = state.watches.iter().map(|item| item.display_line.as_str()).collect();
                                        ui.copy_text(lines.join("\n"));
                                    }
                                    None => {}
                                }
                            }
                        } else {
                            state.watch_input_focused = false;
                        }

                        // CALL STACK
                        if section_header(
                            ui,
                            if nls.is_empty() { "CALL STACK" } else { nls.lookup_plain(crate::nls::keys::DEBUG_CALL_STACK) },
                            state.callstack_open,
                            icons,
                            font_kinds,
                            fg,
                            muted,
                            hover_bg,
                        ) {
                            action = DebugSidebarAction::ToggleSection("callstack");
                        }
                        if state.callstack_open {
                            if state.call_stack.is_empty() {
                                ui.text("No call stack frames.")
                                    .text_size(11)
                                    .mx(8)
                                    .text_color(muted);
                            } else {
                                for (idx, frame) in state.call_stack.iter().enumerate() {
                                    let is_top = idx == state.selected_frame_idx;
                                    let loc = state
                                        .call_stack_labels
                                        .get(idx)
                                        .map_or("", String::as_str);
                                    let (_, fr) = ui.key(0x20000_u64 + idx as u64, |ui| {
                                        ui.container(
                                            Style::row()
                                                .w_fill()
                                                .h(ROW_HEIGHT)
                                                .px(8)
                                                .gap(6)
                                                .rounded(2)
                                                .bg(if is_top {
                                                    active_bg
                                                } else {
                                                    Color::hex(0x000000).alpha(0.0)
                                                })
                                                .items_center()
                                                .justify_between()
                                                .overflow_hidden(),
                                        )
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            ui.text(frame.name.as_str())
                                                .text_size(11)
                                                .text_color(fg);
                                            ui.text(loc)
                                                .text_size(10)
                                                .truncate()
                                                .text_color(muted);
                                        })
                                    });
                                    crate::vsc_ui::action::bind(ui, &fr, "", loc);
                                    if fr.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if fr.clicked() {
                                        action = DebugSidebarAction::JumpToFrame(idx);
                                    }
                                }
                            }
                        }

                        // BREAKPOINTS
                        if section_header(
                            ui,
                            if nls.is_empty() { "BREAKPOINTS" } else { nls.lookup_plain(crate::nls::keys::DEBUG_BREAKPOINTS) },
                            state.breakpoints_open,
                            icons,
                            font_kinds,
                            fg,
                            muted,
                            hover_bg,
                        ) {
                            action = DebugSidebarAction::ToggleSection("breakpoints");
                        }
                        if state.breakpoints_open {
                            if state.breakpoint_rows.is_empty() {
                                ui.text("Click line gutter or press F9.")
                                    .text_size(11)
                                    .mx(8)
                                    .text_color(muted);
                            } else {
                                let selected = render_breakpoint_rows(
                                    ui, state, icons, font_kinds, fg, muted, stop_fg, hover_bg,
                                );
                                if selected != DebugSidebarAction::None {
                                    action = selected;
                                }
                            }
                        }
                    });
            });
        });

    action
}

#[allow(clippy::too_many_arguments)]
fn render_breakpoint_rows(
    ui: &mut Ui<'_>,
    state: &DebugState,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: Color,
    muted: Color,
    stop_fg: Color,
    hover_bg: Color,
) -> DebugSidebarAction {
    let mut action = DebugSidebarAction::None;
    for (idx, bp) in state.breakpoint_rows.iter().enumerate() {
        let key = 0x30000_u64 + idx as u64;
        let mut hit = RowInteraction::default();
        let reveal = RowInteraction::reveal(ui, key, false);
        let (_, br) = ui.key((&bp.path, bp.line_1), |ui| {
            ui.container(
                Style::row()
                    .w_fill()
                    .h(ROW_HEIGHT)
                    .px(6)
                    .gap(5)
                    .items_center()
                    .justify_between()
                    .overflow_hidden(),
            )
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                ui.row()
                    .fill()
                    .gap(6)
                    .items_center()
                    .overflow_hidden()
                    .children(|ui| {
                        ui.container(Style::row().size(8, 8).rounded(4).bg(stop_fg))
                            .children(|_| {});
                        ui.text(bp.label.as_str())
                            .text_size(11)
                            .truncate()
                            .w_fill()
                            .text_color(fg);
                    });
                if reveal && remove_action(ui, icons, font_kinds, muted, &mut hit, false) {
                    action = DebugSidebarAction::RemoveBreakpoint {
                        path: bp.path.clone(),
                        line_1: bp.line_1,
                    };
                }
            })
        });
        hit.track(ui, key, &br);
        if hit.row_hovered(&br) {
            crate::vsc_ui::action::bind(ui, &br, "", &bp.label);
        }
        if row_menu(ui, &br, MenuId::DebugBreakpointsContext, |cmd| {
            cmd == "workbench.debug.viewlet.action.removeBreakpoint"
        })
        .is_some()
        {
            action = DebugSidebarAction::RemoveBreakpoint {
                path: bp.path.clone(),
                line_1: bp.line_1,
            };
        }
        if br.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if br.clicked() && action == DebugSidebarAction::None {
            action = DebugSidebarAction::JumpToBreakpoint {
                path: bp.path.clone(),
                line_1: bp.line_1,
            };
        }
    }
    action
}

#[allow(clippy::too_many_arguments)]
fn render_var_list(
    ui: &mut Ui<'_>,
    vars: &[DapVariable],
    state: &DebugState,
    depth: usize,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: Color,
    muted: Color,
    accent: Color,
    hover_bg: Color,
    action: &mut DebugSidebarAction,
) {
    if depth > 4 {
        return;
    }
    let indent = 8.0 + (depth as f32) * 12.0;
    for var in vars {
        let expandable = var.variables_ref > 0;
        let expanded = expandable && state.expanded_vars.contains(&var.variables_ref);
        let (_, vr) = ui
            .container(
                Style::row()
                    .w_fill()
                    .h(20)
                    .pl(indent)
                    .pr(6)
                    .gap(4)
                    .items_center()
                    .overflow_hidden(),
            )
            .hover(|s| s.bg(hover_bg))
            .children_with_response(|ui| {
                if expandable {
                    let chev = if expanded { "chevron-down" } else { "chevron-right" };
                    render_codicon(ui, icons, font_kinds, chev, "▸", 11.0, muted);
                }
                ui.text(var.name.as_str()).mono().text_size(11).text_color(accent);
                ui.text(":").mono().text_size(11).text_color(muted);
                ui.text(var.value.as_str())
                    .mono()
                    .text_size(11)
                    .truncate()
                    .w_fill()
                    .text_color(fg);
            });
        crate::vsc_ui::action::bind(ui, &vr, "", &var.value);
        if expandable && vr.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if expandable && vr.clicked() {
            *action = DebugSidebarAction::ToggleVarExpand(var.variables_ref);
        }
        if expanded
            && let Some(children) = state.variables_by_ref.get(&var.variables_ref)
        {
            render_var_list(
                ui,
                children,
                state,
                depth + 1,
                icons,
                font_kinds,
                fg,
                muted,
                accent,
                hover_bg,
                action,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn section_header(
    ui: &mut Ui<'_>,
    title: &str,
    open: bool,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    fg: Color,
    muted: Color,
    hover_bg: Color,
) -> bool {
    let chev = if open { "chevron-down" } else { "chevron-right" };
    let (_, resp) = ui
        .container(Style::row().w_fill().h(ROW_HEIGHT).px(4).gap(4).items_center().rounded(2))
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            render_codicon(ui, icons, font_kinds, chev, "▸", 12.0, muted);
            ui.text(title).text_size(10).font_semibold().text_color(fg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

fn remove_action(
    ui: &mut Ui<'_>,
    icons: &VsCodeIconTheme,
    fonts: WorkbenchFontKinds,
    fg: Color,
    hit: &mut RowInteraction,
    watch: bool,
) -> bool {
    let (group, command, tip) = if watch {
        ("debug.watch", "debug.removeWatchExpression", "Remove Expression")
    } else {
        ("debug.breakpoints", "workbench.debug.viewlet.action.removeBreakpoint", "Remove Breakpoint")
    };
    hit.toolbar(ui, group, [(command, tip, "close", "×")], icons, fonts, fg).is_some()
}

fn icon_btn(
    ui: &mut Ui<'_>,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    name: &str,
    fallback: &str,
    fg: Color,
    hover_bg: Color,
) -> bool {
    let (_, resp) = ui
        .container(Style::row().size(20, 20).rounded(3).center())
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            render_codicon(ui, icons, font_kinds, name, fallback, 13.0, fg);
        });
    let (command, tip) = match name {
        "debug-start" => ("workbench.action.debug.start", "Start Debugging"),
        "debug-continue" => ("workbench.action.debug.continue", "Continue"),
        "debug-step-over" => ("workbench.action.debug.stepOver", "Step Over"),
        "debug-step-into" => ("workbench.action.debug.stepInto", "Step Into"),
        "debug-step-out" => ("workbench.action.debug.stepOut", "Step Out"),
        "debug-stop" => ("workbench.action.debug.stop", "Stop"),
        "gear" => ("workbench.action.debug.configure", "Open launch.json"),
        _ => ("", ""),
    };
    crate::vsc_ui::action::bind(ui, &resp, command, tip);
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    crate::vsc_ui::action::button(ui, &resp, "debug.actions", true)
}

/// Renders the floating top-center debug toolbar over the editor area **only** while a debug
/// session is active (`ADR-0009` Decision D / `src/vs/workbench/contrib/debug/browser/debugToolBar.ts`).
pub(crate) fn render_floating_debug_toolbar(
    app: &mut crate::WorkbenchApp,
    ui: &mut Ui<'_>,
    editor_w: f32,
) {
    if !app.debug.is_session_active() {
        return;
    }
    let pal = crate::vsc_ui::VscPalette::current();
    let theme = &app.active_theme;
    let icons = if app.is_dark_theme {
        &app.icon_theme_dark
    } else {
        &app.icon_theme_light
    };
    let font_kinds = app.font_kinds;
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let stop_fg = to_cpui_color(theme.colors.editor_error_fg);
    let play_fg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x89D185)
    } else {
        Rgba8::rgb(0x388A34)
    });
    let step_fg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x75BEFF)
    } else {
        Rgba8::rgb(0x005FB8)
    });
    let bar_w = 180.0_f32;
    let left = ((editor_w - bar_w) * 0.5).max(8.0);
    let mut act = DebugSidebarAction::None;

    ui.container(
        Style::row()
            .absolute()
            .left(left)
            .top(6.0)
            .w(bar_w)
            .h(30.0)
            .px(8.0)
            .gap(4.0)
            .rounded(6.0)
            .bg(pal.editor_widget_bg)
            .border(1.0, pal.editor_widget_border)
            .items_center()
            .justify_between(),
    )
    .children(|ui| {
        if icon_btn(ui, icons, font_kinds, "debug-continue", "▶", play_fg, hover_bg) {
            act = DebugSidebarAction::StartOrContinue;
        }
        if icon_btn(ui, icons, font_kinds, "debug-step-over", "↷", step_fg, hover_bg) {
            act = DebugSidebarAction::StepOver;
        }
        if icon_btn(ui, icons, font_kinds, "debug-step-into", "↓", step_fg, hover_bg) {
            act = DebugSidebarAction::StepInto;
        }
        if icon_btn(ui, icons, font_kinds, "debug-step-out", "↑", step_fg, hover_bg) {
            act = DebugSidebarAction::StepOut;
        }
        if icon_btn(ui, icons, font_kinds, "debug-stop", "■", stop_fg, hover_bg) {
            act = DebugSidebarAction::Stop;
        }
    });

    if act != DebugSidebarAction::None {
        app.apply_debug_sidebar_action(act);
    }
}
