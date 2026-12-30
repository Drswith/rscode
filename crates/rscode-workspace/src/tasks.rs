//! Workspace Tasks Runner (`.vscode/tasks.json`, Cargo/npm/Make auto-detection),
//! streaming background execution, and `rustc` / `tsc` / GCC/Clang Problem Matchers.

use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use rscode_theme::strip_jsonc;
use serde::Deserialize;

/// Origin of a discovered or configured workspace task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskSource {
    /// Defined explicitly in `.vscode/tasks.json`.
    TasksJson,
    /// Auto-detected from `Cargo.toml`.
    Cargo,
    /// Auto-detected from `package.json` `scripts`.
    Npm,
    /// Auto-detected from `Makefile` targets.
    Make,
}

/// Optional VS Code task group classification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskGroup {
    /// Ungrouped task.
    #[default]
    None,
    /// Build task (targeted by `Cmd/Ctrl+Shift+B`).
    Build {
        /// Whether this task is marked as the default build task.
        is_default: bool,
    },
    /// Test task.
    Test {
        /// Whether this task is marked as the default test task.
        is_default: bool,
    },
}

/// Supported compiler/linter diagnostic problem matchers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProblemMatcherKind {
    /// Try all built-in matchers (`rustc`, `tsc`, `gcc`/`clang`).
    #[default]
    Auto,
    /// Rust compiler (`$rustc`, both multi-line `--> file:line:col` and short format).
    Rustc,
    /// TypeScript compiler (`$tsc`, both `file(line,col):` and `file:line:col -`).
    Tsc,
    /// GCC / Clang (`$gcc`, `file:line:col: error|warning|note: msg`).
    Gcc,
}

impl ProblemMatcherKind {
    fn from_raw_name(name: &str) -> Self {
        let lower = name.trim().to_ascii_lowercase();
        if lower.contains("rustc") || lower.contains("cargo") {
            Self::Rustc
        } else if lower.contains("tsc") || lower.contains("typescript") {
            Self::Tsc
        } else if lower.contains("gcc") || lower.contains("clang") || lower.contains("cpp") {
            Self::Gcc
        } else {
            Self::Auto
        }
    }
}

/// When a task should reveal its output.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TaskReveal {
    /// Reveal output only when the task fails.
    Silent,
    /// Leave the user's panel selection alone.
    Never,
    /// Reveal output on launch.
    #[default]
    #[serde(other)]
    Always,
}

/// Panel behavior configured in a task's `presentation` object.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TaskPresentation {
    /// When the task may open its output panel.
    pub reveal: TaskReveal,
    /// Close the panel opened by this task when it finishes.
    pub close: bool,
}

/// Executable workspace task specification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskDefinition {
    /// Human-readable label shown in the task picker and output header.
    pub label: String,
    /// VS Code task type (`"shell"`, `"process"`, `"cargo"`, `"npm"`, etc.).
    pub task_type: String,
    /// Executable program or shell command string.
    pub command: String,
    /// Explicit CLI arguments passed to `command`.
    pub args: Vec<String>,
    /// Optional working directory (relative to workspace root or absolute).
    pub cwd: Option<PathBuf>,
    /// Task group metadata (`build`, `test`, or none).
    pub group: TaskGroup,
    /// Diagnostic problem matcher applied to streamed output lines.
    pub problem_matcher: ProblemMatcherKind,
    /// Source where this task originated.
    pub source: TaskSource,
    /// Output panel presentation.
    pub presentation: TaskPresentation,
}

/// Normalized severity level emitted by a problem matcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskDiagnosticSeverity {
    /// Fatal or compilation error.
    Error,
    /// Compiler or linter warning.
    Warning,
    /// Informational note or hint.
    Info,
}

/// Structured diagnostic parsed from compiler output by a problem matcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskDiagnostic {
    /// Workspace-relative (or compiler-reported) file path.
    pub rel_path: PathBuf,
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number.
    pub col: u32,
    /// Normalized severity.
    pub severity: TaskDiagnosticSeverity,
    /// Single-line diagnostic message.
    pub message: String,
}

impl TaskDiagnostic {
    /// Converts the 1-based line number to a 0-based index for LSP/editor navigation.
    #[must_use]
    pub const fn line_0(&self) -> u32 {
        self.line.saturating_sub(1)
    }

    /// Converts the 1-based column number to a 0-based index for LSP/editor navigation.
    #[must_use]
    pub const fn col_0(&self) -> u32 {
        self.col.saturating_sub(1)
    }
}

/// Output stream origin for a streamed task line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskStream {
    /// Process standard output.
    Stdout,
    /// Process standard error.
    Stderr,
}

/// Event emitted asynchronously by [`TaskRunner`] while a task executes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskEvent {
    /// The child process started executing.
    Started {
        /// Task label.
        task_label: String,
        /// Formatted command line.
        command_line: String,
    },
    /// One output line arrived from stdout or stderr.
    OutputLine {
        /// Stream origin.
        stream: TaskStream,
        /// Line contents without trailing newline.
        line: String,
    },
    /// A problem matcher extracted a structured diagnostic.
    Diagnostic(TaskDiagnostic),
    /// The task exited or failed to spawn.
    Finished {
        /// Process exit code, if terminated normally.
        exit_code: Option<i32>,
        /// `true` iff exit code was `0`.
        success: bool,
        /// Optional spawn or I/O error message.
        error: Option<String>,
    },
}

/// Strips Windows extended-length verbatim path prefixes (`\\?\` and `\\?\UNC\`)
/// before passing paths to external child processes.
#[must_use]
pub fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    let Some(raw) = path.to_str() else {
        return path.to_path_buf();
    };
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{unc}"))
    } else if let Some(unc) = raw.strip_prefix("//?/UNC/") {
        PathBuf::from(format!("//{unc}"))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else if let Some(rest) = raw.strip_prefix("//?/") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

#[derive(Deserialize)]
struct RawTasksFile {
    #[serde(default)]
    tasks: Vec<RawTaskEntry>,
}

#[derive(Deserialize)]
struct RawTaskOptions {
    #[serde(default)]
    cwd: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawGroup {
    Kind(String),
    Detailed {
        kind: String,
        #[serde(rename = "isDefault", default)]
        is_default: bool,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawProblemMatcher {
    Name(String),
    List(Vec<serde_json::Value>),
    Object(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
struct RawTaskEntry {
    label: String,
    #[serde(rename = "type", default)]
    task_type: Option<String>,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    options: Option<RawTaskOptions>,
    #[serde(default)]
    group: Option<RawGroup>,
    #[serde(rename = "problemMatcher", default)]
    problem_matcher: Option<RawProblemMatcher>,
    presentation: Option<TaskPresentation>,
}

/// Parses a VS Code `.vscode/tasks.json` (JSONC) document into [`TaskDefinition`] entries.
pub fn parse_tasks_jsonc(jsonc: &str) -> Result<Vec<TaskDefinition>, String> {
    let stripped = strip_jsonc(jsonc);
    let parsed: RawTasksFile =
        serde_json::from_str(&stripped).map_err(|e| format!("invalid tasks.json: {e}"))?;
    let mut out = Vec::with_capacity(parsed.tasks.len());
    for entry in parsed.tasks {
        let group = match entry.group {
            Some(RawGroup::Kind(k)) if k.eq_ignore_ascii_case("build") => {
                TaskGroup::Build { is_default: false }
            }
            Some(RawGroup::Kind(k)) if k.eq_ignore_ascii_case("test") => {
                TaskGroup::Test { is_default: false }
            }
            Some(RawGroup::Detailed { kind, is_default }) if kind.eq_ignore_ascii_case("build") => {
                TaskGroup::Build { is_default }
            }
            Some(RawGroup::Detailed { kind, is_default }) if kind.eq_ignore_ascii_case("test") => {
                TaskGroup::Test { is_default }
            }
            _ => TaskGroup::None,
        };
        let problem_matcher = match entry.problem_matcher {
            Some(RawProblemMatcher::Name(name)) => ProblemMatcherKind::from_raw_name(&name),
            Some(RawProblemMatcher::List(list)) => list
                .iter()
                .find_map(serde_json::Value::as_str)
                .map_or(ProblemMatcherKind::Auto, ProblemMatcherKind::from_raw_name),
            Some(RawProblemMatcher::Object(_)) | None => ProblemMatcherKind::Auto,
        };
        let cwd = entry
            .cwd
            .or_else(|| entry.options.and_then(|o| o.cwd))
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from);
        out.push(TaskDefinition {
            label: entry.label,
            task_type: entry.task_type.unwrap_or_else(|| "shell".to_owned()),
            command: entry.command,
            args: entry.args,
            cwd,
            group,
            problem_matcher,
            source: TaskSource::TasksJson,
            presentation: entry.presentation.unwrap_or_default(),
        });
    }
    Ok(out)
}

/// Discovers tasks from `.vscode/tasks.json`, `Cargo.toml`, `package.json`, and `Makefile`.
#[must_use]
pub fn detect_workspace_tasks(root: &Path) -> Vec<TaskDefinition> {
    let mut tasks = Vec::new();
    let tasks_json_path = root.join(".vscode").join("tasks.json");
    if let Ok(content) = fs::read_to_string(&tasks_json_path)
        && let Ok(parsed) = parse_tasks_jsonc(&content)
    {
        tasks.extend(parsed);
    }

    if root.join("Cargo.toml").is_file() {
        tasks.push(TaskDefinition {
            label: "cargo: check".to_owned(),
            task_type: "cargo".to_owned(),
            command: "cargo".to_owned(),
            args: vec!["check".to_owned()],
            cwd: None,
            group: TaskGroup::Build { is_default: false },
            problem_matcher: ProblemMatcherKind::Rustc,
            source: TaskSource::Cargo,
            presentation: Default::default(),
        });
        tasks.push(TaskDefinition {
            label: "cargo: build".to_owned(),
            task_type: "cargo".to_owned(),
            command: "cargo".to_owned(),
            args: vec!["build".to_owned()],
            cwd: None,
            group: TaskGroup::Build { is_default: true },
            problem_matcher: ProblemMatcherKind::Rustc,
            source: TaskSource::Cargo,
            presentation: Default::default(),
        });
        tasks.push(TaskDefinition {
            label: "cargo: test".to_owned(),
            task_type: "cargo".to_owned(),
            command: "cargo".to_owned(),
            args: vec!["test".to_owned()],
            cwd: None,
            group: TaskGroup::Test { is_default: true },
            problem_matcher: ProblemMatcherKind::Rustc,
            source: TaskSource::Cargo,
            presentation: Default::default(),
        });
    }

    if let Ok(pkg_text) = fs::read_to_string(root.join("package.json"))
        && let Ok(pkg_val) = serde_json::from_str::<serde_json::Value>(&pkg_text)
        && let Some(scripts) = pkg_val.get("scripts").and_then(serde_json::Value::as_object)
    {
        let mut names: Vec<&String> = scripts.keys().collect();
        names.sort();
        for name in names {
            let group = if name == "build" {
                TaskGroup::Build { is_default: false }
            } else if name == "test" {
                TaskGroup::Test { is_default: false }
            } else {
                TaskGroup::None
            };
            tasks.push(TaskDefinition {
                label: format!("npm: {name}"),
                task_type: "npm".to_owned(),
                command: "npm".to_owned(),
                args: vec!["run".to_owned(), name.clone()],
                cwd: None,
                group,
                problem_matcher: ProblemMatcherKind::Tsc,
                source: TaskSource::Npm,
                presentation: Default::default(),
            });
        }
    }

    if let Ok(makefile) = fs::read_to_string(root.join("Makefile")) {
        for target in parse_makefile_targets(&makefile) {
            let group = if matches!(target.as_str(), "all" | "build") {
                TaskGroup::Build { is_default: false }
            } else if target == "test" {
                TaskGroup::Test { is_default: false }
            } else {
                TaskGroup::None
            };
            tasks.push(TaskDefinition {
                label: format!("make: {target}"),
                task_type: "make".to_owned(),
                command: "make".to_owned(),
                args: vec![target],
                cwd: None,
                group,
                problem_matcher: ProblemMatcherKind::Gcc,
                source: TaskSource::Make,
                presentation: Default::default(),
            });
        }
    }

    tasks
}

/// Returns the preferred build task (`tasks.json` default build first, then any build task).
#[must_use]
pub fn default_build_task(tasks: &[TaskDefinition]) -> Option<&TaskDefinition> {
    tasks
        .iter()
        .find(|t| {
            t.source == TaskSource::TasksJson
                && matches!(t.group, TaskGroup::Build { is_default: true })
        })
        .or_else(|| {
            tasks
                .iter()
                .find(|t| matches!(t.group, TaskGroup::Build { is_default: true }))
        })
        .or_else(|| {
            tasks
                .iter()
                .find(|t| matches!(t.group, TaskGroup::Build { .. }))
        })
        .or_else(|| tasks.first())
}

fn parse_makefile_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    for line in text.lines() {
        if line.starts_with(['\t', ' ', '#']) {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once(':') else {
            continue;
        };
        if rhs.starts_with('=') {
            continue;
        }
        let target = lhs.trim();
        if target.is_empty()
            || target.starts_with('.')
            || target.contains('%')
            || target.contains('=')
            || target.contains('$')
            || target.contains(' ')
        {
            continue;
        }
        if !targets.iter().any(|existing| existing == target) {
            targets.push(target.to_owned());
        }
    }
    targets
}

/// Stateful per-stream problem matcher supporting multi-line `rustc` diagnostics.
#[derive(Clone, Debug, Default)]
pub struct ProblemMatcherState {
    kind: ProblemMatcherKind,
    pending_rustc: Option<(TaskDiagnosticSeverity, String)>,
}

impl ProblemMatcherState {
    /// Creates a new matcher state configured for `kind`.
    #[must_use]
    pub const fn new(kind: ProblemMatcherKind) -> Self {
        Self {
            kind,
            pending_rustc: None,
        }
    }

    /// Feeds one output line and returns a structured [`TaskDiagnostic`] when matched.
    pub fn feed_line(&mut self, raw_line: &str) -> Option<TaskDiagnostic> {
        let line = raw_line.trim_end_matches(['\r', '\n']);

        if matches!(self.kind, ProblemMatcherKind::Rustc | ProblemMatcherKind::Auto) {
            if let Some(trimmed_arrow) = line.trim_start().strip_prefix("--> ")
                && let Some((sev, msg)) = self.pending_rustc.take()
                && let Some((path, l, c)) = parse_path_line_col(trimmed_arrow)
            {
                return Some(TaskDiagnostic {
                    rel_path: path,
                    line: l,
                    col: c,
                    severity: sev,
                    message: msg,
                });
            }
            if let Some(header) = parse_rustc_header(line) {
                self.pending_rustc = Some(header);
                return None;
            }
        }

        match_problem_line(self.kind, line)
    }
}

/// Matches a single compiler output line against `kind` (`rustc` short, `tsc`, or `gcc`/`clang`).
#[must_use]
pub fn match_problem_line(kind: ProblemMatcherKind, line: &str) -> Option<TaskDiagnostic> {
    let trimmed = line.trim_end_matches(['\r', '\n']);
    match kind {
        ProblemMatcherKind::Rustc => match_rustc_short(trimmed),
        ProblemMatcherKind::Tsc => match_tsc(trimmed),
        ProblemMatcherKind::Gcc => match_gcc(trimmed),
        ProblemMatcherKind::Auto => match_tsc(trimmed)
            .or_else(|| match_rustc_short(trimmed))
            .or_else(|| match_gcc(trimmed)),
    }
}

fn parse_rustc_header(line: &str) -> Option<(TaskDiagnosticSeverity, String)> {
    let trimmed = line.trim_start();
    if let Some(rest) = trimmed.strip_prefix("error")
        && (rest.starts_with(':') || rest.starts_with('['))
        && let Some((_, msg)) = rest.split_once(':')
    {
        let message = msg.trim();
        if !message.is_empty() && !message.starts_with("aborting due to") && !message.starts_with("could not compile") {
            let full = if rest.starts_with('[') {
                trimmed.to_owned()
            } else {
                message.to_owned()
            };
            return Some((TaskDiagnosticSeverity::Error, full));
        }
    }
    if let Some(rest) = trimmed.strip_prefix("warning:") {
        let message = rest.trim();
        if !message.is_empty() && !message.starts_with("generated ") {
            return Some((TaskDiagnosticSeverity::Warning, message.to_owned()));
        }
    }
    None
}

fn match_rustc_short(line: &str) -> Option<TaskDiagnostic> {
    // Format: `src/main.rs:12:5: error[E0308]: mismatched types`
    let (loc_part, msg_part) = line.split_once(": ")?;
    let (path, l, c) = parse_path_line_col(loc_part)?;
    let (sev, msg) = parse_severity_prefix(msg_part)?;
    Some(TaskDiagnostic {
        rel_path: path,
        line: l,
        col: c,
        severity: sev,
        message: msg,
    })
}

fn match_tsc(line: &str) -> Option<TaskDiagnostic> {
    let trimmed = line.trim();
    // Format 1: `src/app.ts(10,5): error TS2322: Type ...`
    if let Some((loc_part, msg_part)) = trimmed.split_once("): ")
        && let Some((path_str, coords)) = loc_part.rsplit_once('(')
        && let Some((l_str, c_str)) = coords.split_once(',')
        && let (Ok(l), Ok(c)) = (l_str.trim().parse::<u32>(), c_str.trim().parse::<u32>())
        && let Some((sev, msg)) = parse_severity_prefix(msg_part)
    {
        return Some(TaskDiagnostic {
            rel_path: PathBuf::from(path_str.trim()),
            line: l.max(1),
            col: c.max(1),
            severity: sev,
            message: msg,
        });
    }
    // Format 2: `src/app.ts:10:5 - error TS2322: Type ...`
    if let Some((loc_part, msg_part)) = trimmed.split_once(" - ")
        && let Some((path, l, c)) = parse_path_line_col(loc_part.trim())
        && let Some((sev, msg)) = parse_severity_prefix(msg_part)
    {
        return Some(TaskDiagnostic {
            rel_path: path,
            line: l,
            col: c,
            severity: sev,
            message: msg,
        });
    }
    None
}

fn match_gcc(line: &str) -> Option<TaskDiagnostic> {
    // Format: `src/foo.c:42:13: error: expected ';'`
    let trimmed = line.trim();
    let (loc_part, msg_part) = trimmed.split_once(": ")?;
    let (path, l, c) = parse_path_line_col(loc_part)?;
    let (sev, msg) = parse_severity_prefix(msg_part)?;
    Some(TaskDiagnostic {
        rel_path: path,
        line: l,
        col: c,
        severity: sev,
        message: msg,
    })
}

fn parse_path_line_col(loc: &str) -> Option<(PathBuf, u32, u32)> {
    let trimmed = loc.trim();
    let (prefix, col_str) = trimmed.rsplit_once(':')?;
    let col = col_str.parse::<u32>().ok()?.max(1);
    let (path_str, line_str) = prefix.rsplit_once(':')?;
    let line = line_str.parse::<u32>().ok()?.max(1);
    if path_str.is_empty() {
        return None;
    }
    Some((PathBuf::from(path_str), line, col))
}

fn parse_severity_prefix(text: &str) -> Option<(TaskDiagnosticSeverity, String)> {
    let t = text.trim();
    if let Some(rest) = t.strip_prefix("fatal error:") {
        return Some((TaskDiagnosticSeverity::Error, rest.trim().to_owned()));
    }
    if let Some(rest) = t.strip_prefix("error")
        && (rest.starts_with(':') || rest.starts_with('[') || rest.starts_with(" TS"))
    {
        let msg = if rest.starts_with('[') || rest.starts_with(" TS") {
            t.to_owned()
        } else {
            rest.strip_prefix(':')?.trim().to_owned()
        };
        return Some((TaskDiagnosticSeverity::Error, msg));
    }
    if let Some(rest) = t.strip_prefix("warning")
        && (rest.starts_with(':') || rest.starts_with(" TS"))
    {
        let msg = if rest.starts_with(" TS") {
            t.to_owned()
        } else {
            rest.strip_prefix(':')?.trim().to_owned()
        };
        return Some((TaskDiagnosticSeverity::Warning, msg));
    }
    if let Some(rest) = t.strip_prefix("note:") {
        return Some((TaskDiagnosticSeverity::Info, rest.trim().to_owned()));
    }
    None
}

/// Handle to a running (or recently completed) background task process.
pub struct TaskHandle {
    label: String,
    running: Arc<AtomicBool>,
    events: Arc<Mutex<VecDeque<TaskEvent>>>,
    child: Arc<Mutex<Option<Child>>>,
}

impl TaskHandle {
    /// Human-readable label of the task.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Returns `true` while the child process is still running.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    /// Drains queued [`TaskEvent`]s in FIFO order.
    pub fn drain_events(&self) -> Vec<TaskEvent> {
        self.events
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }

    /// Requests termination of the running task child process.
    pub fn cancel(&self) {
        if let Some(child) = self
            .child
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            let _ = child.kill();
        }
    }
}

/// Spawns workspace tasks on background threads without blocking the UI thread.
pub struct TaskRunner;

impl TaskRunner {
    /// Spawns `task` in `workspace_root` (stripping Windows `\\?\` prefixes) and wakes the UI
    /// whenever new output lines, diagnostics, or completion status arrive.
    #[must_use]
    pub fn spawn(
        task: &TaskDefinition,
        workspace_root: &Path,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> TaskHandle {
        let running = Arc::new(AtomicBool::new(true));
        let events = Arc::new(Mutex::new(VecDeque::new()));
        let child_slot: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
        let wake = Arc::new(wake);

        let clean_root = strip_windows_verbatim_prefix(workspace_root);
        let work_dir = task.cwd.as_ref().map_or_else(
            || clean_root.clone(),
            |cwd| {
                let clean = strip_windows_verbatim_prefix(cwd);
                if clean.is_absolute() {
                    clean
                } else {
                    clean_root.join(clean)
                }
            },
        );
        let clean_command = strip_windows_verbatim_prefix(Path::new(&task.command))
            .to_string_lossy()
            .into_owned();
        let clean_args: Vec<String> = task
            .args
            .iter()
            .map(|a| {
                strip_windows_verbatim_prefix(Path::new(a))
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        let command_line = if clean_args.is_empty() {
            clean_command.clone()
        } else {
            format!("{clean_command} {}", clean_args.join(" "))
        };
        let label = task.label.clone();
        let command = clean_command;
        let matcher_kind = task.problem_matcher;

        let handle = TaskHandle {
            label: label.clone(),
            running: Arc::clone(&running),
            events: Arc::clone(&events),
            child: Arc::clone(&child_slot),
        };

        let emit = |events: &Mutex<VecDeque<TaskEvent>>, wake: &(dyn Fn() + Send + Sync), ev| {
            events.lock().unwrap_or_else(|e| e.into_inner()).push_back(ev);
            wake();
        };

        emit(
            &events,
            &*wake,
            TaskEvent::Started {
                task_label: label,
                command_line,
            },
        );

        let _ = thread::Builder::new()
            .name("rscode-task-runner".into())
            .spawn(move || {
                let mut cmd = if clean_args.is_empty() && command.contains(' ') {
                    if cfg!(windows) {
                        let mut c = Command::new("cmd");
                        c.args(["/C", &command]);
                        c
                    } else {
                        let mut c = Command::new("sh");
                        c.args(["-c", &command]);
                        c
                    }
                } else {
                    let mut c = Command::new(&command);
                    c.args(&clean_args);
                    c
                };
                cmd.current_dir(&work_dir)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());

                let mut child = match cmd.spawn() {
                    Ok(c) => c,
                    Err(err) => {
                        running.store(false, Ordering::Release);
                        emit(
                            &events,
                            &*wake,
                            TaskEvent::Finished {
                                exit_code: None,
                                success: false,
                                error: Some(err.to_string()),
                            },
                        );
                        return;
                    }
                };

                let stdout = child.stdout.take();
                let stderr = child.stderr.take();
                *child_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);

                let out_thread = stdout.map(|out| {
                    let ev = Arc::clone(&events);
                    let w = Arc::clone(&wake);
                    thread::spawn(move || {
                        let mut matcher = ProblemMatcherState::new(matcher_kind);
                        for line in BufReader::new(out).lines().map_while(Result::ok) {
                            let diag = matcher.feed_line(&line);
                            let mut q = ev.lock().unwrap_or_else(|e| e.into_inner());
                            q.push_back(TaskEvent::OutputLine {
                                stream: TaskStream::Stdout,
                                line,
                            });
                            if let Some(d) = diag {
                                q.push_back(TaskEvent::Diagnostic(d));
                            }
                            drop(q);
                            w();
                        }
                    })
                });

                let err_thread = stderr.map(|err| {
                    let ev = Arc::clone(&events);
                    let w = Arc::clone(&wake);
                    thread::spawn(move || {
                        let mut matcher = ProblemMatcherState::new(matcher_kind);
                        for line in BufReader::new(err).lines().map_while(Result::ok) {
                            let diag = matcher.feed_line(&line);
                            let mut q = ev.lock().unwrap_or_else(|e| e.into_inner());
                            q.push_back(TaskEvent::OutputLine {
                                stream: TaskStream::Stderr,
                                line,
                            });
                            if let Some(d) = diag {
                                q.push_back(TaskEvent::Diagnostic(d));
                            }
                            drop(q);
                            w();
                        }
                    })
                });

                if let Some(t) = out_thread {
                    let _ = t.join();
                }
                if let Some(t) = err_thread {
                    let _ = t.join();
                }

                let status = child_slot
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                    .and_then(|mut c| c.wait().ok());
                let exit_code = status.and_then(|s| s.code());
                let success = status.is_some_and(|s| s.success());
                running.store(false, Ordering::Release);
                emit(
                    &events,
                    &*wake,
                    TaskEvent::Finished {
                        exit_code,
                        success,
                        error: None,
                    },
                );
            });

        handle
    }
}
