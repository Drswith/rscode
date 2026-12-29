//! SCMViewSort and resource ordering from scmViewPane.ts:916–943.
use super::{GitFileStatus, GitScmSnapshot, ScmAction, ScmViewState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Order {
    Name,
    Path,
    Status,
}

pub(super) enum Action {
    Git(ScmAction),
    Tree(bool),
    Sort(Order),
}

impl Order {
    pub(super) fn apply(self, snap: &mut GitScmSnapshot, tree: bool) {
        let order = if tree { Self::Path } else { self };
        for rows in [&mut snap.staged, &mut snap.working_tree] {
            rows.sort_by(|a, b| {
                match order {
                    Self::Name => a.rel_path.file_name().cmp(&b.rel_path.file_name()),
                    Self::Status => tooltip(a.status).cmp(tooltip(b.status)),
                    Self::Path => std::cmp::Ordering::Equal,
                }
                .then_with(|| a.rel_path.cmp(&b.rel_path))
            });
        }
    }
}

pub(crate) fn tooltip(status: GitFileStatus) -> &'static str {
    match status {
        GitFileStatus::Clean => "",
        GitFileStatus::Modified => "Modified",
        GitFileStatus::Added => "Added",
        GitFileStatus::Deleted => "Deleted",
        GitFileStatus::Renamed => "Renamed",
        GitFileStatus::Untracked => "Untracked",
        GitFileStatus::Ignored => "Ignored",
        GitFileStatus::Conflicted => "Merge Changes",
    }
}

impl ScmViewState {
    pub(super) fn overflow_action(&self, cmd: &str) -> Option<(Action, bool)> {
        Some(match cmd {
            "workbench.scm.action.setTreeViewMode" => (Action::Tree(true), !self.view_as_tree),
            "workbench.scm.action.setListViewMode" => (Action::Tree(false), self.view_as_tree),
            "workbench.scm.action.setSortKey.name" => {
                (Action::Sort(Order::Name), !self.view_as_tree)
            }
            "workbench.scm.action.setSortKey.path" => {
                (Action::Sort(Order::Path), !self.view_as_tree)
            }
            "workbench.scm.action.setSortKey.status" => {
                (Action::Sort(Order::Status), !self.view_as_tree)
            }
            _ => {
                let (act, enabled) = self.git_menu_action(cmd)?;
                (Action::Git(act), enabled)
            }
        })
    }

    pub(super) fn apply_overflow_action(&mut self, action: Action) -> ScmAction {
        match action {
            Action::Tree(tree) => self.select_view(tree, None),
            Action::Sort(sort) => self.select_view(false, Some(sort)),
            Action::Git(act) => return act,
        }
        ScmAction::None
    }

    pub(super) fn select_view(&mut self, tree: bool, sort: Option<Order>) {
        self.view_as_tree = tree;
        self.sort = sort.unwrap_or(self.sort);
        if let Some(next) = self.snapshot.clone() {
            self.set_snapshot(next);
        }
    }
}

#[test]
fn sort_preserves_focused_resource_and_tree_mode_uses_paths() {
    let mut view = ScmViewState::default();
    let mut snap = GitScmSnapshot::default();
    for (path, status) in [
        ("src/z", GitFileStatus::Modified),
        ("test/a", GitFileStatus::Added),
    ] {
        snap.working_tree.push(rscode_workspace::ScmFileEntry {
            rel_path: path.into(),
            old_path: None,
            staged: false,
            status,
        });
    }
    view.set_snapshot(snap);
    view.reveal_editor(Some((1, std::path::Path::new("src/z"))));
    let focused = view.focused_row_key.unwrap();
    view.select_view(false, Some(Order::Name));
    assert_eq!(view.focused_row_key, Some(focused + 1));
    view.select_view(true, None);
    assert_eq!(view.focused_row_key, Some(focused));
    assert!(matches!(
        view.overflow_action("workbench.scm.action.setSortKey.status"),
        Some((_, false))
    ));
    view.select_view(false, Some(Order::Status));
    assert_eq!(view.focused_row_key, Some(focused + 1));
}
