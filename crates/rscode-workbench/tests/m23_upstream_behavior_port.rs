//! Upstream `Code - OSS 1.151.1` (MIT) behavior regression test scaffold (`ADR-0011` Decision 0).
//!
//! Every test below maps directly to a verified `.test.ts` (and backing `.ts`) anchor inside
//! `$VSCODE_SRC/src/vs/` (`commit 5333c1dd678257d8b3d71cbd683e0923ad2d3d0d`).
//! Porting happens red-to-green in `M23-T2` without `h.app.*` state injection backdoors.

use std::env;
use std::path::PathBuf;

/// Verified upstream `.test.ts` / `.ts` references inside `$VSCODE_SRC/src/vs/`.
const UPSTREAM_TEST_REFS: &[(&str, &str)] = &[
    (
        "base/test/browser/ui/button/button.test.ts",
        "disabling a hovered button clears its hover background",
    ),
    (
        "base/test/browser/ui/toolbar/toolbar.test.ts",
        "overflows the minimum actions when their width is not reserved and does not fit",
    ),
    (
        "workbench/contrib/files/test/browser/explorerView.test.ts",
        "preserves the selection when cancelling the context menu",
    ),
    (
        "workbench/contrib/files/test/browser/explorerView.test.ts",
        "keeps the newly selected target when cancelling the context menu",
    ),
    (
        "base/test/browser/ui/contextview/contextview.test.ts",
        "restores focus to the element focused before show when hiding",
    ),
    (
        "base/test/browser/ui/menu/menu.test.ts",
        "a pointer heading for open content across sibling rows keeps it open, and resting on a sibling hands it the hover",
    ),
    (
        "base/test/browser/ui/menu/menu.test.ts",
        "stationary mouse does not open submenu (#110594, #148158)",
    ),
    (
        "base/test/browser/ui/menu/menu.test.ts",
        "content opens from the keyboard into its first control, keeps focus inside, and Escape returns to its item",
    ),
    (
        "base/test/browser/ui/menu/menu.test.ts",
        "custom content can close the full stack from a nested menu",
    ),
    (
        "base/test/browser/ui/findinput/findInputToggles.test.ts",
        "escape gives the focus back to the input",
    ),
    (
        "workbench/test/browser/notificationsToasts.test.ts",
        "limits rapidly added distinct notification toasts",
    ),
    (
        "platform/quickinput/test/browser/quickinput.test.ts",
        "quick tree active items follow the tree focus when the focused item is removed",
    ),
    (
        "editor/contrib/find/test/browser/findController.test.ts",
        "editor.find.closeOnResult: closes find widget when a match is found from explicit navigation",
    ),
    (
        "base/test/browser/ui/sash/sash.test.ts",
        "keeps leased and pre-existing classes until their owners release them",
    ),
    (
        "base/test/browser/ui/splitview/splitview.test.ts",
        "can resize views",
    ),
];

fn locate_vscode_src() -> Option<PathBuf> {
    if let Ok(raw) = env::var("VSCODE_SRC")
        && !raw.trim().is_empty()
    {
        let p = PathBuf::from(raw);
        if p.join("src/vs").is_dir() {
            return Some(p);
        }
    }
    let home = PathBuf::from(env::var_os("HOME")?);
    let fallback = home.join(".cache/rscode/vscode-1.151.1");
    fallback.join("src/vs").is_dir().then_some(fallback)
}

#[test]
fn m23_upstream_test_refs_exist_when_vscode_src_mounted() {
    let Some(root) = locate_vscode_src() else {
        eprintln!("skipping $VSCODE_SRC existence check (run ./scripts/bootstrap-vscode-src.sh)");
        return;
    };
    let vs_root = root.join("src/vs");
    for (rel, case_name) in UPSTREAM_TEST_REFS {
        let path = vs_root.join(rel);
        assert!(path.is_file(), "missing upstream test file: {}", path.display());
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed reading {}: {e}", path.display()));
        assert!(
            text.contains(case_name),
            "upstream test case `{case_name}` not found in `{rel}`"
        );
    }
}

/// Upstream refs:
/// - `src/vs/base/test/browser/ui/button/button.test.ts`:
///   `"disabling a hovered button clears its hover background"`
/// - `src/vs/base/browser/ui/button/button.ts` (L170-L185 `EventType.CLICK` dispatch)
/// - `src/vs/base/test/browser/ui/toolbar/toolbar.test.ts`
#[test]
#[ignore = "port in M23-T2"]
fn button_and_toolbar_mousedown_drag_out_mouseup_cancels_click() {}

/// Upstream refs:
/// - `src/vs/workbench/contrib/files/test/browser/explorerView.test.ts`:
///   - `"selects the keyboard context-menu target without opening it"`
///   - `"preserves the selection when cancelling the context menu"`
///   - `"keeps the newly selected target when cancelling the context menu"`
/// - `src/vs/base/test/browser/ui/contextview/contextview.test.ts`:
///   - `"restores focus to the element focused before show when hiding"`
///   - `"hides without restoring focus on a pointer press outside the view and its owner"`
#[test]
#[ignore = "port in M23-T2"]
fn explorer_right_click_transient_single_focus_ring_restores_on_escape() {}

/// Upstream refs:
/// - `src/vs/base/browser/ui/menu/menu.ts` (L1030 `250` ms `SubmenuMenuActionViewItem` timer)
/// - `src/vs/base/test/browser/ui/menu/menu.test.ts`:
///   - `"a pointer heading for open content across sibling rows keeps it open, and resting on a sibling hands it the hover"`
///   - `"stationary mouse does not open submenu (#110594, #148158)"`
///   - `"content closes shortly after the pointer leaves it for its menu, but not when opened from the keyboard"`
#[test]
#[ignore = "port in M23-T2"]
fn submenu_250ms_diagonal_safe_corridor_keeps_open_until_settled() {}

/// Upstream refs:
/// - `src/vs/base/test/browser/ui/menu/menu.test.ts`:
///   - `"custom content can close the full stack from a nested menu"`
///   - `"content opens from the keyboard into its first control, keeps focus inside, and Escape returns to its item"`
/// - `src/vs/base/test/browser/ui/findinput/findInputToggles.test.ts`:
///   - `"escape gives the focus back to the input"`
/// - `src/vs/workbench/test/browser/notificationsToasts.test.ts`
/// - `src/vs/platform/quickinput/test/browser/quickinput.test.ts`
/// - `src/vs/editor/contrib/find/test/browser/findController.test.ts`
/// - `src/vs/workbench/test/browser/parts/editor/modalEditorNavigation.test.ts`
#[test]
#[ignore = "port in M23-T2"]
fn multi_level_escape_focus_stack_unwinds_recorder_modal_quickinput_find() {}

/// Upstream refs:
/// - `src/vs/base/browser/ui/sash/sash.ts` (L265/L311/L626 `_onDidReset`)
/// - `src/vs/base/browser/ui/splitview/splitview.ts` (L875-L1367 `clamp(..., minimumSize, maximumSize)`, L1200 `onDidReset`)
/// - `src/vs/base/test/browser/ui/sash/sash.test.ts`
/// - `src/vs/base/test/browser/ui/splitview/splitview.test.ts`:
///   - `"can resize views"`
///   - `"sashes are properly enabled/disabled"`
#[test]
#[ignore = "port in M23-T2"]
fn split_terminal_sash_drag_clamps_min_width_and_double_click_resets() {}
