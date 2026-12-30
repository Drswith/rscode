//! CLI `<dir>`/`<file:line:col>` target parsing and JSONC `WorkspaceSession` persistence.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rscode_theme::strip_jsonc;
use serde::{Deserialize, Serialize};

/// Parsed positional CLI target supporting `<dir>`, `<file>`, `<file>:<line>`, and `<file>:<line>:<col>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliTarget {
    /// Resolved target path (joined against `cwd` when relative).
    pub path: PathBuf,
    /// Optional 1-based line number stripped from a trailing `:line` suffix.
    pub line: Option<u32>,
    /// Optional 1-based column number stripped from a trailing `:line:col` suffix.
    pub col: Option<u32>,
}

/// Parses a CLI positional argument into a [`CliTarget`].
///
/// If the literal path (preserving colons) already exists on disk, it is returned verbatim.
/// Otherwise, trailing `:line` or `:line:col` suffixes are parsed and stripped.
#[must_use]
pub fn parse_cli_target(raw: &Path, cwd: Option<&Path>) -> CliTarget {
    let resolved = match cwd {
        Some(base) if !raw.is_absolute() => base.join(raw),
        _ => raw.to_path_buf(),
    };
    if resolved.exists() {
        return CliTarget {
            path: resolved,
            line: None,
            col: None,
        };
    }

    let Some(s) = resolved.to_str() else {
        return CliTarget {
            path: resolved,
            line: None,
            col: None,
        };
    };

    // Preserve Windows drive prefixes such as `C:\...` or `C:/...`.
    let min_colon = if s.len() >= 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':' {
        2
    } else {
        0
    };

    if let Some(last_colon) = s.rfind(':')
        && last_colon > min_colon
    {
        let tail = &s[last_colon + 1..];
        if let Ok(first_num) = tail.parse::<u32>()
            && first_num > 0
        {
            let before_last = &s[..last_colon];
            if let Some(prev_colon) = before_last.rfind(':')
                && prev_colon > min_colon
            {
                let mid = &before_last[prev_colon + 1..];
                if let Ok(line_num) = mid.parse::<u32>()
                    && line_num > 0
                {
                    return CliTarget {
                        path: PathBuf::from(&before_last[..prev_colon]),
                        line: Some(line_num),
                        col: Some(first_num),
                    };
                }
            }
            return CliTarget {
                path: PathBuf::from(before_last),
                line: Some(first_num),
                col: None,
            };
        }
    }

    CliTarget {
        path: resolved,
        line: None,
        col: None,
    }
}

/// Serializable split orientation for [`SessionGroupNode::Split`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionSplitAxis {
    /// Side-by-side left/right split.
    Horizontal,
    /// Stacked top/bottom split.
    Vertical,
}

/// Serializable editor tab entry inside a [`SessionGroupNode::Leaf`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionTab {
    /// Workspace-relative or absolute file path.
    pub rel_path: PathBuf,
    /// Whether the tab is an italic preview tab.
    pub is_preview: bool,
    /// Fixed at the start of its group. Older sessions have no sticky tabs.
    #[serde(default)]
    pub is_sticky: bool,
    /// Saved 1-based cursor line.
    pub cursor_line: u32,
    /// Saved 1-based cursor column.
    pub cursor_col: u32,
}

/// Recursive editor group tree persisted inside [`WorkspaceSession`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SessionGroupNode {
    /// Leaf editor group holding open tabs.
    Leaf {
        /// Open tabs in display order.
        tabs: Vec<SessionTab>,
        /// Active tab index inside `tabs`.
        active_tab: usize,
        /// Older sessions have no lock field and open with unlocked groups.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        locked: bool,
    },
    /// Split node dividing space between `first` and `second`.
    Split {
        /// Split orientation.
        axis: SessionSplitAxis,
        /// Space fraction occupied by `first` (`0.15..=0.85`).
        ratio: f32,
        /// First child subtree.
        first: Box<SessionGroupNode>,
        /// Second child subtree.
        second: Box<SessionGroupNode>,
    },
}

fn default_window_size() -> (u32, u32) {
    (1280, 800)
}

fn default_color_theme() -> String {
    "Dark 2026".to_owned()
}

fn default_side_bar_visible() -> bool {
    true
}

fn default_side_bar_width() -> f32 {
    crate::sash::DEFAULT_SIDE_BAR_WIDTH
}

fn default_auxiliary_bar_width() -> f32 {
    crate::layout::DEFAULT_AUXILIARY_BAR_WIDTH
}

fn default_panel_height() -> f32 {
    crate::sash::DEFAULT_PANEL_HEIGHT
}

fn default_activity_view() -> String {
    "explorer".to_owned()
}

fn default_panel_tab() -> String {
    "terminal".to_owned()
}

fn default_editor_groups() -> SessionGroupNode {
    SessionGroupNode::Leaf {
        tabs: Vec::new(),
        active_tab: 0,
        locked: false,
    }
}

/// Full JSONC workspace session state persisted across restarts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSession {
    /// Saved window logical dimensions `(width, height)`.
    #[serde(default = "default_window_size")]
    pub window_size: (u32, u32),
    /// Active color theme ID.
    #[serde(default = "default_color_theme")]
    pub color_theme: String,
    /// Primary side bar visibility.
    #[serde(default = "default_side_bar_visible")]
    pub side_bar_visible: bool,
    /// Primary side bar width in logical pixels.
    #[serde(default = "default_side_bar_width")]
    pub side_bar_width: f32,
    /// Secondary/Auxiliary side bar visibility (`Cmd/Ctrl+Alt+B`).
    #[serde(default)]
    pub auxiliary_bar_visible: bool,
    /// Secondary/Auxiliary side bar width in logical pixels.
    #[serde(default = "default_auxiliary_bar_width")]
    pub auxiliary_bar_width: f32,
    /// Active Activity Bar viewlet (`"explorer"`, `"search"`, `"scm"`).
    #[serde(default = "default_activity_view")]
    pub activity_view: String,
    /// Bottom panel visibility.
    #[serde(default)]
    pub panel_visible: bool,
    /// Bottom panel height in logical pixels.
    #[serde(default = "default_panel_height")]
    pub panel_height: f32,
    /// Active bottom panel tab (`"problems"`, `"output"`, `"terminal"`).
    #[serde(default = "default_panel_tab")]
    pub panel_tab: String,
    /// Zen mode active flag.
    #[serde(default)]
    pub zen_mode: bool,
    /// Open workspace paths.
    #[serde(default)]
    pub workspace_paths: Vec<PathBuf>,
    /// Recursive editor split tree with open tabs and cursor positions.
    #[serde(default = "default_editor_groups")]
    pub editor_groups: SessionGroupNode,
    /// Zero-based leaf index of the focused editor group.
    #[serde(default)]
    pub active_group_index: usize,
    /// Relocated view container slot assignments, order, and active view per slot.
    #[serde(default)]
    pub view_containers: Option<crate::view_containers::ViewContainerRegistry>,
    /// Explorer accordion pane proportional height ratios keyed by pane id (`ADR-0005` Decision F).
    #[serde(default)]
    pub pane_ratios: BTreeMap<String, f32>,
    /// Explorer accordion pane expanded states keyed by pane id (`ADR-0005` Decision F).
    #[serde(default)]
    pub pane_expanded: BTreeMap<String, bool>,
    /// Explorer accordion pane visibility flags keyed by pane id (`ADR-0005` Decision F).
    #[serde(default)]
    pub pane_visible: BTreeMap<String, bool>,
    /// Persisted untitled multi-root workspace snapshot (`ADR-0005` Decision G).
    #[serde(default)]
    pub untitled_workspace: Option<rscode_workspace::UntitledWorkspaceSession>,
}

impl Default for WorkspaceSession {
    fn default() -> Self {
        Self {
            window_size: default_window_size(),
            color_theme: default_color_theme(),
            side_bar_visible: default_side_bar_visible(),
            side_bar_width: default_side_bar_width(),
            auxiliary_bar_visible: false,
            auxiliary_bar_width: default_auxiliary_bar_width(),
            activity_view: default_activity_view(),
            panel_visible: false,
            panel_height: default_panel_height(),
            panel_tab: default_panel_tab(),
            zen_mode: false,
            workspace_paths: Vec::new(),
            editor_groups: default_editor_groups(),
            active_group_index: 0,
            view_containers: None,
            pane_ratios: BTreeMap::new(),
            pane_expanded: BTreeMap::new(),
            pane_visible: BTreeMap::new(),
            untitled_workspace: None,
        }
    }
}

/// Resolves the default user session path:
/// `$XDG_CONFIG_HOME/rscode/session.jsonc` or `$HOME/.config/rscode/session.jsonc`.
#[must_use]
pub fn default_session_path() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("rscode").join("session.jsonc"));
    }
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("rscode")
                .join("session.jsonc")
        })
}

/// Reads and parses JSONC session text from `path`.
#[must_use]
pub fn load_session(path: &Path) -> Option<WorkspaceSession> {
    let raw = fs::read_to_string(path).ok()?;
    parse_session_jsonc(&raw).ok()
}

/// Parses JSONC session text into [`WorkspaceSession`].
pub fn parse_session_jsonc(raw: &str) -> Result<WorkspaceSession, serde_json::Error> {
    let stripped = strip_jsonc(raw);
    serde_json::from_str(&stripped)
}

/// Atomically persists `session` as JSONC to `path` via sibling temp file + rename.
pub fn save_session(path: &Path, session: &WorkspaceSession) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let json = serde_json::to_string_pretty(session)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    let payload = format!("// rscode workspace session (auto-saved on exit)\n{json}\n");
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("session.jsonc");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));

    fs::write(&tmp_path, payload)?;
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

/// Converts an absolute path to a workspace-relative path when inside `workspace_root`.
pub(crate) fn relativize_path(abs_path: &Path, workspace_root: Option<&Path>) -> PathBuf {
    if let Some(root) = workspace_root {
        if let Ok(rel) = abs_path.strip_prefix(root) {
            return rel.to_path_buf();
        }
        if let Ok(canon_root) = root.canonicalize() {
            if let Ok(canon_abs) = abs_path.canonicalize()
                && let Ok(rel) = canon_abs.strip_prefix(&canon_root)
            {
                return rel.to_path_buf();
            }
            if let Ok(rel) = abs_path.strip_prefix(&canon_root) {
                return rel.to_path_buf();
            }
        }
    }
    abs_path.to_path_buf()
}

/// Formats `relativize_path` as a lossy display string.
pub(crate) fn relativize_display_path(abs_path: &Path, workspace_root: Option<&Path>) -> String {
    relativize_path(abs_path, workspace_root)
        .to_string_lossy()
        .into_owned()
}

/// Reads the current Git branch name or detached HEAD short SHA once when a workspace opens.
pub(crate) fn read_git_branch(root: &Path) -> Option<String> {
    let git_entry = root.join(".git");
    let head_path = if git_entry.is_dir() {
        git_entry.join("HEAD")
    } else if git_entry.is_file() {
        let content = fs::read_to_string(&git_entry).ok()?;
        let gitdir = content.trim().strip_prefix("gitdir:")?.trim();
        let dir = Path::new(gitdir);
        let resolved = if dir.is_absolute() {
            dir.to_path_buf()
        } else {
            root.join(dir)
        };
        resolved.join("HEAD")
    } else {
        return None;
    };
    let head = fs::read_to_string(head_path).ok()?;
    let trimmed = head.trim();
    if let Some(branch) = trimmed.strip_prefix("ref: refs/heads/") {
        Some(branch.to_owned())
    } else if let Some(rest) = trimmed.strip_prefix("ref: ") {
        rest.rsplit('/').next().map(ToOwned::to_owned)
    } else if trimmed.len() >= 7 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(trimmed[..7].to_owned())
    } else {
        None
    }
}

pub(crate) fn activity_view_to_str(v: crate::ActivityView) -> &'static str {
    match v {
        crate::ActivityView::Explorer => "explorer",
        crate::ActivityView::Search => "search",
        crate::ActivityView::SourceControl => "scm",
        crate::ActivityView::Extensions => "extensions",
        crate::ActivityView::Debug => "debug",
    }
}

pub(crate) fn activity_view_from_str(s: &str) -> crate::ActivityView {
    match s {
        "search" => crate::ActivityView::Search,
        "scm" => crate::ActivityView::SourceControl,
        "extensions" => crate::ActivityView::Extensions,
        "debug" => crate::ActivityView::Debug,
        _ => crate::ActivityView::Explorer,
    }
}

pub(crate) fn panel_tab_to_str(t: crate::PanelTab) -> &'static str {
    match t {
        crate::PanelTab::Problems => "problems",
        crate::PanelTab::Output => "output",
        crate::PanelTab::DebugConsole => "debugConsole",
        crate::PanelTab::Terminal => "terminal",
    }
}

pub(crate) fn panel_tab_from_str(s: &str) -> crate::PanelTab {
    match s {
        "problems" => crate::PanelTab::Problems,
        "output" => crate::PanelTab::Output,
        "debugConsole" => crate::PanelTab::DebugConsole,
        _ => crate::PanelTab::Terminal,
    }
}

pub(crate) fn snapshot_group_node(
    node: &crate::editor_groups::EditorGroupNode,
    active_group_id: u64,
    leaf_counter: &mut usize,
    active_leaf_index: &mut usize,
) -> SessionGroupNode {
    use crate::editor_groups::{EditorGroupNode, SplitAxis};
    match node {
        EditorGroupNode::Leaf(group) => {
            if group.id == active_group_id {
                *active_leaf_index = *leaf_counter;
            }
            *leaf_counter += 1;
            // Live sessions have no file to reopen in a later process.
            let restorable = |tab: &&crate::EditorTab| !matches!(tab.kind, crate::TabKind::Terminal { .. });
            let active_tab = group.tabs.iter().take(group.active_tab).filter(restorable).count();
            let tabs: Vec<_> = group
                .tabs
                .iter()
                .filter(restorable)
                .map(|t| SessionTab {
                    rel_path: t.rel_path.clone(),
                    is_preview: t.is_preview,
                    is_sticky: t.is_sticky,
                    cursor_line: t.cursor_line,
                    cursor_col: t.cursor_col,
                })
                .collect();
            SessionGroupNode::Leaf {
                active_tab: active_tab.min(tabs.len().saturating_sub(1)),
                tabs,
                locked: group.is_locked,
            }
        }
        EditorGroupNode::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let s_axis = match axis {
                SplitAxis::Horizontal => SessionSplitAxis::Horizontal,
                SplitAxis::Vertical => SessionSplitAxis::Vertical,
            };
            let first = Box::new(snapshot_group_node(
                first,
                active_group_id,
                leaf_counter,
                active_leaf_index,
            ));
            let second = Box::new(snapshot_group_node(
                second,
                active_group_id,
                leaf_counter,
                active_leaf_index,
            ));
            SessionGroupNode::Split {
                axis: s_axis,
                ratio: *ratio,
                first,
                second,
            }
        }
    }
}

pub(crate) fn is_text_editing_shortcut(stroke: rscode_workspace::KeyStroke) -> bool {
    use rscode_workspace::{KeyMods, KeyToken};
    let mod_primary = stroke.mods.contains(KeyMods::CMD) || stroke.mods.contains(KeyMods::CTRL);
    if !mod_primary || stroke.mods.contains(KeyMods::SHIFT) || stroke.mods.contains(KeyMods::ALT) {
        return false;
    }
    matches!(
        stroke.key,
        KeyToken::Char('c' | 'x' | 'v' | 'z' | 'y' | 'a')
    )
}

pub(crate) fn is_editor_override_shortcut(stroke: rscode_workspace::KeyStroke) -> bool {
    use rscode_workspace::{KeyMods, KeyToken};
    let mod_primary = stroke.mods.contains(KeyMods::CMD) || stroke.mods.contains(KeyMods::CTRL);
    (mod_primary
        && matches!(
            stroke.key,
            KeyToken::Char('s' | 'd' | 'f' | 'h' | 'g' | '/' | 'z' | 'y' | 'a')
        ))
        || (mod_primary
            && stroke.mods.contains(KeyMods::SHIFT)
            && matches!(stroke.key, KeyToken::Char('x')))
        || (stroke.mods.contains(KeyMods::ALT) && matches!(stroke.key, KeyToken::Up | KeyToken::Down))
}

pub(crate) fn is_terminal_passthrough_shortcut(stroke: rscode_workspace::KeyStroke) -> bool {
    use rscode_workspace::{KeyMods, KeyToken};
    stroke.mods.contains(KeyMods::CTRL)
        && !stroke.mods.contains(KeyMods::CMD)
        && matches!(stroke.key, KeyToken::Char('d' | 'l' | 'z' | 'r' | 'u' | 'w'))
}

impl crate::WorkbenchApp {
    /// Captures a serializable [`WorkspaceSession`] snapshot of current layout, theme, tabs, and cursors.
    #[must_use]
    pub fn snapshot_session(&self) -> WorkspaceSession {
        let mut leaf_counter = 0_usize;
        let mut active_leaf_index = 0_usize;
        let editor_groups = snapshot_group_node(
            &self.editor_groups.root,
            self.editor_groups.active_group_id,
            &mut leaf_counter,
            &mut active_leaf_index,
        );
        let (pane_ratios, pane_expanded, pane_visible) = self.explorer_panes.to_session_maps();
        let untitled_workspace = if matches!(
            self.multi_root.workspace.mode(),
            rscode_workspace::WorkspaceMode::UntitledMultiRoot
        ) && self.multi_root.workspace.roots().len() >= 2
        {
            Some(self.multi_root.workspace.to_session_snapshot())
        } else {
            None
        };
        WorkspaceSession {
            window_size: self.window_size,
            color_theme: self.committed_theme_id.clone(),
            side_bar_visible: self.side_bar_visible,
            side_bar_width: self.side_bar_width,
            auxiliary_bar_visible: self.auxiliary_bar_visible,
            auxiliary_bar_width: self.auxiliary_bar_width,
            activity_view: activity_view_to_str(self.activity_view).to_owned(),
            panel_visible: self.panel_visible,
            panel_height: self.panel_height,
            panel_tab: panel_tab_to_str(self.panel_tab).to_owned(),
            zen_mode: self.zen_mode,
            workspace_paths: self.workspace_paths.clone(),
            editor_groups,
            active_group_index: active_leaf_index,
            view_containers: Some(self.view_containers.clone()),
            pane_ratios,
            pane_expanded,
            pane_visible,
            untitled_workspace,
        }
    }

    /// Atomically persists the current workbench session to `session_path` (if configured).
    pub fn save_session_now(&self) -> io::Result<()> {
        let Some(path) = self.session_path.as_deref() else {
            return Ok(());
        };
        save_session(path, &self.snapshot_session())
    }

    /// Creates an isolated desktop `WorkbenchApp` rooted under `user_data_dir` and/or
    /// `extensions_dir` so `settings.json`, `keybindings.json`, `session.jsonc`, `argv.json`,
    /// and extensions never leak from or pollute global user config directories.
    #[must_use]
    pub fn new_desktop_isolated(
        workspace_paths: Vec<PathBuf>,
        user_data_dir: Option<&Path>,
        extensions_dir: Option<&Path>,
        single_instance: Option<cpui_desktop::SingleInstance>,
    ) -> Self {
        let (settings_path, session_path, argv_path, default_ext_dir) =
            if let Some(dir) = user_data_dir {
                let user_dir = dir.join("User");
                (
                    Some(user_dir.join("settings.json")),
                    Some(user_dir.join("session.jsonc")),
                    Some(dir.join("argv.json")),
                    Some(dir.join("extensions")),
                )
            } else {
                (
                    crate::settings::default_settings_path(),
                    default_session_path(),
                    None,
                    None,
                )
            };
        let mut app = Self::with_options(
            workspace_paths,
            rscode_workspace::Platform::host(),
            settings_path,
            session_path,
            true,
        );
        if let Some(argv) = argv_path {
            app.set_argv_path(Some(argv));
        }
        if let Some(ext) = extensions_dir.map(Path::to_path_buf).or(default_ext_dir) {
            app.set_extensions_dir(ext);
        }
        app.single_instance = single_instance;
        app
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_desktop_app_scopes_config_and_extensions_under_temp_dirs() {
        let base = std::env::temp_dir().join(format!("rscode-iso-test-{}", std::process::id()));
        let user_data = base.join("user-data");
        let ext_dir = base.join("exts");
        let app = crate::WorkbenchApp::new_desktop_isolated(
            Vec::new(),
            Some(&user_data),
            Some(&ext_dir),
            None,
        );
        assert_eq!(
            app.settings_path.as_deref(),
            Some(user_data.join("User").join("settings.json").as_path())
        );
        assert_eq!(
            app.keybindings_path.as_deref(),
            Some(user_data.join("User").join("keybindings.json").as_path())
        );
        assert_eq!(
            app.session_path.as_deref(),
            Some(user_data.join("User").join("session.jsonc").as_path())
        );
        assert_eq!(app.argv_path(), Some(user_data.join("argv.json").as_path()));
        assert_eq!(app.extensions_registry_dir(), ext_dir);

        let default_ext_app =
            crate::WorkbenchApp::new_desktop_isolated(Vec::new(), Some(&user_data), None, None);
        assert_eq!(
            default_ext_app.extensions_registry_dir(),
            user_data.join("extensions")
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn parses_cli_targets_with_line_and_col() {
        let t = parse_cli_target(Path::new("/tmp/nonexistent_rscode_alpha.rs:12:5"), None);
        assert_eq!(t.path, PathBuf::from("/tmp/nonexistent_rscode_alpha.rs"));
        assert_eq!((t.line, t.col), (Some(12), Some(5)));

        let t2 = parse_cli_target(Path::new("src/main.rs:42"), Some(Path::new("/repo")));
        assert_eq!(t2.path, PathBuf::from("/repo/src/main.rs"));
        assert_eq!((t2.line, t2.col), (Some(42), None));

        // Literal path containing `:` that exists on disk is preserved verbatim.
        // NTFS forbids `:` inside filenames, so only run this filesystem check off Windows.
        #[cfg(not(windows))]
        {
            let dir = std::env::temp_dir().join(format!("rscode-cli-colon-{}", std::process::id()));
            let _ = fs::create_dir_all(&dir);
            let literal = dir.join("note:12:3");
            fs::write(&literal, "ok").unwrap();
            let t3 = parse_cli_target(&literal, None);
            assert_eq!(t3.path, literal);
            assert_eq!((t3.line, t3.col), (None, None));
            let _ = fs::remove_dir_all(&dir);
        }
    }
}
