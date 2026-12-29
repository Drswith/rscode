use super::SettingsScopeTab;
use crate::{SplitAxis, WorkbenchApp};
use rscode_workspace::Platform;
use std::time::{Duration, Instant};

#[test]
fn delayed_settings_open_keeps_its_group_or_drops_the_reply_if_closed() {
    let root = std::env::temp_dir().join(format!("rscode-settings-route-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("settings.json");
    std::fs::write(&path, "{}").unwrap();
    for with_folder in [false, true] {
        for close in [false, true] {
            let mut app = WorkbenchApp::with_options(
                if with_folder {
                    vec![root.clone()]
                } else {
                    Vec::new()
                },
                Platform::MacOs,
                Some(path.clone()),
                None,
                false,
            );
            let left = app.editor_groups.active_group_id;
            let right = app.editor_groups.split_active(SplitAxis::Horizontal);
            assert!(app.editor_groups.focus_group(right));
            app.open_settings_json_async(SettingsScopeTab::User);
            // Switch before polling, even if the worker has already completed.
            assert!(app.editor_groups.focus_group(left));
            if close {
                app.editor_groups.close_group(right);
            }
            app.focus_editor_pending = false;
            app.terminal_focused = true;
            let deadline = Instant::now() + Duration::from_secs(5);
            while !app
                .settings_io_worker
                .as_ref()
                .unwrap()
                .pending_keys
                .is_empty()
            {
                assert!(Instant::now() < deadline);
                app.poll_settings_io_events();
                std::thread::yield_now();
            }
            assert_eq!(app.editor_groups.active_group_id, left);
            assert!(app.terminal_focused && !app.focus_editor_pending);
            assert!(app.last_settings_error.is_none());
            let contains = |id| {
                app.editor_groups
                    .root
                    .find_group(id)
                    .is_some_and(|g| g.tabs.iter().any(|t| t.rel_path == path))
            };
            assert!(!contains(left));
            assert_eq!(contains(right), !close);
            assert_eq!(app.path_to_buffer.contains_key(&path), !close);
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}
