//! Root creation shares the Explorer worker. Never replace an existing child.
use std::path::Path;

use super::Outcome;
use crate::WorkbenchApp;
use crate::explorer::{ExplorerInlineEdit, InlineEditKind};
use rscode_core::{BufferId, TextBuffer};
use rscode_workspace::RootId;

impl WorkbenchApp {
    pub(in crate::explorer) fn create_root_entry(&mut self, id: RootId, edit: ExplorerInlineEdit) {
        let root = edit.base_dir;
        if !self.multi_root.workspace.root(id).is_some_and(|r| r.root_path == root) {
            return;
        }
        let buffer_id = BufferId(self.next_buffer_id);
        if edit.kind == InlineEditKind::NewFile {
            self.next_buffer_id += 1;
        }
        self.explorer_job(move |_| {
            let name = edit.input.trim();
            if name.is_empty() {
                return Ok(Outcome::Done);
            }
            if Path::new(name).file_name() != Some(name.as_ref()) {
                return Err("Enter a single file or folder name.".into());
            }
            let path = root.join(name);
            match edit.kind {
                InlineEditKind::NewFile => {
                    std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
                    let buffer = TextBuffer::from_bytes_auto_detect(buffer_id, Some(path.clone()), &[]);
                    Ok(Outcome::Created(id, path, Box::new(buffer)))
                }
                InlineEditKind::NewFolder => {
                    std::fs::create_dir(path).map_err(|e| e.to_string())?;
                    Ok(Outcome::Done)
                }
                InlineEditKind::Rename => Err("Cannot rename a workspace root.".into()),
            }
        });
    }
}
