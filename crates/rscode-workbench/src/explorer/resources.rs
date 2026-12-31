//! File transfers, Quick Look and folder pickers run outside the workbench render pass.
mod compare;
mod dropped;
mod editor;
mod rename;
mod roots;
#[cfg(target_os = "macos")]
mod trash;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use crate::WorkbenchApp;
use crate::notifications::{NotificationProgress, NotificationSeverity, NotificationSource};
use rscode_workspace::{MultiRootGitAggregator, MultiRootWorkspace, WorkspaceIndex};

pub(crate) struct Job {
    root: PathBuf,
    pub(crate) before_watch: bool,
    result: Receiver<Result<Outcome, String>>,
}

enum Outcome {
    Compared(Box<crate::DiffTabState>),
    FileDropped(dropped::FileDrop, Box<rscode_core::TextBuffer>),
    Done,
    EditorLoaded(
        crate::quick_input::EditorPicker,
        Box<rscode_core::TextBuffer>,
        bool,
    ),
    Notice(String),
    Confirmed(Transfer),
    Moved(PathBuf),
    Rename(Result<(PathBuf, PathBuf), String>),
    #[cfg(target_os = "macos")]
    TrashConfirmed(trash::Request),
    #[cfg(target_os = "macos")]
    Trashed(PathBuf),
    Add(Box<(MultiRootWorkspace, MultiRootGitAggregator)>),
    Append(Vec<PathBuf>, Box<WorkspaceIndex>),
    Created(rscode_workspace::RootId, PathBuf, Box<rscode_core::TextBuffer>),
    Remove,
}

impl WorkbenchApp {
    fn explorer_notice(&mut self, severity: NotificationSeverity, text: String) {
        self.notifications.push(
            severity,
            text,
            NotificationSource::System("Explorer".into()),
            NotificationProgress::None,
            Vec::new(),
            Vec::new(),
            false,
            None,
        );
    }

    fn explorer_job(
        &mut self,
        work: impl FnOnce(&Path) -> Result<Outcome, String> + Send + 'static,
    ) {
        let Some(index) = &self.workspace_index else {
            self.explorer_notice(
                NotificationSeverity::Info,
                "Open a workspace folder first.".into(),
            );
            return;
        };
        self.explorer_job_at(index.root().to_owned(), false, work);
    }

    fn explorer_job_at(
        &mut self,
        root: PathBuf,
        before_watch: bool,
        work: impl FnOnce(&Path) -> Result<Outcome, String> + Send + 'static,
    ) {
        if self.multi_root.explorer_job.is_some() {
            self.explorer_notice(
                NotificationSeverity::Info,
                "Another Explorer operation is still open.".into(),
            );
            return;
        }
        let target = root.clone();
        let wake = self.make_wake_cb();
        let (tx, result) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("explorer-resource".into())
            .spawn(move || {
                let _ = tx.send(work(&target));
                wake();
            }) {
            Ok(_) => self.multi_root.explorer_job = Some(Job { root, result, before_watch }),
            Err(e) => self.explorer_notice(NotificationSeverity::Error, e.to_string()),
        }
    }

    pub(crate) fn poll_explorer_job(&mut self) {
        let Some(job) = self.multi_root.explorer_job.as_ref() else {
            return;
        };
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Explorer worker stopped.".into()),
        };
        let same_root = self
            .workspace_index
            .as_ref()
            .is_some_and(|idx| idx.root() == job.root)
            && self
                .multi_root
                .workspace
                .roots()
                .iter()
                .all(|r| r.root_path == job.root);
        self.multi_root.explorer_job = None;
        match result {
            Err(error) => self.explorer_notice(NotificationSeverity::Error, error),
            Ok(Outcome::Notice(text)) => self.explorer_notice(NotificationSeverity::Info, text),
            Ok(Outcome::Done) => {}
            Ok(Outcome::FileDropped(drop, buffer)) => self.finish_editor_drop(drop, Some(*buffer)),
            Ok(Outcome::EditorLoaded(target, buffer, preview)) => {
                self.finish_editor_picker(target, Some(*buffer), preview);
            }
            Ok(Outcome::Created(id, path, buffer)) => {
                if let Some(root) = self.multi_root.workspace.root(id)
                    && path.parent() == Some(root.root_path.as_path())
                {
                    let buf_id = self.cache_loaded_document(&path, *buffer);
                    let opened = self.show_loaded_document(&path, buf_id, false, true);
                    self.record_root_tab(id, opened);
                }
            }
            Ok(Outcome::Append(paths, index)) => {
                if self.workspace_paths == paths {
                    let added = index.root().to_owned();
                    let id = self.multi_root.workspace.add_folder(added.clone(), None);
                    self.multi_root.workspace.set_root_index(id, *index);
                    self.sync_added_root(added, true);
                } else {
                    std::thread::spawn(move || drop(index));
                    self.explorer_notice(NotificationSeverity::Warning, "The workspace changed during this operation.".into());
                }
            }
            Ok(outcome) if !same_root || self.multi_root.workspace.roots().len() > 1 => {
                std::thread::spawn(move || drop(outcome));
                self.explorer_notice(
                    NotificationSeverity::Warning,
                    "The workspace changed during this operation.".into(),
                );
            }
            Ok(Outcome::Rename(result)) => self.finish_explorer_rename(result),
            #[cfg(target_os = "macos")]
            Ok(Outcome::TrashConfirmed(request)) => self.submit_explorer_trash(request),
            #[cfg(target_os = "macos")]
            Ok(Outcome::Trashed(path)) => self.finish_explorer_trash(&path),
            Ok(Outcome::Confirmed(transfer)) => {
                if !self.can_transfer(&transfer) {
                    self.explorer_notice(NotificationSeverity::Warning, "Paste cancelled. Check the clipboard and close files under the source or destination.".into());
                    return;
                }
                self.explorer_job(move |root| transfer.execute(root));
            }
            Ok(Outcome::Moved(old)) => {
                if self
                    .explorer_panes
                    .ux
                    .file_clipboard
                    .as_ref()
                    .is_some_and(|(path, cut)| *cut && path == &old)
                {
                    self.explorer_panes.ux.file_clipboard = None;
                }
            }
            Ok(Outcome::Add(prepared)) => {
                if self.multi_root.workspace.is_dirty()
                    || matches!(
                        self.multi_root.workspace.mode(),
                        rscode_workspace::WorkspaceMode::WorkspaceFile(_)
                    )
                {
                    self.explorer_notice(NotificationSeverity::Info, "Add this folder in your .code-workspace file to keep its existing settings.".into());
                    std::thread::spawn(move || drop(prepared));
                    return;
                }
                let (workspace, git) = *prepared;
                let added = workspace.roots()[1].root_path.clone();
                self.replace_workspace_roots(workspace);
                self.multi_root.git_aggregator = Some(git);
                self.sync_workspace_paths_from_multi_root();
                self.sync_settings_editor_multi_root_meta();
                self.disambiguate_tab_titles();
                if let Some(sup) = &self.lsp_supervisor {
                    sup.change_workspace_folders(vec![added], vec![]);
                }
            }
            Ok(Outcome::Compared(state)) => {
                let title = format!("{} ↔ {}", state.left_title, state.right_title);
                self.open_readonly_diff(*state, title);
            }
            Ok(Outcome::Remove) => {
                let root = self.workspace_index.as_ref().unwrap().root();
                self.multi_root.ensure_synced_single_folder(root);
                if let Some(id) = self.multi_root.workspace.roots().first().map(|r| r.id) {
                    self.remove_last_workspace_folder(id);
                }
            }
        }
    }

    pub(crate) fn remove_last_workspace_folder(&mut self, id: rscode_workspace::RootId) {
        let mut groups = Vec::new();
        self.editor_groups.root.collect_leaf_ids(&mut groups);
        if groups.into_iter().any(|id| {
            self.editor_groups
                .root
                .find_group(id)
                .is_some_and(|g| !g.tabs.is_empty())
        }) {
            self.explorer_notice(
                NotificationSeverity::Info,
                "Close the open files before removing the last workspace folder.".into(),
            );
            return;
        }
        if !self.remove_root_folder(id) {
            return;
        }
        let workers = (
            self.workspace_index.take(),
            self.git_scm_worker.take(),
            self.settings_watcher.take(),
            self.multi_root.git_aggregator.take(),
        );
        std::thread::spawn(move || drop(workers));
        self.explorer_nodes.clear();
        self.explorer_panes.ux.file_clipboard = None;
    }

    pub(super) fn copy_explorer_resource(
        &mut self,
        path: PathBuf,
        cut: bool,
        ui: &mut cpui::Ui<'_>,
    ) {
        let Some(index) = &self.workspace_index else {
            self.explorer_notice(
                NotificationSeverity::Info,
                "Open a workspace folder first.".into(),
            );
            return;
        };
        let source = index.root().join(path);
        let text = source.to_string_lossy().into_owned();
        ui.copy_text(&text);
        self.clipboard_mirror = Some(text);
        self.explorer_panes.ux.file_clipboard = Some((source, cut));
    }

    fn can_transfer(&self, transfer: &Transfer) -> bool {
        let Some(index) = &self.workspace_index else {
            return false;
        };
        let root = index.root();
        let (Ok(source), Ok(target)) = (
            transfer.source.strip_prefix(root),
            transfer.target.strip_prefix(root),
        ) else {
            return false;
        };
        let conflicts = |path: &Path| {
            let path = path.strip_prefix(root).unwrap_or(path);
            path.starts_with(target) || (transfer.cut && path.starts_with(source))
        };
        self.explorer_panes
            .ux
            .file_clipboard
            .as_ref()
            .is_some_and(|(path, cut)| *path == transfer.source && *cut == transfer.cut)
            && self
                .clipboard_mirror
                .as_deref()
                .is_some_and(|text| Path::new(text) == transfer.source)
            && !self.path_to_buffer.keys().any(|path| conflicts(path))
            && !self
                .buffers
                .values()
                .any(|entry| entry.buffer.path().is_some_and(conflicts))
    }

    pub(super) fn paste_explorer_resource(&mut self, dir: PathBuf) {
        let Some((source, cut)) = self.explorer_panes.ux.file_clipboard.clone() else {
            return;
        };
        self.explorer_job(move |root| {
            let dest = root.join(dir);
            let transfer = Transfer::prepare(root, source, &dest, cut)?;
            let verb = transfer.verb();
            let prompt = format!(
                "{verb} {} to {}?",
                transfer.source.display(),
                dest.display()
            );
            Ok(if script(CONFIRM, &[&prompt, verb])?.is_some() {
                Outcome::Confirmed(transfer)
            } else {
                Outcome::Done
            })
        });
    }

    pub(super) fn preview_explorer_media(&mut self, path: PathBuf, folder: bool) {
        self.explorer_job(move |root| {
            let files = media_files(&root.join(path), folder)?;
            if files.is_empty() {
                return Ok(Outcome::Notice("No images found in this folder.".into()));
            }
            let result = Command::new("/usr/bin/qlmanage")
                .arg("-p")
                .args(files)
                .output()
                .map_err(|e| e.to_string())?;
            if !result.status.success() {
                return Err(format!(
                    "Quick Look failed: {}",
                    String::from_utf8_lossy(&result.stderr)
                ));
            }
            Ok(Outcome::Done)
        });
    }

    pub(super) fn confirm_explorer_removal(&mut self) {
        self.explorer_job(|root| {
            let prompt = format!(
                "Remove {} from the workspace? Files on disk will be kept.",
                root.display()
            );
            Ok(if script(CONFIRM, &[&prompt, "Remove"])?.is_some() {
                Outcome::Remove
            } else {
                Outcome::Done
            })
        });
    }

    pub(super) fn choose_explorer_folder(&mut self) {
        let paths = self.workspace_paths.clone();
        let wake = std::sync::Arc::<dyn Fn() + Send + Sync>::from(self.make_wake_cb());
        self.explorer_job(move |root| {
            let Some(path) = script(
                r#"return POSIX path of (choose folder with prompt "Add Folder to Workspace")"#,
                &[],
            )?
            else {
                return Ok(Outcome::Done);
            };
            let added = PathBuf::from(path);
            let canonical = added.canonicalize().map_err(|e| e.to_string())?;
            if paths.iter().chain(std::iter::once(&root.to_owned()))
                .any(|p| p.canonicalize().is_ok_and(|p| p == canonical))
            {
                return Ok(Outcome::Notice(
                    "This folder is already in the workspace.".into(),
                ));
            }
            if paths.len() >= 2 {
                let index = WorkspaceIndex::open(added, Box::new(move || wake())).map_err(|e| e.to_string())?;
                return Ok(Outcome::Append(paths, Box::new(index)));
            }
            let mut workspace = MultiRootWorkspace::single_folder(root.to_owned());
            workspace.add_folder(added, None);
            if workspace.roots().len() != 2 {
                return Err("Unable to add the selected folder.".into());
            }
            for entry in workspace.roots_mut() {
                let wake = wake.clone();
                entry.index = Some(
                    WorkspaceIndex::open(entry.root_path.clone(), Box::new(move || wake()))
                        .map_err(|e| e.to_string())?,
                );
            }
            let mut git = MultiRootGitAggregator::new(Box::new(move || wake()));
            git.sync_roots(&mut workspace);
            git.refresh_all();
            Ok(Outcome::Add(Box::new((workspace, git))))
        });
    }
}

const CONFIRM: &str = r#"on run argv
    display dialog (item 1 of argv) buttons {"Cancel", item 2 of argv} default button 1 cancel button 1 with title "RSCode"
    return "yes"
end run"#;
// NSFileManager refuses existing destinations, including races after the final check.
const TRANSFER: &str = r#"use framework "Foundation"
on run argv
    set fm to current application's NSFileManager's defaultManager()
    set src to item 1 of argv
    set dst to item 2 of argv
    if (item 3 of argv) is "Move" then
        set {succeeded, problem} to fm's moveItemAtPath:src toPath:dst |error|:(reference)
    else
        set {succeeded, problem} to fm's copyItemAtPath:src toPath:dst |error|:(reference)
    end if
    if not succeeded then error (problem's localizedDescription() as text)
    return "ok"
end run"#;

struct Transfer {
    source: PathBuf,
    target: PathBuf,
    cut: bool,
    identities: [(u64, u64); 3],
}

impl Transfer {
    fn prepare(root: &Path, source: PathBuf, dest: &Path, cut: bool) -> Result<Self, String> {
        let target = paste_target(root, &source, dest)?;
        let identities = [identity(root)?, identity(&source)?, identity(dest)?];
        Ok(Self {
            source,
            target,
            cut,
            identities,
        })
    }

    fn verb(&self) -> &'static str {
        if self.cut { "Move" } else { "Copy" }
    }

    fn execute(self, root: &Path) -> Result<Outcome, String> {
        let dest = self.target.parent().ok_or("Invalid destination")?;
        let current = Self::prepare(root, self.source.clone(), dest, self.cut)?;
        if current.identities != self.identities || current.target != self.target {
            return Err("Paste cancelled because the source or destination changed.".into());
        }
        let from = self.source.to_str().ok_or("Invalid source path")?;
        let to = self.target.to_str().ok_or("Invalid destination path")?;
        if script(TRANSFER, &[from, to, self.verb()])?.is_some() && self.cut {
            return Ok(Outcome::Moved(self.source));
        }
        Ok(Outcome::Done)
    }
}

#[cfg(unix)]
fn identity(path: &Path) -> Result<(u64, u64), String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    Ok((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn identity(_: &Path) -> Result<(u64, u64), String> {
    Err("Native file transfers require macOS.".into())
}

fn script(body: &str, args: &[&str]) -> Result<Option<String>, String> {
    let result = Command::new("/usr/bin/osascript")
        .args(["-e", body])
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        let message = String::from_utf8_lossy(&result.stderr);
        if message.contains("(-128)") {
            return Ok(None);
        }
        return Err(message.into_owned());
    }
    let value = String::from_utf8(result.stdout).map_err(|e| e.to_string())?;
    Ok(Some(value.strip_suffix('\n').unwrap_or(&value).to_owned()))
}

fn paste_target(root: &Path, source: &Path, dest: &Path) -> Result<PathBuf, String> {
    let name = source
        .file_name()
        .ok_or("Cannot paste the workspace root.")?;
    let target = dest.join(name);
    let canonical = |p: &Path| p.canonicalize().map_err(|e| e.to_string());
    let base = canonical(root)?;
    let src = canonical(source)?;
    let dst = canonical(dest)?;
    if src == base
        || !src.starts_with(&base)
        || !dst.starts_with(&base)
        || dst.starts_with(&src)
        || !dest.is_dir()
        || !source.strip_prefix(root).is_ok_and(|p| base.join(p) == src)
        || !dest.strip_prefix(root).is_ok_and(|p| base.join(p) == dst)
        || source.is_symlink()
        || dest.is_symlink()
    {
        return Err("Choose a different destination inside this workspace.".into());
    }
    if target.try_exists().map_err(|e| e.to_string())? || target.is_symlink() {
        return Err(format!(
            "{} already exists. Choose another folder.",
            target.display()
        ));
    }
    Ok(target)
}

fn read_workspace_file(root: &Path, relative: &Path) -> Result<Vec<u8>, String> {
    let read = || -> std::io::Result<_> {
        let source = root.join(relative).canonicalize()?;
        if !source.starts_with(root.canonicalize()?) || !source.is_file() {
            return Err(std::io::Error::other("Expected a workspace file"));
        }
        std::fs::read(source)
    };
    read().map_err(|err| format!("Cannot open {}: {err}", relative.display()))
}

fn media_files(path: &Path, folder: bool) -> Result<Vec<PathBuf>, String> {
    let dir = if folder {
        path
    } else {
        path.parent().ok_or("Missing parent folder")?
    };
    let mut files = Vec::new();
    for item in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let item = item.map_err(|e| e.to_string())?;
        let file = item.path();
        if crate::menus::builders::explorer::is_media(&file)
            && item.file_type().map_err(|e| e.to_string())?.is_file()
        {
            files.push(file);
        }
    }
    files.sort();
    if !folder && let Some(index) = files.iter().position(|p| p == path) {
        files.rotate_left(index);
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_rejects_replacement_descendants_and_workspace_escape() {
        let dir = std::env::temp_dir().join(format!("rscode-paste-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let src = dir.join("src");
        let dst = dir.join("dest");
        std::fs::create_dir(&src).unwrap();
        std::fs::create_dir(&dst).unwrap();
        assert_eq!(paste_target(&dir, &src, &dst).unwrap(), dst.join("src"));
        assert!(paste_target(&dir, &src, &src).is_err());
        assert!(paste_target(&dir, &src, &dir).is_err());
        assert!(paste_target(&dir, &src, dir.parent().unwrap()).is_err());
        std::fs::create_dir(dst.join("src")).unwrap();
        assert!(paste_target(&dir, &src, &dst).is_err());
        std::fs::write(src.join("a.jpg"), []).unwrap();
        std::fs::write(src.join("b.PNG"), []).unwrap();
        std::fs::write(src.join("ignored.rs"), []).unwrap();
        assert_eq!(
            media_files(&src.join("b.PNG"), false).unwrap(),
            [src.join("b.PNG"), src.join("a.jpg")]
        );
        assert!(media_files(&dst, true).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn confirmed_transfer_rechecks_identity_and_never_replaces_files() {
        let dir = std::env::temp_dir().join(format!("rscode-confirm-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let src = dir.join("one.txt");
        let dst = dir.join("dest");
        std::fs::create_dir(&dst).unwrap();
        std::fs::write(&src, "before").unwrap();
        let transfer = Transfer::prepare(&dir, src.clone(), &dst, true).unwrap();
        std::fs::rename(&dst, dir.join("original")).unwrap();
        std::fs::create_dir(&dst).unwrap();
        assert!(transfer.execute(&dir).is_err());
        let transfer = Transfer::prepare(&dir, src.clone(), &dst, true).unwrap();
        std::fs::rename(&src, dir.join("old.txt")).unwrap();
        std::fs::write(&src, "new").unwrap();
        assert!(transfer.execute(&dir).is_err());
        let transfer = Transfer::prepare(&dir, src.clone(), &dst, true).unwrap();
        let target = dst.join("one.txt");
        std::fs::write(&target, "occupied").unwrap();
        assert!(transfer.execute(&dir).is_err());
        assert!(
            script(
                TRANSFER,
                &[src.to_str().unwrap(), target.to_str().unwrap(), "Move"]
            )
            .is_err()
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "occupied");
        assert_eq!(std::fs::read_to_string(&src).unwrap(), "new");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn confirmation_rejects_changed_workspace_and_newly_open_buffers() {
        let root = std::env::temp_dir().join("workspace");
        let source = root.join("src");
        let transfer = Transfer {
            source: source.clone(),
            target: root.join("dest/src"),
            cut: true,
            identities: [(0, 0); 3],
        };
        for path in ["src", "src/open.rs", "dest/src", "dest/src/open.rs"] {
            let mut app = WorkbenchApp {
                workspace_index: Some(WorkspaceIndex::from_relative_paths(root.clone(), vec![])),
                ..Default::default()
            };
            app.explorer_panes.ux.file_clipboard = Some((source.clone(), true));
            app.clipboard_mirror = Some(source.to_string_lossy().into_owned());
            assert!(app.can_transfer(&transfer));
            app.open_memory_buffer(path.into(), "unsaved", false);
            assert!(!app.can_transfer(&transfer));
            app.workspace_index = Some(WorkspaceIndex::from_relative_paths(
                root.join("other"),
                vec![],
            ));
            assert!(!app.can_transfer(&transfer));
        }
    }

    #[test]
    fn empty_root_and_directory_timeline_remain_distinct_from_the_active_file() {
        let mut app = WorkbenchApp::default();
        app.open_explorer_timeline(PathBuf::new(), true);
        assert!(
            app.explorer_panes
                .is_expanded(crate::explorer::ExplorerPaneId::Timeline)
        );
        assert_eq!(
            app.explorer_panes.ux.timeline_target.as_ref().unwrap().0,
            Path::new(".")
        );
        app.open_explorer_timeline("src".into(), true);
        assert_eq!(
            app.explorer_panes.ux.timeline_target.as_ref().unwrap().0,
            Path::new("src")
        );
    }
}
