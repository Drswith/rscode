//! Run & Debug (DAP) subsystem: gutter breakpoints, stepping, inspection, and REPL (`M8-AC3`).

pub mod console;
pub mod panel;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cpui::Rect;
use cpui_render::{FillRule, Frame, Path as RenderPath};
use rscode_dap::{
    DapEvent, DapLaunchConfig, DapScope, DapStackFrame, DapSupervisor, DapVariable,
    load_launch_configs, strip_windows_verbatim_prefix,
};
use rscode_theme::Rgba8;
use rscode_workspace::{CommandId, WorkspaceIndex};

use crate::editor_canvas::{EDITOR_LINE_HEIGHT, EDITOR_PAD_TOP, EditorLayout};
use crate::{ActivityView, PanelTab, WorkbenchApp, relativize_path, to_cpui_color};
pub use console::{DebugConsoleAction, DebugOutputLine};
pub use panel::DebugSidebarAction;

/// High-level lifecycle state of the active DAP debug session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DebugSessionStatus {
    /// No debug session running.
    #[default]
    Idle,
    /// Adapter process spawned; awaiting `SessionStarted` / `Initialized`.
    Starting,
    /// Debuggee currently running.
    Running,
    /// Debuggee paused at a breakpoint, step, or exception.
    Stopped,
    /// Debug session exited or terminated.
    Exited,
}

/// Output line classification inside `DEBUG CONSOLE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugOutputKind {
    /// Standard output from the debuggee.
    Stdout,
    /// Standard error from the debuggee.
    Stderr,
    /// General adapter console output.
    Console,
    /// User-submitted REPL expression (`> expr`).
    EvalPrompt,
    /// Evaluated expression result.
    EvalResult,
    /// Error message from adapter or evaluation failure.
    Error,
}

/// Single Watch expression entry displayed in the Run & Debug sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchEntry {
    /// Raw expression text.
    pub expression: String,
    /// Latest evaluated result text, if available.
    pub value: Option<String>,
    /// Pre-formatted `"expr = value"` label for zero-alloc rendering.
    pub display_line: String,
    /// Latest pending `DapSupervisor::evaluate` correlation ID.
    pub pending_req_id: Option<u64>,
}

/// Flat pre-formatted row rendered in the Breakpoints sidebar section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakpointRow {
    /// Workspace-relative or absolute source path.
    pub path: PathBuf,
    /// 1-based line number.
    pub line_1: u32,
    /// Pre-formatted `"file.rs:12"` label.
    pub label: String,
}

/// Persistent workbench state for the Run & Debug DAP subsystem.
pub struct DebugState {
    /// Optional headless stdio DAP supervisor.
    supervisor: Option<DapSupervisor>,
    /// Current session lifecycle status.
    pub status: DebugSessionStatus,
    /// Parsed `.vscode/launch.json` configurations.
    pub launch_configs: Vec<DapLaunchConfig>,
    /// Selected configuration index in `launch_configs`.
    pub selected_config_idx: usize,
    /// Registered breakpoints keyed by workspace-relative (or absolute) path -> sorted 1-based lines.
    pub breakpoints: HashMap<PathBuf, BTreeSet<u32>>,
    /// Flattened pre-formatted breakpoint rows for zero-alloc sidebar rendering.
    pub breakpoint_rows: Vec<BreakpointRow>,
    /// Currently stopped thread ID (`None` while running or idle).
    pub stopped_thread_id: Option<i64>,
    /// Currently stopped source location `(path, line_1)`.
    pub stopped_location: Option<(PathBuf, u32)>,
    /// Latest call stack frames returned by `stackTrace`.
    pub call_stack: Vec<DapStackFrame>,
    /// Pre-formatted `"file:line"` labels aligned 1:1 with `call_stack`.
    pub call_stack_labels: Vec<String>,
    /// Currently selected frame index inside `call_stack`.
    pub selected_frame_idx: usize,
    /// Variable scopes for the active frame.
    pub scopes: Vec<DapScope>,
    /// Cached child variables keyed by `variablesReference`.
    pub variables_by_ref: HashMap<i64, Vec<DapVariable>>,
    /// Expanded scope/variable reference IDs in the sidebar tree.
    pub expanded_vars: HashSet<i64>,
    /// Watch expressions evaluated on each stop.
    pub watches: Vec<WatchEntry>,
    /// Pending `DEBUG CONSOLE` REPL evaluation request IDs.
    pending_console_evals: HashSet<u64>,
    /// Output buffer rendered inside `PanelTab::DebugConsole`.
    pub console_output: Vec<DebugOutputLine>,
    /// Editable REPL input buffer for `DEBUG CONSOLE`.
    pub console_input: String,
    /// Whether the `DEBUG CONSOLE` REPL input currently owns focus.
    pub console_input_focused: bool,
    /// One-shot autofocus request for the `DEBUG CONSOLE` REPL input.
    pub focus_console_pending: bool,
    /// Toolbar state for the `DEBUG CONSOLE` channel dropdown, filter, and scroll lock.
    pub console_ui: console::DebugConsoleViewState,
    /// Editable input buffer for adding a Watch expression.
    pub watch_input: String,
    /// Whether the Watch expression input currently owns focus.
    pub watch_input_focused: bool,
    /// Most recent error surfaced in the sidebar.
    pub last_error: Option<String>,
    /// Monotonic revision incremented whenever breakpoints or stopped location change (invalidates editor canvas cache).
    pub gutter_revision: u64,
    /// Collapsible sidebar section flags.
    pub variables_open: bool,
    /// Collapsible Watch section flag.
    pub watch_open: bool,
    /// Collapsible Call Stack section flag.
    pub callstack_open: bool,
    /// Collapsible Breakpoints section flag.
    pub breakpoints_open: bool,
    /// Whether `launch.json` has been read for the current workspace.
    configs_loaded: bool,
    /// Active background `launch.json` loader receiver.
    config_rx: Option<std::sync::mpsc::Receiver<Result<Vec<DapLaunchConfig>, String>>>,
    /// Active background `.vscode/launch.json` creator receiver.
    create_launch_rx: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    /// Whether `F5` should automatically start debugging once async config loading completes.
    start_after_config_load: bool,
}

impl Default for DebugState {
    fn default() -> Self {
        Self::new()
    }
}

impl DebugState {
    /// Creates an idle debug state with no active DAP process.
    #[must_use]
    pub fn new() -> Self {
        Self {
            supervisor: None,
            status: DebugSessionStatus::Idle,
            launch_configs: Vec::new(),
            selected_config_idx: 0,
            breakpoints: HashMap::new(),
            breakpoint_rows: Vec::new(),
            stopped_thread_id: None,
            stopped_location: None,
            call_stack: Vec::new(),
            call_stack_labels: Vec::new(),
            selected_frame_idx: 0,
            scopes: Vec::new(),
            variables_by_ref: HashMap::new(),
            expanded_vars: HashSet::new(),
            watches: Vec::new(),
            pending_console_evals: HashSet::new(),
            console_output: Vec::new(),
            console_input: String::new(),
            console_input_focused: false,
            focus_console_pending: false,
            console_ui: console::DebugConsoleViewState::default(),
            watch_input: String::new(),
            watch_input_focused: false,
            last_error: None,
            gutter_revision: 0,
            variables_open: true,
            watch_open: true,
            callstack_open: true,
            breakpoints_open: true,
            configs_loaded: false,
            config_rx: None,
            create_launch_rx: None,
            start_after_config_load: false,
        }
    }

    /// Returns `true` if `.vscode/launch.json` has already been loaded or queued.
    #[must_use]
    pub fn configs_loaded(&self) -> bool {
        self.configs_loaded || self.config_rx.is_some()
    }

    /// Returns `true` while a debug session is starting, running, or stopped.
    #[must_use]
    pub fn is_session_active(&self) -> bool {
        matches!(
            self.status,
            DebugSessionStatus::Starting | DebugSessionStatus::Running | DebugSessionStatus::Stopped
        )
    }

    /// Returns the currently selected launch configuration, if any.
    #[must_use]
    pub fn selected_config(&self) -> Option<&DapLaunchConfig> {
        self.launch_configs.get(self.selected_config_idx)
    }

    /// Returns the currently selected stack frame ID, if any.
    #[must_use]
    pub fn active_frame_id(&self) -> Option<i64> {
        self.call_stack.get(self.selected_frame_idx).map(|f| f.id)
    }

    /// Returns `true` when the Watch or Debug Console text input owns keyboard focus.
    #[must_use]
    pub fn input_owns_focus(
        &self,
        side_bar_visible: bool,
        activity_view: ActivityView,
        panel_visible: bool,
        panel_tab: PanelTab,
    ) -> bool {
        (side_bar_visible && activity_view == ActivityView::Debug && self.watch_input_focused)
            || (panel_visible
                && panel_tab == PanelTab::DebugConsole
                && self.console_input_focused)
    }

    /// Returns the set of 1-based breakpoint lines registered for `rel_path`.
    #[must_use]
    pub fn breakpoints_for_path(&self, rel_path: &Path) -> Option<&BTreeSet<u32>> {
        self.breakpoints.get(rel_path)
    }

    /// Returns the active stopped 1-based line if execution is paused inside `rel_path`.
    #[must_use]
    pub fn stopped_line_for_path(&self, rel_path: &Path) -> Option<u32> {
        let (path, line_1) = self.stopped_location.as_ref()?;
        (path == rel_path).then_some(*line_1)
    }

    /// Pushes a line into the `DEBUG CONSOLE` output buffer (capped at 2000 lines).
    pub fn push_output(&mut self, kind: DebugOutputKind, text: String) {
        if self.console_output.len() >= 2000 {
            self.console_output.drain(0..200);
        }
        self.console_output.push(DebugOutputLine { kind, text });
    }

    fn rebuild_breakpoint_rows(&mut self) {
        self.breakpoint_rows.clear();
        let mut entries: Vec<(&PathBuf, u32)> = self
            .breakpoints
            .iter()
            .flat_map(|(p, lines)| lines.iter().map(move |&l| (p, l)))
            .collect();
        entries.sort_by(|a, b| a.0.cmp(b.0).then(a.1.cmp(&b.1)));
        for (path, line_1) in entries {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file");
            self.breakpoint_rows.push(BreakpointRow {
                path: path.clone(),
                line_1,
                label: format!("{name}:{line_1}"),
            });
        }
        self.gutter_revision = self.gutter_revision.wrapping_add(1);
    }

    fn clear_session_inspection(&mut self) {
        self.stopped_thread_id = None;
        self.stopped_location = None;
        self.call_stack.clear();
        self.call_stack_labels.clear();
        self.selected_frame_idx = 0;
        self.scopes.clear();
        self.variables_by_ref.clear();
        self.expanded_vars.clear();
        self.gutter_revision = self.gutter_revision.wrapping_add(1);
    }
}

/// Paints red circular breakpoint dots and the yellow active stopped-line indicator
/// directly into the editor gutter/row inside `App::paint`.
#[allow(clippy::too_many_arguments)]
pub fn paint_gutter_debug_markers(
    frame: &mut Frame<'_>,
    rect: Rect,
    line_count: u32,
    visible_lines: &[(u32, u32)],
    scroll_y: f32,
    cell_w: f32,
    breakpoints: Option<&BTreeSet<u32>>,
    stopped_line_1: Option<u32>,
) {
    if breakpoints.is_none_or(BTreeSet::is_empty) && stopped_line_1.is_none() {
        return;
    }
    let layout = EditorLayout::compute(line_count.max(1), cell_w);
    let bp_color = to_cpui_color(Rgba8::rgb(0xE51400));
    let stop_bg = to_cpui_color(Rgba8::rgba(0xE6C0002E));
    let arrow_color = to_cpui_color(Rgba8::rgb(0xFFCC00));

    frame.within(rect, |frame| {
        for &(display_row, line_0) in visible_lines {
            let line_1 = line_0.saturating_add(1);
            let row_y = rect.y + layout.pad_top + display_row as f32 * layout.line_h - scroll_y;
            if row_y + layout.line_h < rect.y || row_y > rect.y + rect.h {
                continue;
            }
            if stopped_line_1 == Some(line_1) {
                frame.rect(Rect::new(rect.x, row_y, rect.w, layout.line_h), stop_bg);
                let mut arrow = RenderPath::new();
                let ax = rect.x + 2.0;
                let ay = row_y + layout.line_h * 0.5;
                arrow
                    .move_to(ax, ay - 4.5)
                    .line_to(ax + 6.5, ay)
                    .line_to(ax, ay + 4.5)
                    .close();
                frame.fill_path(&arrow, FillRule::NonZero, arrow_color, rect);
            }
            if breakpoints.is_some_and(|set| set.contains(&line_1)) {
                let d = 9.0_f32;
                let bx = rect.x + 3.0;
                let by = row_y + (layout.line_h - d) * 0.5;
                frame.rounded(Rect::new(bx, by, d, d), d * 0.5, bp_color);
            }
        }
    });
}

impl WorkbenchApp {
    /// Attaches a pre-constructed [`DapSupervisor`] (used by deterministic Mock DAP E2E tests).
    pub fn attach_dap_supervisor(&mut self, supervisor: DapSupervisor) {
        let bp_snapshot: Vec<(PathBuf, Vec<u32>)> = self
            .debug
            .breakpoints
            .iter()
            .map(|(rel, lines)| {
                let abs = self.resolve_debug_source_path(rel);
                (abs, lines.iter().copied().collect())
            })
            .collect();
        for (abs, lines) in bp_snapshot {
            supervisor.set_breakpoints(&abs, &lines);
        }
        self.debug.supervisor = Some(supervisor);
    }

    /// Returns immutable access to the Run & Debug subsystem state.
    #[must_use]
    pub fn debug_state(&self) -> &DebugState {
        &self.debug
    }

    /// Returns mutable access to the Run & Debug subsystem state.
    pub fn debug_state_mut(&mut self) -> &mut DebugState {
        &mut self.debug
    }

    /// Loads `<workspace>/.vscode/launch.json` off-thread via `rscode_dap::load_launch_configs`.
    pub fn load_debug_launch_configs(&mut self) {
        self.debug.configs_loaded = true;
        let Some(root) = self
            .workspace_index
            .as_ref()
            .map(|i| i.root().to_path_buf())
            .or_else(|| self.workspace_paths.first().cloned())
        else {
            self.debug.launch_configs.clear();
            self.debug.config_rx = None;
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let waker_slot = Arc::clone(&self.shared_waker);
        self.debug.config_rx = Some(rx);
        let _ = std::thread::Builder::new()
            .name("rscode-dap-config".into())
            .spawn(move || {
                let res = load_launch_configs(&root).map_err(|e| e.to_string());
                let _ = tx.send(res);
                if let Ok(guard) = waker_slot.lock()
                    && let Some(w) = guard.as_ref()
                {
                    w.wake();
                }
            });
    }

    /// Toggles a breakpoint at 1-based `line_1` in `rel_path` and syncs with `DapSupervisor`.
    pub fn toggle_breakpoint_at(&mut self, rel_path: &Path, line_1: u32) {
        if line_1 == 0 {
            return;
        }
        let set = self
            .debug
            .breakpoints
            .entry(rel_path.to_path_buf())
            .or_default();
        if !set.remove(&line_1) {
            set.insert(line_1);
        }
        let lines: Vec<u32> = set.iter().copied().collect();
        if lines.is_empty() {
            self.debug.breakpoints.remove(rel_path);
        }
        self.debug.rebuild_breakpoint_rows();
        let abs = self.resolve_debug_source_path(rel_path);
        if let Some(sup) = &self.debug.supervisor {
            sup.set_breakpoints(&abs, &lines);
        }
    }

    /// Toggles a breakpoint on the active editor caret's 1-based line (`F9`).
    pub fn toggle_breakpoint_at_active_cursor(&mut self) {
        let target = self
            .editor_groups
            .active_group()
            .and_then(crate::editor_groups::EditorGroup::active_tab_ref)
            .map(|t| (t.rel_path.clone(), t.cursor_line));
        if let Some((rel, line_1)) = target {
            self.toggle_breakpoint_at(&rel, line_1.max(1));
        }
    }

    /// Handles a left-click on the editor line-number gutter to toggle a breakpoint.
    ///
    /// Returns `true` when the click landed in the breakpoint gutter lane and was consumed.
    pub(crate) fn try_toggle_gutter_breakpoint(
        &mut self,
        rel_path: &Path,
        line_count: u32,
        local_x: f32,
        local_y: f32,
        scroll_y: f32,
    ) -> bool {
        let layout = EditorLayout::compute(line_count.max(1), self.last_cell_width);
        if local_x < 0.0 || local_x > layout.line_num_right_x + 2.0 {
            return false;
        }
        let row = ((local_y + scroll_y - EDITOR_PAD_TOP) / EDITOR_LINE_HEIGHT).floor();
        if row < 0.0 {
            return false;
        }
        let line_1 = (row as u32).saturating_add(1);
        if line_1 <= line_count.max(1) {
            self.toggle_breakpoint_at(rel_path, line_1);
            return true;
        }
        false
    }

    /// Starts debugging the selected launch configuration or resumes when paused (`F5`).
    pub fn debug_start_or_continue(&mut self) {
        if self.debug.is_session_active() {
            if let Some(tid) = self.debug.stopped_thread_id {
                if let Some(sup) = &self.debug.supervisor {
                    sup.continue_exec(tid);
                }
                self.debug.status = DebugSessionStatus::Running;
                self.debug.stopped_location = None;
                self.debug.gutter_revision = self.debug.gutter_revision.wrapping_add(1);
            }
            return;
        }
        if !self.debug.configs_loaded && self.debug.launch_configs.is_empty() {
            self.debug.start_after_config_load = true;
            self.load_debug_launch_configs();
            return;
        }
        if self.debug.config_rx.is_some() && self.debug.launch_configs.is_empty() {
            self.debug.start_after_config_load = true;
            return;
        }
        let Some(cfg) = self.debug.selected_config().cloned() else {
            self.debug.last_error = Some("No .vscode/launch.json configuration found".to_owned());
            self.side_bar_visible = true;
            self.activity_view = ActivityView::Debug;
            return;
        };
        if self.debug.supervisor.is_none() {
            let root = self
                .workspace_index
                .as_ref()
                .map(|i| i.root().to_path_buf())
                .or_else(|| self.workspace_paths.first().cloned())
                .unwrap_or_else(|| PathBuf::from("."));
            let waker_slot = Arc::clone(&self.shared_waker);
            let sup = DapSupervisor::new(
                root,
                Box::new(move || {
                    if let Ok(guard) = waker_slot.lock()
                        && let Some(w) = guard.as_ref()
                    {
                        w.wake();
                    }
                }),
            );
            self.attach_dap_supervisor(sup);
        }
        self.debug.clear_session_inspection();
        self.debug.last_error = None;
        self.debug.status = DebugSessionStatus::Starting;
        self.panel_visible = true;
        self.panel_tab = PanelTab::DebugConsole;
        if let Some(sup) = &self.debug.supervisor
            && let Err(err) = sup.start_session(&cfg)
        {
            self.debug.status = DebugSessionStatus::Idle;
            self.debug.last_error = Some(err.to_string());
            self.debug.push_output(DebugOutputKind::Error, err.to_string());
        }
    }

    /// Steps over the current line (`F10`).
    pub fn debug_step_over(&mut self) {
        if let (Some(sup), Some(tid)) = (&self.debug.supervisor, self.debug.stopped_thread_id) {
            sup.step_over(tid);
            self.debug.status = DebugSessionStatus::Running;
        }
    }

    /// Steps into the next call (`F11`).
    pub fn debug_step_into(&mut self) {
        if let (Some(sup), Some(tid)) = (&self.debug.supervisor, self.debug.stopped_thread_id) {
            sup.step_into(tid);
            self.debug.status = DebugSessionStatus::Running;
        }
    }

    /// Steps out of the current frame (`Shift+F11`).
    pub fn debug_step_out(&mut self) {
        if let (Some(sup), Some(tid)) = (&self.debug.supervisor, self.debug.stopped_thread_id) {
            sup.step_out(tid);
            self.debug.status = DebugSessionStatus::Running;
        }
    }

    /// Stops and disconnects the active debug session (`Shift+F5`).
    pub fn debug_stop(&mut self) {
        if let Some(sup) = &self.debug.supervisor {
            sup.disconnect();
        }
        self.debug.status = DebugSessionStatus::Idle;
        self.debug.clear_session_inspection();
    }

    /// Evaluates an expression typed into `DEBUG CONSOLE`.
    pub fn debug_evaluate_console(&mut self, expr: String) {
        self.debug
            .push_output(DebugOutputKind::EvalPrompt, format!("> {expr}"));
        let frame_id = self.debug.active_frame_id();
        if let Some(sup) = &self.debug.supervisor {
            let req_id = sup.evaluate(&expr, frame_id);
            self.debug.pending_console_evals.insert(req_id);
        } else {
            self.debug
                .push_output(DebugOutputKind::Error, "No active debug session".to_owned());
        }
    }

    /// Adds a Watch expression and evaluates it immediately if paused.
    pub fn debug_add_watch(&mut self, expr: String) {
        let mut entry = WatchEntry {
            display_line: expr.clone(),
            expression: expr.clone(),
            value: None,
            pending_req_id: None,
        };
        if let Some(sup) = &self.debug.supervisor
            && self.debug.is_session_active()
        {
            entry.pending_req_id = Some(sup.evaluate(&expr, self.debug.active_frame_id()));
        }
        self.debug.watches.push(entry);
    }

    /// Dispatches M8-specific commands (preview & debug). Returns `true` if handled.
    pub(crate) fn execute_m8_command(&mut self, id: CommandId) -> bool {
        match id {
            CommandId::VIEW_DEBUG => {
                self.activity_view = ActivityView::Debug;
                self.view_containers.set_active(&crate::view_containers::ViewContainerId::RunAndDebug);
                match self.view_containers.slot_of(&crate::view_containers::ViewContainerId::RunAndDebug) {
                    crate::view_containers::ViewSlot::PrimarySideBar => self.side_bar_visible = true,
                    crate::view_containers::ViewSlot::SecondarySideBar => self.auxiliary_bar_visible = true,
                    crate::view_containers::ViewSlot::Panel => self.panel_visible = true,
                }
                if !self.debug.configs_loaded {
                    self.load_debug_launch_configs();
                }
                true
            }
            CommandId::DEBUG_START_CONTINUE => {
                self.debug_start_or_continue();
                true
            }
            CommandId::DEBUG_STEP_OVER => {
                self.debug_step_over();
                true
            }
            CommandId::DEBUG_STEP_INTO => {
                self.debug_step_into();
                true
            }
            CommandId::DEBUG_STEP_OUT => {
                self.debug_step_out();
                true
            }
            CommandId::DEBUG_STOP => {
                self.debug_stop();
                true
            }
            CommandId::TOGGLE_BREAKPOINT => {
                self.toggle_breakpoint_at_active_cursor();
                true
            }
            CommandId::PREVIEW_MARKDOWN_SIDE => {
                let _ = self.open_preview_current(true);
                true
            }
            CommandId::PREVIEW_MARKDOWN => {
                let _ = self.open_preview_current(false);
                true
            }
            _ => false,
        }
    }

    /// Handles actions emitted by the Run & Debug sidebar view.
    pub(crate) fn apply_debug_sidebar_action(&mut self, action: DebugSidebarAction) {
        match action {
            DebugSidebarAction::None => {}
            DebugSidebarAction::SelectNextConfig => {
                if !self.debug.launch_configs.is_empty() {
                    self.debug.selected_config_idx =
                        (self.debug.selected_config_idx + 1) % self.debug.launch_configs.len();
                }
            }
            DebugSidebarAction::ReloadConfigs => self.load_debug_launch_configs(),
            DebugSidebarAction::StartOrContinue => self.debug_start_or_continue(),
            DebugSidebarAction::StepOver => self.debug_step_over(),
            DebugSidebarAction::StepInto => self.debug_step_into(),
            DebugSidebarAction::StepOut => self.debug_step_out(),
            DebugSidebarAction::Stop => self.debug_stop(),
            DebugSidebarAction::ToggleSection(sec) => match sec {
                "variables" => self.debug.variables_open = !self.debug.variables_open,
                "watch" => self.debug.watch_open = !self.debug.watch_open,
                "callstack" => self.debug.callstack_open = !self.debug.callstack_open,
                "breakpoints" => self.debug.breakpoints_open = !self.debug.breakpoints_open,
                _ => {}
            },
            DebugSidebarAction::AddWatch(expr) => self.debug_add_watch(expr),
            DebugSidebarAction::RemoveWatch(idx) => {
                if idx < self.debug.watches.len() {
                    self.debug.watches.remove(idx);
                }
            }
            DebugSidebarAction::ToggleVarExpand(vref) => {
                if !self.debug.expanded_vars.remove(&vref) {
                    self.debug.expanded_vars.insert(vref);
                    if let Some(sup) = &self.debug.supervisor {
                        sup.request_variables(vref);
                    }
                }
            }
            DebugSidebarAction::JumpToFrame(idx) => {
                if let Some(frame) = self.debug.call_stack.get(idx).cloned() {
                    self.debug.selected_frame_idx = idx;
                    if let Some(src) = frame.source {
                        let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
                        let rel = relativize_path(&src, root);
                        if self.open_file(&rel, false) {
                            self.goto_line_in_active_tab(frame.line.max(1), Some(frame.col.max(1)));
                        }
                    }
                    if let Some(sup) = &self.debug.supervisor {
                        sup.request_scopes(frame.id);
                    }
                }
            }
            DebugSidebarAction::JumpToBreakpoint { path, line_1 } => {
                if self.open_file(&path, false) {
                    self.goto_line_in_active_tab(line_1.max(1), Some(1));
                }
            }
            DebugSidebarAction::RemoveBreakpoint { path, line_1 } => {
                self.toggle_breakpoint_at(&path, line_1);
            }
            DebugSidebarAction::CreateLaunchJson => {
                if let Some(root) = self
                    .workspace_index
                    .as_ref()
                    .map(|i| i.root().to_path_buf())
                    .or_else(|| self.workspace_paths.first().cloned())
                {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let waker_slot = Arc::clone(&self.shared_waker);
                    self.debug.create_launch_rx = Some(rx);
                    let _ = std::thread::Builder::new()
                        .name("rscode-dap-create-launch".into())
                        .spawn(move || {
                            let vscode_dir = root.join(".vscode");
                            let launch_path = vscode_dir.join("launch.json");
                            let res = if launch_path.exists() {
                                Ok(())
                            } else {
                                std::fs::create_dir_all(&vscode_dir)
                                    .and_then(|()| {
                                        let template =
                                            "{\n  \"version\": \"0.2.0\",\n  \"configurations\": []\n}\n";
                                        std::fs::write(&launch_path, template)
                                    })
                                    .map_err(|e| e.to_string())
                            };
                            let _ = tx.send(res);
                            if let Ok(guard) = waker_slot.lock()
                                && let Some(w) = guard.as_ref()
                            {
                                w.wake();
                            }
                        });
                }
            }
        }
    }

    /// Drains async `launch.json` results and pending [`DapEvent`]s from background threads.
    pub(crate) fn drain_dap_events(&mut self) {
        if let Some(rx) = &self.debug.create_launch_rx {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    self.debug.create_launch_rx = None;
                    let _ = self.open_file(Path::new(".vscode/launch.json"), false);
                }
                Ok(Err(err)) => {
                    self.debug.create_launch_rx = None;
                    self.debug.last_error = Some(err);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.debug.create_launch_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.debug.config_rx {
            match rx.try_recv() {
                Ok(res) => {
                    self.debug.config_rx = None;
                    match res {
                        Ok(configs) => {
                            self.debug.launch_configs = configs;
                            if self.debug.selected_config_idx >= self.debug.launch_configs.len() {
                                self.debug.selected_config_idx = 0;
                            }
                            self.debug.last_error = None;
                        }
                        Err(err) => {
                            self.debug.last_error = Some(err);
                        }
                    }
                    if std::mem::take(&mut self.debug.start_after_config_load) {
                        self.debug_start_or_continue();
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.debug.config_rx = None;
                    self.debug.start_after_config_load = false;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        let events = match &self.debug.supervisor {
            Some(sup) => sup.drain_events(),
            None => return,
        };
        for ev in events {
            self.handle_dap_event(ev);
        }
    }

    fn handle_dap_event(&mut self, event: DapEvent) {
        match event {
            DapEvent::Initialized => {}
            DapEvent::SessionStarted => {
                self.debug.status = DebugSessionStatus::Running;
                self.debug.last_error = None;
            }
            DapEvent::Stopped {
                thread_id,
                source,
                line,
                col,
                ..
            } => {
                self.debug.status = DebugSessionStatus::Stopped;
                self.debug.stopped_thread_id = Some(thread_id);
                if let (Some(src), Some(line_1)) = (source, line) {
                    let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
                    let rel = relativize_path(&src, root);
                    self.debug.stopped_location = Some((rel.clone(), line_1));
                    self.debug.gutter_revision = self.debug.gutter_revision.wrapping_add(1);
                    if self.open_file(&rel, false) {
                        self.goto_line_in_active_tab(line_1.max(1), col.map(|c| c.max(1)));
                    }
                }
                if let Some(sup) = &self.debug.supervisor {
                    sup.request_stack_trace(thread_id);
                }
            }
            DapEvent::Continued { .. } => {
                self.debug.status = DebugSessionStatus::Running;
                self.debug.stopped_location = None;
                self.debug.gutter_revision = self.debug.gutter_revision.wrapping_add(1);
            }
            DapEvent::Output { category, text } => {
                let kind = match category.as_str() {
                    "stdout" => DebugOutputKind::Stdout,
                    "stderr" => DebugOutputKind::Stderr,
                    _ => DebugOutputKind::Console,
                };
                self.debug
                    .push_output(kind, text.trim_end_matches('\n').to_owned());
            }
            DapEvent::Terminated => {
                self.debug.status = DebugSessionStatus::Exited;
                self.debug.clear_session_inspection();
            }
            DapEvent::Exited { exit_code } => {
                self.debug.status = DebugSessionStatus::Exited;
                self.debug.push_output(
                    DebugOutputKind::Console,
                    format!("Debug target exited with code {exit_code}"),
                );
                self.debug.clear_session_inspection();
            }
            DapEvent::Error { message } => {
                self.debug.last_error = Some(message.clone());
                self.debug.push_output(DebugOutputKind::Error, message);
            }
            DapEvent::StackTraceResolved { frames, .. } => {
                let root = self.workspace_index.as_ref().map(WorkspaceIndex::root);
                self.debug.call_stack_labels = frames
                    .iter()
                    .map(|f| {
                        let name = f
                            .source
                            .as_ref()
                            .and_then(|p| p.file_name())
                            .and_then(|n| n.to_str())
                            .unwrap_or("?");
                        format!("{name}:{}", f.line)
                    })
                    .collect();
                let top = frames.first().cloned();
                self.debug.call_stack = frames;
                self.debug.selected_frame_idx = 0;
                if let Some(frame) = top {
                    if let Some(src) = frame.source {
                        let rel = relativize_path(&src, root);
                        self.debug.stopped_location = Some((rel.clone(), frame.line.max(1)));
                        self.debug.gutter_revision = self.debug.gutter_revision.wrapping_add(1);
                        if self.open_file(&rel, false) {
                            self.goto_line_in_active_tab(
                                frame.line.max(1),
                                Some(frame.col.max(1)),
                            );
                        }
                    }
                    if let Some(sup) = &self.debug.supervisor {
                        sup.request_scopes(frame.id);
                        for watch in &mut self.debug.watches {
                            watch.pending_req_id =
                                Some(sup.evaluate(&watch.expression, Some(frame.id)));
                        }
                    }
                }
            }
            DapEvent::ScopesResolved { scopes, .. } => {
                let auto_refs: Vec<i64> = scopes
                    .iter()
                    .filter(|s| !s.expensive && s.variables_ref > 0)
                    .map(|s| s.variables_ref)
                    .collect();
                self.debug.scopes = scopes;
                for vref in auto_refs {
                    self.debug.expanded_vars.insert(vref);
                    if let Some(sup) = &self.debug.supervisor {
                        sup.request_variables(vref);
                    }
                }
            }
            DapEvent::VariablesResolved {
                variables_ref,
                variables,
            } => {
                self.debug.variables_by_ref.insert(variables_ref, variables);
            }
            DapEvent::EvaluateResolved { req_id, result, .. } => {
                if self.debug.pending_console_evals.remove(&req_id) {
                    self.debug
                        .push_output(DebugOutputKind::EvalResult, result.clone());
                }
                for watch in &mut self.debug.watches {
                    if watch.pending_req_id == Some(req_id) {
                        watch.pending_req_id = None;
                        watch.display_line = format!("{} = {result}", watch.expression);
                        watch.value = Some(result.clone());
                    }
                }
            }
            DapEvent::ThreadsResolved { .. } | DapEvent::BreakpointsResolved { .. } => {}
        }
    }

    fn resolve_debug_source_path(&self, rel_path: &Path) -> PathBuf {
        let abs = if rel_path.is_absolute() {
            rel_path.to_path_buf()
        } else if let Some(index) = &self.workspace_index {
            index.root().join(rel_path)
        } else if let Some(ws) = self.workspace_paths.first() {
            ws.join(rel_path)
        } else {
            rel_path.to_path_buf()
        };
        strip_windows_verbatim_prefix(&abs)
    }
}
