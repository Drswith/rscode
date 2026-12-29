//! Context keys for the resource under the pointer, independent of the active editor.
use std::cell::Cell;
use std::path::Path;

use rscode_syntax::LanguageId;
use rscode_workspace::{Platform, WhenContext};

use super::{ExplorerMenuCommand, MenuWhenEnv};
use crate::WorkbenchApp;
use crate::explorer::ExplorerPaneId;
use crate::focus_zone::{ContextMenuTarget, context_menu_target};

#[derive(Clone, Copy)]
struct Resource {
    node: u64,
    language: LanguageId,
    media: bool,
    carousel_enabled: bool,
    ts_file_references: bool,
}

thread_local! {
    static CAN_PASTE: Cell<bool> = const { Cell::new(false) };
    static RESOURCE: Cell<Option<Resource>> = const { Cell::new(None) };
}

impl WorkbenchApp {
    // explorerView.ts:713–717. Wait for the tree to confirm which row owns
    // the menu so a secondary click on an overlay never moves tree focus.
    pub(crate) fn sync_explorer_menu_focus(&mut self) {
        if let Some(resource) = RESOURCE.get()
            && context_menu_target() == Some(ContextMenuTarget::ExplorerRow(resource.node))
            && self.explorer_panes.ux.focused_node_id != Some(resource.node)
        {
            self.explorer_panes.ux.focused_node_id = Some(resource.node);
            self.explorer_panes.ux.focused_segment_idx = 0;
        }
    }

    pub(crate) fn snapshot_explorer_menu(&self, pointer: Option<(f32, f32)>) {
        CAN_PASTE.set(self.explorer_panes.ux.file_clipboard.is_some());
        RESOURCE.set(pointer.and_then(|(x, y)| {
            let panes = &self.explorer_panes;
            let idx = panes.visible_ordinal(ExplorerPaneId::Folders, true, true)?;
            let rect = panes.stack.body_rects[idx];
            if !rect.contains(x, y) || self.activity_view != crate::ActivityView::Explorer {
                return None;
            }
            let ux = &panes.ux;
            let rows = if ux.filter.open
                && ux.filter.mode == crate::explorer::TreeFilterMode::Filter
                && !ux.filter.query.trim().is_empty()
            {
                &ux.cached_filtered_rows[..]
            } else if ux.compact_folders {
                self.workspace_index.as_ref()?.compact_tree_rows()
            } else {
                &ux.cached_flat_uncollapsed[..]
            };
            let index =
                ((y - rect.y + ux.scroll_y) / crate::vsc_ui::EXPLORER_TREE_ROW_HEIGHT) as usize;
            let row = rows.get(index)?;
            Some(Resource {
                node: row.node_id,
                language: LanguageId::from_path(&row.rel_path),
                media: is_media(&row.rel_path),
                ts_file_references: self.extensions.menu_command_owners.contains_key("typescript.findAllFileReferences"),
                // imageCarouselConfiguration.ts:17–22 defaults to enabled.
                carousel_enabled: self
                    .resolved_settings()
                    .effective_value("imageCarousel.explorerContextMenu.enabled", None)
                    .and_then(|value| value.as_bool())
                    .unwrap_or(true),
            })
        }));
    }
}

// imageCarousel.contribution.ts:125–130.
pub(crate) fn is_media(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            [
                "png", "jpg", "jpeg", "jpe", "gif", "webp", "svg", "bmp", "ico", "mp4", "webm",
                "mov",
            ]
            .iter()
            .any(|value| ext.eq_ignore_ascii_case(value))
        })
}

pub(super) fn row_env(ctx: WhenContext, folder: bool, root: bool, compare: bool) -> MenuWhenEnv {
    let mut env = MenuWhenEnv::from_when_context(ctx).for_explorer(folder, root, compare);
    if let Some(resource) = RESOURCE.get()
        && context_menu_target() == Some(ContextMenuTarget::ExplorerRow(resource.node))
    {
        env.explorer_carousel_enabled = resource.carousel_enabled;
        if !folder {
            env.explorer_language = Some(resource.language);
            env.explorer_media = resource.media;
            env.ts_file_references = resource.ts_file_references;
        }
    }
    env
}

pub(super) fn route(id: &str) -> ExplorerMenuCommand {
    match id {
        "filesExplorer.paste" if !CAN_PASTE.get() => ExplorerMenuCommand::None,
        "markdown.showPreview" | "markdown.findAllFileReferences" | "typescript.findAllFileReferences" => {
            ExplorerMenuCommand::ExtensionCommand(id.into())
        }
        _ if crate::explorer::tree::row_command(id).is_some() => ExplorerMenuCommand::Command(id.into()),
        _ => ExplorerMenuCommand::None,
    }
}

pub(super) fn shortcut(cmd_id: &str, platform: Platform) -> Option<&'static str> {
    // fileCommands.ts:86–91.
    if cmd_id == "explorer.openToSide" {
        return Some(if platform == Platform::MacOs {
            "⌃Enter"
        } else {
            "Ctrl+Enter"
        });
    }
    if platform != Platform::MacOs {
        return None;
    }
    match cmd_id {
        "revealFileInOS" => Some("⌥⌘R"),
        "filesExplorer.findInFolder" => Some("⇧⌥F"),
        "filesExplorer.cut" => Some("⌘X"),
        "filesExplorer.copy" => Some("⌘C"),
        "filesExplorer.paste" => Some("⌘V"),
        "copyFilePath" => Some("⌥⌘C"),
        "copyRelativeFilePath" => Some("⇧⌥⌘C"),
        "renameFile" => Some("Enter"),
        "moveFileToTrash" | "deleteFile" => Some("⌘Backspace"),
        _ => None,
    }
}

#[test]
fn file_actions_follow_the_locked_resource() {
    use crate::focus_zone::{FocusZone, lock_context_menu_target, reset_focus_zone_state};
    let mut app = WorkbenchApp::new(Vec::new());
    app.workspace_index = Some(rscode_workspace::WorkspaceIndex::from_relative_paths(
        "workspace".into(),
        vec!["notes.md".into(), "test.PNG".into()],
    ));
    let slot = app
        .explorer_panes
        .visible_ordinal(ExplorerPaneId::Folders, true, true)
        .unwrap();
    app.explorer_panes.stack.body_rects[slot] = cpui::Rect::new(10., 10., 200., 100.);
    let registry = crate::menus::global_menu_registry();
    let h = crate::vsc_ui::EXPLORER_TREE_ROW_HEIGHT;
    for (i, markdown) in [true, false].into_iter().enumerate() {
        app.snapshot_explorer_menu(Some((50., 10. + (i as f32 + 0.5) * h)));
        let id = app.workspace_index.as_ref().unwrap().compact_tree_rows()[i].node_id;
        lock_context_menu_target(FocusZone::Explorer, ContextMenuTarget::ExplorerRow(id));
        app.sync_explorer_menu_focus();
        assert_eq!(app.explorer_panes.ux.focused_node_id, Some(id));
        let env = row_env(WhenContext::empty(), false, false, false);
        let items = registry.eval_menu_with_env(crate::menus::MenuId::ExplorerContext, &env);
        let has = |cmd| items.iter().any(|e| e.command_id == cmd);
        assert_eq!(has("workbench.action.openImagesInCarousel"), !markdown);
        assert_eq!(has("markdown.showPreview"), markdown);
        assert_eq!(has("markdown.findAllFileReferences"), markdown);
        assert!(has("explorer.openToSide"));
        let mut disabled = env;
        disabled.explorer_carousel_enabled = false;
        assert!(
            !registry
                .eval_menu_with_env(crate::menus::MenuId::ExplorerContext, &disabled)
                .iter()
                .any(|e| e.command_id == "workbench.action.openImagesInCarousel")
        );
    }
    app.snapshot_explorer_menu(None);
    reset_focus_zone_state();
}
