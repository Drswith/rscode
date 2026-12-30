//! Tasks Runner UI state, `OUTPUT` panel rendering, and Problem Matcher -> `PROBLEMS` bridge (`M6-AC4`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::panels_shell::surfaces;
use crate::vsc_ui::action;
use cpui::{CursorIcon, Style, Ui};
use lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};
use rscode_theme::{Rgba8, ThemePackage, VsCodeIconTheme};
use rscode_workspace::{
    TaskDefinition, TaskDiagnostic, TaskDiagnosticSeverity, TaskEvent, TaskHandle, TaskStream,
    WorkspaceIndex, detect_workspace_tasks, parse_tasks_jsonc,
};

use crate::problems_panel::DiagnosticsStore;
use crate::vsc_ui::{VscTextInput, vsc_dropdown_menu};
use crate::{QuickInputMode, WorkbenchApp, WorkbenchFontKinds, render_codicon, to_cpui_color};

const MAX_OUTPUT_LINES: usize = 2000;

/// Built-in selectable channels displayed in the `OUTPUT` panel channel dropdown.
pub const DEFAULT_OUTPUT_CHANNELS: &[&str] = &["Tasks", "Workbench", "Language Server", "Git"];

/// Single streamed output line displayed in the `OUTPUT` bottom panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskOutputEntry {
    /// Stream origin (`Stdout` or `Stderr`).
    pub stream: TaskStream,
    /// Line text without trailing newline.
    pub text: String,
}

/// State managing detected tasks, active background task handle, and `OUTPUT` panel lines.
#[derive(Default)]
pub struct TasksUiState {
    /// Workspace tasks followed by tasks from the configured user profile.
    pub tasks: Vec<TaskDefinition>,
    pub(crate) picker_root: Option<PathBuf>,
    pending_tasks: Option<Receiver<(Vec<TaskDefinition>, usize)>>,
    pub(super) user_start: Option<usize>,
    pub(crate) task_generation: u64,
    /// Currently running (or most recently finished) background task handle.
    active_handle: Option<TaskHandle>,
    pub(super) reveal_on_failure: bool,
    pub(super) restore_hidden_tab: Option<crate::PanelTab>,
    pub(super) finished_success: Option<bool>,
    /// Label of the last executed task.
    pub active_label: Option<String>,
    /// Whether the active task is currently running.
    pub running: bool,
    /// Exit code summary once finished.
    pub exit_summary: Option<String>,
    /// Failure alert pending emission into the Notifications bus.
    pub pending_error_alert: Option<(String, String)>,
    /// Streamed output lines shown in `PanelTab::Output`.
    pub output_lines: Vec<TaskOutputEntry>,
    /// Active selected channel name in the `OUTPUT` panel dropdown.
    pub active_channel: String,
    /// Substring filter applied to `OUTPUT` lines.
    pub filter_text: String,
    /// Whether auto-scroll is locked in the `OUTPUT` panel.
    pub scroll_locked: bool,
    /// Diagnostics extracted by the Problem Matcher during the current task run.
    pub diagnostics: Vec<TaskDiagnostic>,
    /// Files previously populated into `DiagnosticsStore` by tasks (cleared on clean rebuild).
    reported_files: HashSet<PathBuf>,
    /// Files to clear from `DiagnosticsStore` on the next `poll_events` call.
    pending_clear_files: Vec<PathBuf>,
    /// Monotonic revision bumped whenever task output or status changes.
    pub revision: u64,
}

impl TasksUiState {
    /// Creates an empty tasks UI state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            active_channel: DEFAULT_OUTPUT_CHANNELS[0].to_owned(),
            ..Self::default()
        }
    }

    /// Returns the currently selected `OUTPUT` channel label.
    #[must_use]
    pub fn selected_channel(&self) -> &str {
        if self.active_channel.is_empty() {
            DEFAULT_OUTPUT_CHANNELS[0]
        } else {
            &self.active_channel
        }
    }

    /// Re-scans `workspace_root` for `.vscode/tasks.json`, `Cargo.toml`, `package.json`, and `Makefile`.
    pub fn refresh_tasks(&mut self, workspace_root: &Path) {
        self.reset_tasks(Some(workspace_root.to_owned()));
        self.tasks = detect_workspace_tasks(workspace_root);
    }

    fn reset_tasks(&mut self, root: Option<PathBuf>) {
        // A new receiver per request prevents late scans from replacing a newer list.
        self.pending_tasks = None;
        self.tasks.clear();
        self.user_start = None;
        self.picker_root = root;
        self.task_generation = self.task_generation.wrapping_add(1);
        self.revision = self.revision.wrapping_add(1);
    }

    /// Attaches a newly spawned task handle, clearing previous task output and diagnostics.
    pub fn attach_handle(&mut self, handle: TaskHandle) {
        self.reveal_on_failure = false;
        self.restore_hidden_tab = None;
        self.finished_success = None;
        self.active_label = Some(handle.label().to_owned());
        self.running = handle.is_running();
        self.exit_summary = None;
        self.output_lines.clear();
        self.diagnostics.clear();
        for prev in self.reported_files.drain() {
            self.pending_clear_files.push(prev);
        }
        self.active_handle = Some(handle);
        self.revision = self.revision.wrapping_add(1);
    }

    /// Clears output lines and exit status summary.
    pub fn clear_output(&mut self) {
        self.output_lines.clear();
        self.exit_summary = None;
        self.revision = self.revision.wrapping_add(1);
    }

    /// Cancels the active background task if running.
    pub fn cancel_active(&mut self) {
        if let Some(handle) = &self.active_handle {
            handle.cancel();
        }
    }

    /// Drains queued [`TaskEvent`]s into `output_lines` and forwards Problem Matcher
    /// diagnostics straight into `diagnostics_store` (`PROBLEMS` panel).
    pub fn poll_events(&mut self, workspace_root: Option<&Path>, diagnostics_store: &mut DiagnosticsStore) -> bool {
        let mut changed = false;
        if !self.pending_clear_files.is_empty() {
            for abs_path in self.pending_clear_files.drain(..) {
                diagnostics_store.set_diagnostics(abs_path, workspace_root, Vec::new());
            }
            changed = true;
        }
        let Some(handle) = &self.active_handle else {
            return changed;
        };
        let events = handle.drain_events();
        if events.is_empty() {
            let still_running = handle.is_running();
            if still_running != self.running {
                self.running = still_running;
                self.revision = self.revision.wrapping_add(1);
                return true;
            }
            return changed;
        }

        let mut new_diags = Vec::new();
        for ev in events {
            match ev {
                TaskEvent::Started {
                    task_label,
                    command_line,
                } => {
                    self.active_label = Some(task_label.clone());
                    self.running = true;
                    self.push_line(
                        TaskStream::Stdout,
                        format!("> Executing task [{task_label}]: {command_line}"),
                    );
                }
                TaskEvent::OutputLine { stream, line } => {
                    self.push_line(stream, line);
                }
                TaskEvent::Diagnostic(diag) => {
                    self.diagnostics.push(diag.clone());
                    new_diags.push(diag);
                }
                TaskEvent::Finished {
                    exit_code,
                    success,
                    error,
                } => {
                    self.running = false;
                    self.finished_success = Some(success);
                    let summary = if let Some(err) = error {
                        format!("Failed: {err}")
                    } else if success {
                        "Succeeded (exit 0)".to_owned()
                    } else {
                        format!("Exited with code {}", exit_code.unwrap_or(-1))
                    };
                    self.push_line(
                        if success {
                            TaskStream::Stdout
                        } else {
                            TaskStream::Stderr
                        },
                        format!("> Task finished: {summary}"),
                    );
                    if !success {
                        let label = self.active_label.clone().unwrap_or_else(|| "Task".to_owned());
                        self.pending_error_alert = Some((label, summary.clone()));
                    }
                    self.exit_summary = Some(summary);
                }
            }
        }

        if !new_diags.is_empty() {
            let updated = feed_task_diagnostics_into_store(&self.diagnostics, workspace_root, diagnostics_store);
            self.reported_files.extend(updated);
        } else if !self.running && self.diagnostics.is_empty() && !self.reported_files.is_empty() {
            for abs_path in self.reported_files.drain() {
                diagnostics_store.set_diagnostics(abs_path, workspace_root, Vec::new());
            }
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }

    fn push_line(&mut self, stream: TaskStream, text: String) {
        if self.output_lines.len() >= MAX_OUTPUT_LINES {
            self.output_lines.remove(0);
        }
        self.output_lines.push(TaskOutputEntry { stream, text });
    }
}

impl WorkbenchApp {
    pub(crate) fn task_root(&self) -> Option<&Path> {
        self.workspace_index
            .as_ref()
            .map(WorkspaceIndex::root)
            .or_else(|| self.workspace_paths.first().map(PathBuf::as_path))
    }

    /// Opens an empty picker and publishes both task sources as one ordered list.
    pub fn open_task_picker(&mut self) {
        self.open_quick_input(QuickInputMode::TaskPicker, String::new());
        let root = self.task_root().map(Path::to_owned);
        self.tasks_ui.reset_tasks(root.clone());
        let Some(root) = root else { return };
        let user_file = self.settings_path.as_ref().map(|p| p.with_file_name("tasks.json"));
        let wake = self.make_wake_cb();
        let (tx, rx) = mpsc::sync_channel(1);
        let scan = move || {
            let mut tasks = detect_workspace_tasks(&root);
            let user_start = tasks.len();
            if let Some(file) = user_file
                && file != root.join(".vscode/tasks.json")
                && let Ok(text) = std::fs::read_to_string(file)
                && let Ok(user) = parse_tasks_jsonc(&text)
            {
                tasks.extend(user);
            }
            if tx.send((tasks, user_start)).is_ok() {
                wake();
            }
        };
        match std::thread::Builder::new().name("rscode-task-picker".into()).spawn(scan) {
            Ok(_) => self.tasks_ui.pending_tasks = Some(rx),
            Err(err) => self.lsp_status_message = Some(format!("Cannot load tasks: {err}")),
        }
    }

    pub(crate) fn poll_task_picker(&mut self) {
        if self.tasks_ui.picker_root.is_some() && self.tasks_ui.picker_root.as_deref() != self.task_root() {
            self.tasks_ui.reset_tasks(None);
            return;
        }
        let Some(rx) = &self.tasks_ui.pending_tasks else { return };
        if self.quick_input_open
            && matches!(self.quick_input_mode, QuickInputMode::TaskPicker | QuickInputMode::Tasks)
        {
            match rx.try_recv() {
                Ok((tasks, user_start)) => {
                    self.tasks_ui.tasks = tasks;
                    self.tasks_ui.user_start = Some(user_start);
                    self.tasks_ui.revision = self.tasks_ui.revision.wrapping_add(1);
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {}
            }
        }
        self.tasks_ui.pending_tasks = None;
    }
}

/// Converts a structured [`TaskDiagnostic`] into an LSP [`Diagnostic`] for `DiagnosticsStore`.
#[must_use]
pub fn task_diagnostic_to_lsp(diag: &TaskDiagnostic) -> Diagnostic {
    let line = diag.line_0();
    let col = diag.col_0();
    let severity = match diag.severity {
        TaskDiagnosticSeverity::Error => DiagnosticSeverity::ERROR,
        TaskDiagnosticSeverity::Warning => DiagnosticSeverity::WARNING,
        TaskDiagnosticSeverity::Info => DiagnosticSeverity::INFORMATION,
    };
    Diagnostic {
        range: Range::new(Position::new(line, col), Position::new(line, col + 1)),
        severity: Some(severity),
        source: Some("task".to_owned()),
        message: diag.message.clone(),
        ..Default::default()
    }
}

/// Groups task diagnostics by file, updates `diagnostics_store`, and returns touched paths.
pub fn feed_task_diagnostics_into_store(
    diagnostics: &[TaskDiagnostic],
    workspace_root: Option<&Path>,
    store: &mut DiagnosticsStore,
) -> Vec<PathBuf> {
    use std::collections::HashMap;
    let mut by_file: HashMap<PathBuf, Vec<Diagnostic>> = HashMap::new();
    for d in diagnostics {
        let abs = match workspace_root {
            Some(root) if d.rel_path.is_relative() => root.join(&d.rel_path),
            _ => d.rel_path.clone(),
        };
        by_file.entry(abs).or_default().push(task_diagnostic_to_lsp(d));
    }
    let mut touched = Vec::with_capacity(by_file.len());
    for (path, items) in by_file {
        touched.push(path.clone());
        store.set_diagnostics(path, workspace_root, items);
    }
    touched
}

/// Renders the pure-CPU `OUTPUT` bottom panel with a top channel dropdown selector,
/// `Filter` input box, and scroll-lock / clear / cancel action buttons (`ADR-0009` Decision C).
pub fn render_output_panel(
    ui: &mut Ui<'_>,
    state: &mut TasksUiState,
    theme_label: &str,
    syntax_slots: usize,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
) -> bool {
    render_output_with_keymap(ui, state, theme_label, syntax_slots, theme, icons, font_kinds, None)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_output_with_keymap(
    ui: &mut Ui<'_>,
    state: &mut TasksUiState,
    theme_label: &str,
    syntax_slots: usize,
    theme: &ThemePackage,
    icons: &VsCodeIconTheme,
    font_kinds: WorkbenchFontKinds,
    keymap: Option<&rscode_workspace::KeychordMachine>,
) -> bool {
    let fg = to_cpui_color(theme.colors.panel_title_active_fg);
    let muted = to_cpui_color(theme.colors.panel_title_inactive_fg);
    let border = to_cpui_color(theme.colors.panel_border);
    let hover_bg = to_cpui_color(theme.colors.list_hover_bg);
    let input_bg = to_cpui_color(theme.colors.input_bg);
    let input_border = to_cpui_color(theme.colors.input_border);
    let err_fg = to_cpui_color(theme.colors.editor_error_fg);
    let ok_fg = to_cpui_color(if theme.is_dark {
        Rgba8::rgb(0x89D185)
    } else {
        Rgba8::rgb(0x388A34)
    });

    let selected = if state.active_channel.is_empty() {
        DEFAULT_OUTPUT_CHANNELS[0]
    } else {
        state.active_channel.as_str()
    };
    let mut clear_clicked = false;
    let mut output = None;
    let mut cancel_clicked = false;
    let mut toggle_lock = false;
    let mut next_channel: Option<&'static str> = None;

    ui.container(Style::column().fill().overflow_hidden()).children(|ui| {
        // Top toolbar: channel dropdown + Filter box + scroll-lock / clear / cancel actions.
        ui.container(
            Style::row()
                .w_fill()
                .h(32)
                .px(10)
                .gap(8)
                .items_center()
                .justify_between(),
        )
        .children(|ui| {
            ui.row().gap(8).items_center().children(|ui| {
                let (_, ch_resp) = ui
                    .container(
                        Style::row()
                            .h(22)
                            .min_w(116)
                            .px(8)
                            .gap(6)
                            .rounded(4)
                            .bg(input_bg)
                            .border(1.0, input_border)
                            .items_center()
                            .justify_between(),
                    )
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        ui.text(selected).text_size(11).truncate().text_color(fg);
                        render_codicon(ui, icons, font_kinds, "chevron-down", "▾", 10.0, muted);
                    });
                action::bind(ui, &ch_resp, "workbench.action.output.showOutputChannels", selected);
                if ch_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if let Some(id) = vsc_dropdown_menu(ui, &ch_resp, |menu| {
                    for &ch in DEFAULT_OUTPUT_CHANNELS {
                        menu.item(ch).checked(ch == selected);
                    }
                }) {
                    next_channel = DEFAULT_OUTPUT_CHANNELS.get(id).copied();
                }

                if let Some(label) = &state.active_label {
                    ui.text(format_args!("Task: {label}"))
                        .text_size(11)
                        .font_semibold()
                        .text_color(fg);
                }
                if state.running {
                    ui.text("Running...").text_size(11).text_color(muted);
                } else if let Some(summary) = &state.exit_summary {
                    let is_ok = summary.starts_with("Succeeded");
                    ui.text(summary.as_str())
                        .text_size(11)
                        .text_color(if is_ok { ok_fg } else { err_fg });
                }
            });

            ui.row().gap(4).items_center().children(|ui| {
                ui.container(Style::row().w(180).items_center()).children(|ui| {
                    let input = VscTextInput::show(ui, &mut state.filter_text, "Filter", 180.0, false);
                    action::bind(ui, &input.response, "", "Filter");
                });
                let (lock_icon, lock_fallback, lock_color) = if state.scroll_locked {
                    ("lock", "🔒", fg)
                } else {
                    ("unlock", "🔓", muted)
                };
                let (_, lock_resp) = ui
                    .container(Style::row().size(22, 22).rounded(4).center())
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, lock_icon, lock_fallback, 13.0, lock_color);
                    });
                action::bind(
                    ui,
                    &lock_resp,
                    "workbench.output.action.toggleAutoScroll",
                    if state.scroll_locked {
                        "Turn Auto Scrolling On"
                    } else {
                        "Turn Auto Scrolling Off"
                    },
                );
                if lock_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if lock_resp.clicked() {
                    toggle_lock = true;
                }
                if state.running {
                    let (_, stop_resp) = ui
                        .container(Style::row().size(22, 22).rounded(4).center())
                        .hover(|s| s.bg(hover_bg))
                        .children_with_response(|ui| {
                            render_codicon(ui, icons, font_kinds, "debug-stop", "■", 13.0, err_fg);
                        });
                    action::bind(ui, &stop_resp, "workbench.action.tasks.terminate", "Terminate Task");
                    if stop_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if stop_resp.clicked() {
                        cancel_clicked = true;
                    }
                }
                let (_, clear_resp) = ui
                    .container(Style::row().size(22, 22).rounded(4).center())
                    .hover(|s| s.bg(hover_bg))
                    .children_with_response(|ui| {
                        render_codicon(ui, icons, font_kinds, "clear-all", "⌫", 13.0, muted);
                    });
                action::bind(ui, &clear_resp, "workbench.output.action.clearOutput", "Clear Output");
                if clear_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if clear_resp.clicked() && selected == "Tasks" {
                    clear_clicked = true;
                }
            });
        });
        ui.container(Style::row().w_fill().h(1).bg(border)).children(|_| {});

        let q_trim = state.filter_text.trim();

        let (_, body) = if selected == "Workbench"
            || (selected == "Tasks" && state.output_lines.is_empty() && state.active_label.is_none())
        {
            ui.container(Style::column().fill().px(14).py(8).gap(4))
                .children_with_response(|ui| {
                    ui.text(format_args!(
                        "[workbench] Theme active: {theme_label} ({syntax_slots} syntax slots)."
                    ))
                    .mono()
                    .text_sm()
                    .text_color(muted);
                })
        } else if selected != "Tasks" {
            ui.container(Style::column().fill().px(14).py(8).gap(4))
                .children_with_response(|ui| {
                    ui.text(format_args!("[{selected}] No output recorded yet."))
                        .mono()
                        .text_sm()
                        .text_color(muted);
                })
        } else {
            crate::vsc_ui::VscScrollArea::new()
                .fill()
                .children_with_response(ui, |ui| {
                    ui.column().w_fill().px(14).py(4).gap(1).children(|ui| {
                        for (idx, line) in state.output_lines.iter().enumerate() {
                            if !surfaces::contains(&line.text, q_trim) {
                                continue;
                            }
                            let color = match line.stream {
                                TaskStream::Stdout => fg,
                                TaskStream::Stderr => err_fg,
                            };
                            ui.key(idx as u64, |ui| {
                                ui.text(line.text.as_str())
                                    .mono()
                                    .text_size(12)
                                    .truncate()
                                    .w_fill()
                                    .text_color(color);
                            });
                        }
                    });
                })
        };
        output = Some(body);
    });

    if let Some(ch) = next_channel {
        state.active_channel = ch.to_owned();
    }
    if toggle_lock {
        state.scroll_locked = !state.scroll_locked;
    }
    if cancel_clicked {
        state.cancel_active();
    }
    if clear_clicked {
        state.clear_output();
    }
    output.is_some_and(|body| surfaces::output(ui, &body, state, keymap))
}
