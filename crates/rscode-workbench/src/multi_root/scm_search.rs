//! Multi-repo Git SCM aggregation routing and streaming cross-root search polling (`DRS-330`).

use std::collections::HashSet;

use rscode_workspace::{GitScmSnapshot, MultiRootGitAggregator, RootId, SearchMatch};

use crate::WorkbenchApp;
use crate::scm_view::ScmAction;

impl WorkbenchApp {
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
            let workspace = &self.multi_root.workspace;
            self.scm_view.update_repo_snapshots(changed.into_iter().filter_map(|id| {
                let state = workspace.root(id)?.git_state.as_ref()?;
                Some((id, state.snapshot.as_ref()?))
            }));
        }
    }

    fn push_multi_root_repos_to_scm_view(&mut self) {
        let repo_ids: HashSet<RootId> = self
            .multi_root
            .git_aggregator
            .as_ref()
            .map(|a| a.repo_root_ids().into_iter().collect())
            .unwrap_or_default();
        let incoming: Vec<(RootId, String, Option<GitScmSnapshot>)> = self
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
