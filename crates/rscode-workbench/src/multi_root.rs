//! Workbench multi-root workspace state, tab disambiguation, multi-repo SCM routing,
//! `LspSupervisor::change_workspace_folders` hot-reload, and untitled close prompt
//! (`ADR-0005` Decision G, `DRS-330`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rscode_workspace::{
    MultiRootError, MultiRootGitAggregator, MultiRootSearchJobHandle,
    MultiRootWorkspace, RootId, SearchMatch, WorkspaceIndex, WorkspaceMode,
    strip_windows_verbatim_prefix,
};
use serde_json::{Map, Value};

use crate::read_git_branch;

use crate::WorkbenchApp;
use crate::scm_view::ScmAction;
use crate::settings_editor::SettingsScopeTab;

/// Action emitted by the untitled multi-root close confirmation modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UntitledCloseAction {
    /// No button pressed this frame.
    None,
    /// Save as `.code-workspace` (triggers save flow).
    SaveWorkspaceAs,
    /// Keep untitled workspace snapshot for the next session and close window.
    KeepForNextSession,
    /// Discard untitled multi-root changes and close window.
    DiscardAndClose,
    /// Cancel closing and remain in the workbench.
    Cancel,
}

/// Multi-root runtime state embedded inside [`WorkbenchApp`].
pub struct MultiRootUiState {
    /// Core headless workspace container (`SingleFolder`, `UntitledMultiRoot`, `WorkspaceFile`).
    pub workspace: MultiRootWorkspace,
    /// Multi-repository background Git aggregator (created when `>= 2` roots are active).
    pub git_aggregator: Option<MultiRootGitAggregator>,
    /// Per-root collapse/expand state for Explorer's multi-root tree.
    pub expanded_roots: HashMap<RootId, bool>,
    /// Active root selected inside the `Settings Editor` `Folder` scope tab.
    pub active_settings_folder_root: Option<RootId>,
    /// Active multi-root streaming search job handle.
    pub search_job: Option<MultiRootSearchJobHandle>,
    /// Maps `EditorTab.id` -> owning `RootId` for exact basename disambiguation.
    pub tab_owners: HashMap<u64, RootId>,
    /// Per-root cached raw JSONC text for `Folder` settings layer.
    pub folder_settings_jsonc: HashMap<RootId, String>,
    /// Per-root cached parsed JSONC map for `Folder` settings layer.
    pub folder_settings_raw: HashMap<RootId, Map<String, Value>>,
    /// Whether the untitled multi-root close confirmation modal is currently visible.
    pub pending_untitled_close_prompt: bool,
    /// One-shot bypass flag set after user chooses Keep or Discard.
    pub allow_close_without_prompt: bool,
    /// Active root drag source index during Explorer drag-reorder.
    pub drag_root_id: Option<RootId>,
    /// Whether `Settings Editor` is running in a multi-root context (enables `Folder` tab).
    pub last_settings_multi_root: bool,
}

impl Default for MultiRootUiState {
    fn default() -> Self {
        Self {
            workspace: MultiRootWorkspace::empty(),
            git_aggregator: None,
            expanded_roots: HashMap::new(),
            active_settings_folder_root: None,
            search_job: None,
            tab_owners: HashMap::new(),
            folder_settings_jsonc: HashMap::new(),
            folder_settings_raw: HashMap::new(),
            pending_untitled_close_prompt: false,
            allow_close_without_prompt: false,
            drag_root_id: None,
            last_settings_multi_root: false,
        }
    }
}

impl MultiRootUiState {
    /// Returns whether `root_id` is expanded in Explorer (defaults to `true`).
    #[must_use]
    pub fn is_root_expanded(&self, root_id: RootId) -> bool {
        self.expanded_roots.get(&root_id).copied().unwrap_or(true)
    }

    /// Toggles collapse/expand state for `root_id` in Explorer.
    pub fn toggle_root_expanded(&mut self, root_id: RootId) {
        let cur = self.is_root_expanded(root_id);
        self.expanded_roots.insert(root_id, !cur);
    }

    /// Ensures the internal workspace mirrors a single-folder root when `workspace_index` is set.
    pub fn ensure_synced_single_folder(&mut self, root: &Path) {
        if self.workspace.roots().is_empty() && !matches!(self.workspace.mode(), WorkspaceMode::WorkspaceFile(_)) {
            let clean = strip_windows_verbatim_prefix(root);
            self.workspace = MultiRootWorkspace::single_folder(clean);
            if let Some(first) = self.workspace.roots().first() {
                self.expanded_roots.insert(first.id, true);
                self.active_settings_folder_root = Some(first.id);
            }
        }
    }

    /// Returns cached `(root_id, display_name)` pairs for the Settings Editor `Folder` picker.
    #[must_use]
    pub fn folder_choices(&self) -> Vec<(RootId, String)> {
        self.workspace
            .roots()
            .iter()
            .map(|r| (r.id, r.display_name.clone()))
            .collect()
    }
}

impl WorkbenchApp {
    /// Returns the headless [`MultiRootWorkspace`] backing this window.
    #[must_use]
    pub fn multi_root(&self) -> &MultiRootWorkspace {
        &self.multi_root.workspace
    }

    /// Returns `true` when operating in multi-root mode (`UntitledMultiRoot` or `WorkspaceFile`).
    #[must_use]
    pub fn is_multi_root_mode(&self) -> bool {
        self.multi_root.workspace.is_multi_root_mode()
    }

    /// Writes the Explorer section title into a stack buffer with zero heap allocations.
    pub(crate) fn write_explorer_workspace_header<'a>(&self, buf: &'a mut [u8; 64]) -> &'a str {
        match self.multi_root.workspace.mode() {
            WorkspaceMode::WorkspaceFile(path) => {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("WORKSPACE");
                let suffix = b" (WORKSPACE)";
                let mut n = 0_usize;
                for b in stem.bytes() {
                    if n + suffix.len() >= buf.len() {
                        break;
                    }
                    buf[n] = b.to_ascii_uppercase();
                    n += 1;
                }
                let take = suffix.len().min(buf.len() - n);
                buf[n..n + take].copy_from_slice(&suffix[..take]);
                n += take;
                std::str::from_utf8(&buf[..n]).unwrap_or("FOLDERS")
            }
            WorkspaceMode::UntitledMultiRoot if self.multi_root.workspace.roots().len() >= 2 => {
                "UNTITLED WORKSPACE"
            }
            _ => {
                let name = self
                    .workspace_index
                    .as_ref()
                    .and_then(|idx| idx.root().file_name())
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("FOLDERS");
                let mut end = name.len().min(buf.len());
                while !name.is_char_boundary(end) {
                    end -= 1;
                }
                buf[..end].copy_from_slice(&name.as_bytes()[..end]);
                std::str::from_utf8(&buf[..end]).unwrap_or("FOLDERS")
            }
        }
    }

    /// Returns the Explorer section title: `<NAME> (WORKSPACE)`, `UNTITLED WORKSPACE`, or folder basename.
    #[must_use]
    pub fn explorer_workspace_header(&self) -> String {
        let mut buf = [0u8; 64];
        self.write_explorer_workspace_header(&mut buf).to_owned()
    }

    /// Appends a root folder (promoting `SingleFolder -> UntitledMultiRoot` on 2nd folder),
    /// syncs `MultiRootGitAggregator`, and hot-notifies `LspSupervisor` with zero restart.
    pub fn add_root_folder(&mut self, root_path: PathBuf, name: Option<String>) -> RootId {
        if let Some(existing) = self.workspace_index.as_ref() {
            let existing_root = existing.root().to_path_buf();
            self.multi_root.ensure_synced_single_folder(&existing_root);
            if let Some(first_id) = self.multi_root.workspace.roots().first().map(|r| r.id)
                && self.multi_root.workspace.roots()[0].index.is_none()
                && let Ok(idx) = WorkspaceIndex::open(existing_root, self.make_wake_cb())
            {
                self.multi_root.workspace.set_root_index(first_id, idx);
            }
        }

        let clean = strip_windows_verbatim_prefix(&root_path);
        let prev_ids: HashSet<RootId> = self.multi_root.workspace.roots().iter().map(|r| r.id).collect();
        let root_id = self.multi_root.workspace.add_folder(clean.clone(), name);
        let is_new = !prev_ids.contains(&root_id);

        self.multi_root.expanded_roots.entry(root_id).or_insert(true);
        if self.multi_root.active_settings_folder_root.is_none() {
            self.multi_root.active_settings_folder_root = Some(root_id);
        }

        if clean.is_dir()
            && self.multi_root.workspace.root(root_id).is_some_and(|r| r.index.is_none())
            && let Ok(idx) = WorkspaceIndex::open(clean.clone(), self.make_wake_cb())
        {
            self.multi_root.workspace.set_root_index(root_id, idx);
        }

        if self.workspace_index.is_none() && clean.is_dir()
            && let Ok(idx) = WorkspaceIndex::open(clean.clone(), self.make_wake_cb())
        {
            self.workspace_index = Some(idx);
        }

        self.sync_workspace_paths_from_multi_root();
        self.sync_multi_root_git_and_scm();
        self.sync_settings_editor_multi_root_meta();
        self.disambiguate_tab_titles();

        if is_new && let Some(sup) = &self.lsp_supervisor {
            sup.change_workspace_folders(vec![clean], Vec::new());
        }
        root_id
    }

    /// Removes a root folder from the workspace and emits `workspace/didChangeWorkspaceFolders`.
    pub fn remove_root_folder(&mut self, id: RootId) -> bool {
        let Some(removed) = self.multi_root.workspace.remove_folder(id) else {
            return false;
        };
        self.multi_root.expanded_roots.remove(&id);
        self.multi_root.folder_settings_jsonc.remove(&id);
        self.multi_root.folder_settings_raw.remove(&id);
        if self.multi_root.active_settings_folder_root == Some(id) {
            self.multi_root.active_settings_folder_root =
                self.multi_root.workspace.roots().first().map(|r| r.id);
        }

        self.sync_workspace_paths_from_multi_root();
        self.sync_multi_root_git_and_scm();
        self.sync_settings_editor_multi_root_meta();
        self.disambiguate_tab_titles();

        if let Some(sup) = &self.lsp_supervisor {
            sup.change_workspace_folders(Vec::new(), vec![removed.root_path]);
        }
        true
    }

    /// Validates and reorders root folders in Explorer and `.code-workspace`.
    pub fn reorder_root_folders(&mut self, ordered_ids: &[RootId]) -> Result<(), MultiRootError> {
        self.multi_root.workspace.reorder_folders(ordered_ids)?;
        self.sync_workspace_paths_from_multi_root();
        self.sync_multi_root_git_and_scm();
        Ok(())
    }

    /// Moves root `id` to position `target_index` (for Explorer drag-reorder).
    pub fn move_root_folder(&mut self, id: RootId, target_index: usize) -> Result<(), MultiRootError> {
        let mut ids: Vec<RootId> = self.multi_root.workspace.roots().iter().map(|r| r.id).collect();
        let Some(from) = ids.iter().position(|&x| x == id) else {
            return Ok(());
        };
        let to = target_index.min(ids.len().saturating_sub(1));
        if from == to {
            return Ok(());
        }
        let item = ids.remove(from);
        ids.insert(to, item);
        self.reorder_root_folders(&ids)
    }

    /// Loads a `.code-workspace` JSONC file, mounts all roots, syncs Git/LSP, and refreshes tabs.
    pub fn open_workspace_file(&mut self, path: &Path) -> Result<(), MultiRootError> {
        let prev_paths: Vec<PathBuf> = self
            .multi_root
            .workspace
            .roots()
            .iter()
            .map(|r| r.root_path.clone())
            .collect();
        let mut ws = MultiRootWorkspace::from_workspace_file(path)?;
        let root_specs: Vec<(RootId, PathBuf)> = ws
            .roots()
            .iter()
            .map(|r| (r.id, r.root_path.clone()))
            .collect();
        for (id, root_path) in &root_specs {
            if root_path.is_dir()
                && let Ok(idx) = WorkspaceIndex::open(root_path.clone(), self.make_wake_cb())
            {
                ws.set_root_index(*id, idx);
            }
        }
        if let Some((_, first_path)) = root_specs.first()
            && first_path.is_dir()
            && let Ok(idx) = WorkspaceIndex::open(first_path.clone(), self.make_wake_cb())
        {
            self.git_branch = read_git_branch(idx.root());
            self.workspace_index = Some(idx);
        }

        self.multi_root.workspace = ws;
        self.multi_root.expanded_roots.clear();
        for (id, _) in &root_specs {
            self.multi_root.expanded_roots.insert(*id, true);
        }
        self.multi_root.active_settings_folder_root = root_specs.first().map(|(id, _)| *id);
        self.multi_root.pending_untitled_close_prompt = false;

        self.sync_workspace_paths_from_multi_root();
        self.sync_multi_root_git_and_scm();
        self.sync_settings_editor_multi_root_meta();
        self.disambiguate_tab_titles();

        if let Some(sup) = &self.lsp_supervisor {
            let next_paths: Vec<PathBuf> = root_specs.into_iter().map(|(_, p)| p).collect();
            sup.change_workspace_folders(next_paths, prev_paths);
        }
        Ok(())
    }

    /// Saves the active workspace to `dest` as a portable lossless `.code-workspace` file.
    pub fn save_workspace_as(&mut self, dest: &Path) -> Result<String, MultiRootError> {
        let out = self.multi_root.workspace.save_workspace_as(dest)?;
        self.multi_root.pending_untitled_close_prompt = false;
        self.lsp_status_message = Some(format!(
            "Saved workspace: {}",
            dest.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("workspace.code-workspace")
        ));
        Ok(out)
    }

    /// Opens the backing `.code-workspace` configuration file in an editor tab, if present.
    pub fn open_workspace_config_file(&mut self) -> bool {
        let path = match self.multi_root.workspace.mode() {
            WorkspaceMode::WorkspaceFile(p) => p.clone(),
            _ => {
                self.lsp_status_message =
                    Some("No .code-workspace file — use Save Workspace As...".to_owned());
                return false;
            }
        };
        self.open_file(&path, false)
    }

    /// Opens a file owned by `root_id`, records tab ownership, and disambiguates tab titles.
    pub fn open_file_in_root(&mut self, root_id: RootId, rel_path: &Path, preview: bool) -> bool {
        let Some(root_path) = self
            .multi_root
            .workspace
            .root(root_id)
            .map(|r| r.root_path.clone())
        else {
            return false;
        };
        let target = if rel_path.is_absolute() {
            strip_windows_verbatim_prefix(rel_path)
        } else {
            strip_windows_verbatim_prefix(&root_path.join(rel_path))
        };
        let opened = self.open_file(&target, preview);
        if opened
            && let Some(tab) = self.editor_groups.active_group().and_then(|g| g.active_tab_ref())
        {
            self.multi_root.tab_owners.insert(tab.id, root_id);
        }
        self.disambiguate_tab_titles();
        opened
    }

    /// Appends the owning root folder name to tab titles whenever two open tabs from different
    /// roots share the same filename basename (e.g. `lib.rs — alpha`, `lib.rs — beta`).
    pub fn disambiguate_tab_titles(&mut self) {
        let mut counts: HashMap<String, HashSet<Option<RootId>>> = HashMap::new();
        let mut leaf_ids = Vec::new();
        self.editor_groups.root.collect_leaf_ids(&mut leaf_ids);

        // Pass 1: infer ownership & count distinct roots per basename.
        let mut inferred: HashMap<u64, RootId> = HashMap::new();
        for &gid in &leaf_ids {
            if let Some(group) = self.editor_groups.root.find_group(gid) {
                for tab in &group.tabs {
                    let owner = self.multi_root.tab_owners.get(&tab.id).copied().or_else(|| {
                        self.multi_root
                            .workspace
                            .owner_root_for_path(&tab.rel_path)
                            .map(|r| r.id)
                    });
                    if let Some(rid) = owner {
                        inferred.insert(tab.id, rid);
                    }
                    let base = tab
                        .rel_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(&tab.title)
                        .to_owned();
                    counts.entry(base).or_default().insert(owner);
                }
            }
        }
        for (tid, rid) in inferred {
            self.multi_root.tab_owners.entry(tid).or_insert(rid);
        }

        // Pass 2: rewrite titles to `basename — root_name` on cross-root collisions.
        for &gid in &leaf_ids {
            if let Some(group) = self.editor_groups.root.find_group_mut(gid) {
                for tab in &mut group.tabs {
                    if !matches!(tab.kind, crate::editor_groups::TabKind::Text) {
                        continue;
                    }
                    let Some(base) = tab.rel_path.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    let collides = counts.get(base).is_some_and(|owners| owners.len() > 1);
                    if collides
                        && let Some(rid) = self.multi_root.tab_owners.get(&tab.id)
                        && let Some(label) = self.multi_root.workspace.display_name_for_root(*rid)
                    {
                        tab.title = format!("{base} — {label}");
                    } else if tab.title != base && !collides && tab.title.contains(" — ") {
                        tab.title = base.to_owned();
                    }
                }
            }
        }
    }

    /// Returns `true` when closing the window should prompt about unsaved `UNTITLED WORKSPACE`.
    #[must_use]
    pub fn should_prompt_untitled_workspace_close(&self) -> bool {
        !self.multi_root.allow_close_without_prompt
            && matches!(self.multi_root.workspace.mode(), WorkspaceMode::UntitledMultiRoot)
            && self.multi_root.workspace.is_dirty()
            && self.multi_root.workspace.roots().len() >= 2
    }

    /// Syncs `workspace_paths` from ordered `MultiRootWorkspace` roots.
    pub(crate) fn sync_workspace_paths_from_multi_root(&mut self) {
        self.workspace_paths = self
            .multi_root
            .workspace
            .roots()
            .iter()
            .map(|r| r.root_path.clone())
            .collect();
    }

    /// Ensures `MultiRootGitAggregator` tracks all `.git`-bearing roots and updates `scm_view`.
    pub(crate) fn sync_multi_root_git_and_scm(&mut self) {
        if self.multi_root.workspace.roots().len() < 2 {
            self.scm_view.repo_entries.clear();
            return;
        }
        let wake = self.make_wake_cb();
        let agg = self
            .multi_root
            .git_aggregator
            .get_or_insert_with(|| MultiRootGitAggregator::new(wake));
        agg.sync_roots(&mut self.multi_root.workspace);
        agg.refresh_all();
        self.push_multi_root_repos_to_scm_view();
    }

    /// Non-blockingly polls `MultiRootGitAggregator` and updates `scm_view`.
    pub(crate) fn poll_multi_root_git(&mut self) {
        let changed = if let Some(agg) = &mut self.multi_root.git_aggregator {
            agg.poll(&mut self.multi_root.workspace)
        } else {
            return;
        };
        if !changed.is_empty() {
            self.push_multi_root_repos_to_scm_view();
        }
    }

    fn push_multi_root_repos_to_scm_view(&mut self) {
        let repo_ids: HashSet<RootId> = self
            .multi_root
            .git_aggregator
            .as_ref()
            .map(|a| a.repo_root_ids().into_iter().collect())
            .unwrap_or_default();
        let incoming: Vec<(RootId, String, Option<rscode_workspace::GitScmSnapshot>)> = self
            .multi_root
            .workspace
            .roots()
            .iter()
            .filter(|r| repo_ids.contains(&r.id))
            .map(|r| {
                let snap = r.git_state.as_ref().and_then(|s| s.snapshot.clone());
                (r.id, r.display_name.clone(), snap)
            })
            .collect();
        self.scm_view.sync_multi_repos(incoming);
    }

    /// Handles multi-repo `ScmAction` variants routed to `MultiRootGitAggregator`.
    pub(crate) fn handle_multi_root_scm_action(&mut self, action: &ScmAction) -> bool {
        let Some(agg) = &self.multi_root.git_aggregator else {
            return false;
        };
        match action {
            ScmAction::RefreshRepo(rid) => {
                agg.refresh_root(*rid);
                true
            }
            ScmAction::StageAllRepo(rid) => {
                if let Some(w) = agg.worker(*rid) {
                    w.stage_all();
                }
                true
            }
            ScmAction::UnstageAllRepo(rid) => {
                if let Some(w) = agg.worker(*rid) {
                    w.unstage_all();
                }
                true
            }
            ScmAction::StageFileRepo { root_id, rel_path } => {
                if let Some(w) = agg.worker(*root_id) {
                    w.stage_file(rel_path.clone());
                }
                true
            }
            ScmAction::UnstageFileRepo { root_id, rel_path } => {
                if let Some(w) = agg.worker(*root_id) {
                    w.unstage_file(rel_path.clone());
                }
                true
            }
            ScmAction::CommitRepo(rid) => {
                let msg = self
                    .scm_view
                    .repo_entries
                    .iter_mut()
                    .find(|e| e.root_id == *rid)
                    .map(|e| std::mem::take(&mut e.commit_message))
                    .unwrap_or_default();
                let trimmed = msg.trim();
                if !trimmed.is_empty()
                    && let Some(w) = agg.worker(*rid)
                {
                    w.commit(trimmed.to_owned());
                }
                true
            }
            ScmAction::OpenFileRepo { root_id, rel_path } => {
                let _ = self.open_file_in_root(*root_id, rel_path, false);
                true
            }
            ScmAction::OpenDiffRepo {
                root_id,
                rel_path,
                staged,
            } => {
                let _ = self.open_file_in_root(*root_id, rel_path, true);
                let _ = staged;
                true
            }
            _ => false,
        }
    }

    /// Pushes multi-root folder list & active mode into `SettingsEditorState`.
    pub(crate) fn sync_settings_editor_multi_root_meta(&mut self) {
        let is_multi = self.multi_root.workspace.is_multi_root_mode();
        let choices = self.multi_root.folder_choices();
        self.settings_editor.multi_root_mode = is_multi;
        self.settings_editor.folder_choices = choices;
        if self.settings_editor.active_folder_root.is_none() {
            self.settings_editor.active_folder_root =
                self.multi_root.workspace.roots().first().map(|r| r.id);
        }
        if !is_multi && self.settings_editor.scope_tab == SettingsScopeTab::Folder {
            self.settings_editor.scope_tab = SettingsScopeTab::Workspace;
        }
        self.settings_editor.mark_dirty();
    }

    /// Non-blockingly drains matches from the active multi-root streaming search job.
    pub(crate) fn poll_multi_root_search(&mut self) {
        let (batch, finished) = match &self.multi_root.search_job {
            Some(job) => (job.drain(), job.is_finished()),
            None => return,
        };
        if !batch.is_empty() {
            let mut converted = Vec::with_capacity(batch.len());
            for m in batch {
                let abs = self
                    .multi_root
                    .workspace
                    .root(m.root_id)
                    .map(|r| r.root_path.join(&m.rel_path))
                    .unwrap_or_else(|| m.rel_path.clone());
                self.search_view
                    .multi_root_labels
                    .entry(abs.clone())
                    .or_insert_with(|| format!("{} • {}", m.display_name, m.rel_path.display()));
                converted.push(SearchMatch {
                    match_id: m.match_id,
                    rel_path: abs,
                    line: m.line,
                    byte_col: m.byte_col,
                    match_len: m.match_len,
                    line_text: m.line_text,
                });
            }
            self.search_view.results.ingest(converted);
        }
        if finished {
            self.multi_root.search_job = None;
        }
    }
}
