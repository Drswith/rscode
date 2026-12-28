//! Unmasked 144-frame full-`WorkbenchApp` interactive `ui-pair` parity gate (`ADR-0012` Lock 2/4).
//!
//! All self-snapshot baseline comparisons have been permanently removed. Replays all
//! 8 suites × 48 interactive frames × 3 modes = **144 frames** from `specs/ui-pairs/*.steps.json`
//! and `specs/vscode-1.151.1-ui-pairs.json` directly on a real `WorkbenchApp` (pinned to
//! `Platform::MacOs` + native menubar across all host OSes), exports every crop to
//! `target/visual-audit/ui-pair-crops/<mode>/<frame_id>.png`, emits failing 3-up diagnostic
//! triptychs under `target/visual-audit/triptychs/<mode>/<frame_id>.png`, enforces the monotonic
//! `LOCKED_PASSING_CELLS` ratchet, and validates the `1280×800` full-window `pixel-check` engine.

#[allow(dead_code)]
#[path = "../../xtask/src/visual_audit/dual_audit.rs"]
mod dual_audit;
#[allow(dead_code)]
#[path = "../../xtask/src/visual_audit/pixel_check.rs"]
mod pixel_check;
#[allow(dead_code)]
#[path = "../../xtask/src/visual_audit/png_codec.rs"]
mod png_codec;
#[allow(dead_code)]
#[path = "../../xtask/src/visual_audit/triptych.rs"]
mod triptych;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use cpui::{Key, Rect, Shortcut, Snapshot};
use cpui_test::{Element, Harness, Role, Setup};
use dual_audit::{GlyphBox, GlyphBoxKind, RgbView, audit_dual_two_sided};
use png_codec::RgbImage;
use rscode_theme::{Rgba8, ThemePackage, WorkbenchColors};
use rscode_workbench::WorkbenchApp;
use rscode_workbench::focus_zone::reset_focus_zone_state;
use rscode_workbench::menubar::MenuBarVisibility;
use rscode_workbench::vsc_ui::{
    clear_post_menu_close_hover_pointer, floating_menu, reset_floating_menu_state,
    reset_hover_tooltip_state,
};
use rscode_workspace::{CommandId, Platform};
use serde_json::Value;

const MODES: [&str; 3] = ["dark_2026_modern", "light_2026_modern", "dark_modern_classic"];
const SUITES: [&str; 8] = [
    "01_shell_hover_active_tooltips",
    "02_modern_connected_tabs_breadcrumbs",
    "03_ten_zone_context_menus_and_submenus",
    "04_quick_input_highlights_gear_keycaps",
    "05_explorer_focus_blur_toolbar_scroll",
    "06_find_search_settings_forms",
    "07_panel_terminal_sash_notifications",
    "08_blindspot_panels_and_extensions",
];

/// Strict monotonic ratchet of `(mode, frame_id)` cells locked to satisfy full
/// `assert!(live_metrics.passed)` (`<= 0.5%`, `<= 3/255`, `<= 1.5px`, `<= 8/255`, `missing_ink == 0`).
/// Empty at `M24-T0`; `M24-T1..T5` expand this monotonically until `M24-T6` enforces `144/144`.
const LOCKED_PASSING_CELLS: &[(&str, &str)] = &[
    ("dark_2026_modern", "01_02_titlebar_layout_mousedown_pressed"),
    ("dark_2026_modern", "01_04_activity_bar_card_idle"),
    ("dark_2026_modern", "02_01_connected_tabs_idle"),
    ("dark_2026_modern", "05_01_explorer_header_hover_4_actions"),
    ("dark_2026_modern", "08_04_debug_viewlet_header_and_launch_bar"),
    ("light_2026_modern", "01_02_titlebar_layout_mousedown_pressed"),
    ("light_2026_modern", "01_04_activity_bar_card_idle"),
    ("light_2026_modern", "02_01_connected_tabs_idle"),
    ("light_2026_modern", "05_01_explorer_header_hover_4_actions"),
    ("light_2026_modern", "08_04_debug_viewlet_header_and_launch_bar"),
    ("dark_modern_classic", "01_02_titlebar_layout_mousedown_pressed"),
    ("dark_modern_classic", "02_01_connected_tabs_idle"),
    ("dark_modern_classic", "05_01_explorer_header_hover_4_actions"),
    ("dark_modern_classic", "08_04_debug_viewlet_header_and_launch_bar"),
    ("dark_2026_modern", "08_03_extensions_list_item_real_icon"),
    ("dark_modern_classic", "01_06_status_bar_indent_hover_and_quickpick"),
    ("dark_modern_classic", "05_02_explorer_row_focused_active"),
    ("dark_modern_classic", "05_03_explorer_row_blurred_inactive"),
    ("dark_modern_classic", "08_03_extensions_list_item_real_icon"),
    ("light_2026_modern", "08_03_extensions_list_item_real_icon"),
    ("dark_2026_modern", "01_01_titlebar_layout_hover_tooltip"),
    ("dark_2026_modern", "01_03_command_center_hover"),
    ("dark_2026_modern", "03_02_ctx_command_center"),
    ("dark_2026_modern", "03_05_ctx_explorer_blank"),
    ("dark_2026_modern", "08_06_bottom_panel_problems_and_output_toolbar"),
    ("dark_modern_classic", "03_02_ctx_command_center"),
    ("dark_modern_classic", "03_05_ctx_explorer_blank"),
    ("dark_modern_classic", "08_05_classic_and_modern_tab_close_visibility"),
    ("light_2026_modern", "03_05_ctx_explorer_blank"),
    // Wave 3j
    ("dark_modern_classic", "01_01_titlebar_layout_hover_tooltip"),
    ("light_2026_modern", "01_01_titlebar_layout_hover_tooltip"),
    ("dark_modern_classic", "01_03_command_center_hover"),
    ("light_2026_modern", "01_03_command_center_hover"),
    ("dark_2026_modern", "01_05_activity_bar_search_hover_tooltip"),
    ("dark_modern_classic", "01_05_activity_bar_search_hover_tooltip"),
    ("light_2026_modern", "01_05_activity_bar_search_hover_tooltip"),
    ("dark_modern_classic", "03_01_ctx_titlebar_blank"),
    ("light_2026_modern", "03_02_ctx_command_center"),
    ("dark_2026_modern", "06_01_editor_find_replace_aa_active"),
    ("light_2026_modern", "06_01_editor_find_replace_aa_active"),
    // Wave 3k
    ("dark_modern_classic", "02_02_inactive_tab_hover_close_x"),
    ("dark_2026_modern", "03_01_ctx_titlebar_blank"),
    ("light_2026_modern", "03_01_ctx_titlebar_blank"),
    ("dark_2026_modern", "03_10_ctx_terminal_canvas"),
    ("light_2026_modern", "03_10_ctx_terminal_canvas"),
    ("dark_modern_classic", "05_04_explorer_tree_filter_highlight"),
    ("dark_2026_modern", "05_05_explorer_tree_scroll_active_scrollbar"),
    ("dark_modern_classic", "05_05_explorer_tree_scroll_active_scrollbar"),
    ("light_2026_modern", "05_05_explorer_tree_scroll_active_scrollbar"),
    ("dark_2026_modern", "05_06_explorer_tree_scroll_settled_fade"),
    ("dark_modern_classic", "05_06_explorer_tree_scroll_settled_fade"),
    ("light_2026_modern", "05_06_explorer_tree_scroll_settled_fade"),
    ("dark_modern_classic", "02_03_tab_right_click_menu"),
    ("dark_modern_classic", "03_10_ctx_terminal_canvas"),
    ("dark_modern_classic", "06_01_editor_find_replace_aa_active"),
    ("dark_2026_modern", "07_04_notification_toast_button_hover"),
    ("dark_2026_modern", "08_02_scm_commit_autogrow_and_split_button"),
    ("dark_2026_modern", "03_09_ctx_panel_header"),
    ("light_2026_modern", "03_09_ctx_panel_header"),
    ("dark_2026_modern", "04_02_quick_input_view_prefix_highlights"),
    ("dark_modern_classic", "04_02_quick_input_view_prefix_highlights"),
    ("light_2026_modern", "04_02_quick_input_view_prefix_highlights"),
    ("dark_2026_modern", "04_03_quick_input_focused_gear_keycaps"),
    ("dark_modern_classic", "04_03_quick_input_focused_gear_keycaps"),
    ("light_2026_modern", "04_03_quick_input_focused_gear_keycaps"),
    ("dark_2026_modern", "04_04_quick_input_hover_nonselected_row"),
    ("dark_modern_classic", "04_04_quick_input_hover_nonselected_row"),
    ("light_2026_modern", "04_04_quick_input_hover_nonselected_row"),
    ("dark_2026_modern", "04_06_quick_input_customize_layout_scrolled"),
    ("light_2026_modern", "06_02_search_sidebar_input_focus"),
    ("dark_2026_modern", "06_03_settings_editor_badge_checkbox"),
    ("light_2026_modern", "08_01_search_widget_replace_expanded"),
    ("dark_2026_modern", "04_01_quick_input_initial_help"),
    ("dark_modern_classic", "04_01_quick_input_initial_help"),
    ("dark_modern_classic", "03_08_ctx_scm_modified_file"),
    ("dark_2026_modern", "07_03_sidebar_sash_hover_drag"),
    ("dark_modern_classic", "07_03_sidebar_sash_hover_drag"),
    ("light_2026_modern", "07_03_sidebar_sash_hover_drag"),
    ("dark_modern_classic", "08_06_bottom_panel_problems_and_output_toolbar"),
    // Wave 3p
    ("dark_2026_modern", "02_02_inactive_tab_hover_close_x"),
    ("light_2026_modern", "02_02_inactive_tab_hover_close_x"),
    ("dark_2026_modern", "02_04_breadcrumbs_idle"),
    ("dark_2026_modern", "03_08_ctx_scm_modified_file"),
    ("light_2026_modern", "03_08_ctx_scm_modified_file"),
    ("dark_modern_classic", "08_02_scm_commit_autogrow_and_split_button"),
    ("light_2026_modern", "08_02_scm_commit_autogrow_and_split_button"),
    ("dark_2026_modern", "08_05_classic_and_modern_tab_close_visibility"),
    ("light_2026_modern", "08_05_classic_and_modern_tab_close_visibility"),
    // Wave 3q
    ("dark_2026_modern", "02_05_breadcrumb_segment_hover"),
    ("dark_2026_modern", "07_01_panel_tab_hover_and_switch"),
    ("dark_modern_classic", "02_04_breadcrumbs_idle"),
    ("dark_modern_classic", "02_05_breadcrumb_segment_hover"),
    ("light_2026_modern", "02_04_breadcrumbs_idle"),
    ("light_2026_modern", "08_06_bottom_panel_problems_and_output_toolbar"),
    // Wave 3r
    ("light_2026_modern", "07_04_notification_toast_button_hover"),
    // Wave 3s
    ("light_2026_modern", "04_01_quick_input_initial_help"),
    // Wave 3t
    ("dark_2026_modern", "05_02_explorer_row_focused_active"),
    ("dark_2026_modern", "05_03_explorer_row_blurred_inactive"),
    ("dark_2026_modern", "05_04_explorer_tree_filter_highlight"),
    ("dark_2026_modern", "06_02_search_sidebar_input_focus"),
    ("dark_2026_modern", "06_04_settings_select_dropdown_open"),
    ("dark_2026_modern", "08_01_search_widget_replace_expanded"),
    ("dark_modern_classic", "06_02_search_sidebar_input_focus"),
    ("dark_modern_classic", "06_04_settings_select_dropdown_open"),
    ("dark_modern_classic", "08_01_search_widget_replace_expanded"),
    ("light_2026_modern", "02_05_breadcrumb_segment_hover"),
    // Wave 3u
    ("dark_2026_modern", "02_06_breadcrumb_symbol_dropdown_open"),
    ("dark_2026_modern", "03_04_ctx_explorer_src_folder"),
    ("dark_modern_classic", "02_06_breadcrumb_symbol_dropdown_open"),
    ("dark_modern_classic", "03_04_ctx_explorer_src_folder"),
    ("dark_modern_classic", "03_09_ctx_panel_header"),
];

/// Non-regression structural-only lock verified on live Electron 1.151.1 goldens
/// (`structural_diff_ratio <= 0.005` and `missing_ink_boxes == 0`, pending centroid/fg fixes
/// into `LOCKED_PASSING_CELLS`).
const LOCKED_STRUCTURAL_CELLS: &[(&str, &str)] = &[
    ("dark_2026_modern", "01_02_titlebar_layout_mousedown_pressed"),
    ("dark_2026_modern", "03_05_ctx_explorer_blank"),
    ("dark_2026_modern", "05_01_explorer_header_hover_4_actions"),
    ("dark_2026_modern", "05_03_explorer_row_blurred_inactive"),
    ("dark_2026_modern", "08_04_debug_viewlet_header_and_launch_bar"),
    ("light_2026_modern", "01_02_titlebar_layout_mousedown_pressed"),
    ("light_2026_modern", "03_05_ctx_explorer_blank"),
    ("light_2026_modern", "05_03_explorer_row_blurred_inactive"),
    ("light_2026_modern", "08_04_debug_viewlet_header_and_launch_bar"),
    ("dark_modern_classic", "05_01_explorer_header_hover_4_actions"),
    ("dark_modern_classic", "05_02_explorer_row_focused_active"),
    ("dark_modern_classic", "08_04_debug_viewlet_header_and_launch_bar"),
    ("dark_2026_modern", "01_04_activity_bar_card_idle"),
    ("dark_2026_modern", "02_01_connected_tabs_idle"),
    ("dark_2026_modern", "05_02_explorer_row_focused_active"),
    ("dark_2026_modern", "08_03_extensions_list_item_real_icon"),
    ("dark_modern_classic", "01_02_titlebar_layout_mousedown_pressed"),
    ("dark_modern_classic", "01_04_activity_bar_card_idle"),
    ("dark_modern_classic", "01_06_status_bar_indent_hover_and_quickpick"),
    ("dark_modern_classic", "02_01_connected_tabs_idle"),
    ("dark_modern_classic", "05_03_explorer_row_blurred_inactive"),
    ("dark_modern_classic", "08_03_extensions_list_item_real_icon"),
    ("light_2026_modern", "01_04_activity_bar_card_idle"),
    ("light_2026_modern", "02_01_connected_tabs_idle"),
    ("light_2026_modern", "05_01_explorer_header_hover_4_actions"),
    ("light_2026_modern", "05_02_explorer_row_focused_active"),
    ("light_2026_modern", "08_03_extensions_list_item_real_icon"),
    ("dark_2026_modern", "01_01_titlebar_layout_hover_tooltip"),
    ("dark_2026_modern", "01_03_command_center_hover"),
    ("dark_2026_modern", "03_02_ctx_command_center"),
    ("dark_2026_modern", "06_03_settings_editor_badge_checkbox"),
    ("dark_2026_modern", "08_06_bottom_panel_problems_and_output_toolbar"),
    ("dark_modern_classic", "02_03_tab_right_click_menu"),
    ("dark_modern_classic", "03_01_ctx_titlebar_blank"),
    ("dark_modern_classic", "03_02_ctx_command_center"),
    ("dark_modern_classic", "03_05_ctx_explorer_blank"),
    ("dark_modern_classic", "03_07_ctx_editor_canvas_escape_restore"),
    ("dark_modern_classic", "06_03_settings_editor_badge_checkbox"),
    ("dark_modern_classic", "08_05_classic_and_modern_tab_close_visibility"),
    // Wave 3j
    ("dark_modern_classic", "01_01_titlebar_layout_hover_tooltip"),
    ("light_2026_modern", "01_01_titlebar_layout_hover_tooltip"),
    ("dark_modern_classic", "01_03_command_center_hover"),
    ("light_2026_modern", "01_03_command_center_hover"),
    ("dark_2026_modern", "01_05_activity_bar_search_hover_tooltip"),
    ("dark_modern_classic", "01_05_activity_bar_search_hover_tooltip"),
    ("light_2026_modern", "01_05_activity_bar_search_hover_tooltip"),
    ("light_2026_modern", "03_02_ctx_command_center"),
    ("dark_modern_classic", "03_06_ctx_editor_tab_submenu"),
    ("dark_2026_modern", "03_10_ctx_terminal_canvas"),
    ("light_2026_modern", "03_10_ctx_terminal_canvas"),
    ("dark_2026_modern", "06_01_editor_find_replace_aa_active"),
    ("light_2026_modern", "06_01_editor_find_replace_aa_active"),
    ("dark_2026_modern", "06_02_search_sidebar_input_focus"),
    ("light_2026_modern", "06_02_search_sidebar_input_focus"),
    ("light_2026_modern", "06_03_settings_editor_badge_checkbox"),
    ("dark_2026_modern", "06_04_settings_select_dropdown_open"),
    ("dark_modern_classic", "06_04_settings_select_dropdown_open"),
    ("light_2026_modern", "06_04_settings_select_dropdown_open"),
    ("dark_2026_modern", "08_01_search_widget_replace_expanded"),
    ("dark_modern_classic", "08_01_search_widget_replace_expanded"),
    ("light_2026_modern", "08_01_search_widget_replace_expanded"),
    ("dark_2026_modern", "08_02_scm_commit_autogrow_and_split_button"),
    ("light_2026_modern", "08_02_scm_commit_autogrow_and_split_button"),
    // Wave 3k
    ("dark_modern_classic", "02_02_inactive_tab_hover_close_x"),
    ("dark_2026_modern", "03_01_ctx_titlebar_blank"),
    ("light_2026_modern", "03_01_ctx_titlebar_blank"),
    ("dark_modern_classic", "03_10_ctx_terminal_canvas"),
    ("dark_2026_modern", "05_04_explorer_tree_filter_highlight"),
    ("dark_modern_classic", "05_04_explorer_tree_filter_highlight"),
    ("light_2026_modern", "05_04_explorer_tree_filter_highlight"),
    ("dark_2026_modern", "05_05_explorer_tree_scroll_active_scrollbar"),
    ("dark_modern_classic", "05_05_explorer_tree_scroll_active_scrollbar"),
    ("light_2026_modern", "05_05_explorer_tree_scroll_active_scrollbar"),
    ("dark_2026_modern", "05_06_explorer_tree_scroll_settled_fade"),
    ("dark_modern_classic", "05_06_explorer_tree_scroll_settled_fade"),
    ("light_2026_modern", "05_06_explorer_tree_scroll_settled_fade"),
    ("dark_2026_modern", "07_04_notification_toast_button_hover"),
    ("dark_modern_classic", "03_03_ctx_activity_bar_icon"),
    ("dark_modern_classic", "03_08_ctx_scm_modified_file"),
    ("dark_2026_modern", "03_08_ctx_scm_modified_file"),
    ("light_2026_modern", "03_08_ctx_scm_modified_file"),
    ("dark_modern_classic", "04_03_quick_input_focused_gear_keycaps"),
    ("dark_2026_modern", "04_03_quick_input_focused_gear_keycaps"),
    ("dark_modern_classic", "04_04_quick_input_hover_nonselected_row"),
    ("dark_2026_modern", "04_04_quick_input_hover_nonselected_row"),
    ("dark_modern_classic", "06_01_editor_find_replace_aa_active"),
    ("dark_modern_classic", "07_02_terminal_list_hover_right_click"),
    ("dark_2026_modern", "01_06_status_bar_indent_hover_and_quickpick"),
    ("light_2026_modern", "01_06_status_bar_indent_hover_and_quickpick"),
    ("light_2026_modern", "02_03_tab_right_click_menu"),
    ("dark_2026_modern", "02_06_breadcrumb_symbol_dropdown_open"),
    ("dark_modern_classic", "02_06_breadcrumb_symbol_dropdown_open"),
    ("light_2026_modern", "02_06_breadcrumb_symbol_dropdown_open"),
    ("dark_2026_modern", "03_06_ctx_editor_tab_submenu"),
    ("light_2026_modern", "03_06_ctx_editor_tab_submenu"),
    ("dark_2026_modern", "03_07_ctx_editor_canvas_escape_restore"),
    ("light_2026_modern", "03_07_ctx_editor_canvas_escape_restore"),
    ("dark_2026_modern", "03_09_ctx_panel_header"),
    ("dark_modern_classic", "03_09_ctx_panel_header"),
    ("light_2026_modern", "03_09_ctx_panel_header"),
    ("dark_2026_modern", "04_02_quick_input_view_prefix_highlights"),
    ("dark_modern_classic", "04_02_quick_input_view_prefix_highlights"),
    ("light_2026_modern", "04_02_quick_input_view_prefix_highlights"),
    ("light_2026_modern", "04_03_quick_input_focused_gear_keycaps"),
    ("light_2026_modern", "04_04_quick_input_hover_nonselected_row"),
    ("dark_2026_modern", "04_06_quick_input_customize_layout_scrolled"),
    ("dark_2026_modern", "02_03_tab_right_click_menu"),
    ("dark_2026_modern", "02_04_breadcrumbs_idle"),
    ("dark_2026_modern", "03_03_ctx_activity_bar_icon"),
    ("light_2026_modern", "03_03_ctx_activity_bar_icon"),
    ("dark_2026_modern", "04_01_quick_input_initial_help"),
    ("dark_modern_classic", "04_01_quick_input_initial_help"),
    ("dark_modern_classic", "04_06_quick_input_customize_layout_scrolled"),
    ("light_2026_modern", "04_06_quick_input_customize_layout_scrolled"),
    ("dark_2026_modern", "07_02_terminal_list_hover_right_click"),
    ("light_2026_modern", "07_02_terminal_list_hover_right_click"),
    ("dark_modern_classic", "08_02_scm_commit_autogrow_and_split_button"),
    ("dark_modern_classic", "08_06_bottom_panel_problems_and_output_toolbar"),
    ("dark_2026_modern", "03_04_ctx_explorer_src_folder"),
    ("dark_modern_classic", "03_04_ctx_explorer_src_folder"),
    ("light_2026_modern", "03_04_ctx_explorer_src_folder"),
    ("dark_modern_classic", "04_05_quick_input_customize_layout_top"),
    ("dark_2026_modern", "07_03_sidebar_sash_hover_drag"),
    ("dark_modern_classic", "07_03_sidebar_sash_hover_drag"),
    ("light_2026_modern", "07_03_sidebar_sash_hover_drag"),
    // Wave 3p
    ("dark_2026_modern", "02_02_inactive_tab_hover_close_x"),
    ("light_2026_modern", "02_02_inactive_tab_hover_close_x"),
    ("dark_modern_classic", "06_02_search_sidebar_input_focus"),
    ("dark_2026_modern", "08_05_classic_and_modern_tab_close_visibility"),
    ("light_2026_modern", "08_05_classic_and_modern_tab_close_visibility"),
    // Wave 3q
    ("dark_2026_modern", "02_05_breadcrumb_segment_hover"),
    ("dark_2026_modern", "07_01_panel_tab_hover_and_switch"),
    ("dark_modern_classic", "02_04_breadcrumbs_idle"),
    ("dark_modern_classic", "02_05_breadcrumb_segment_hover"),
    ("dark_modern_classic", "07_01_panel_tab_hover_and_switch"),
    ("light_2026_modern", "02_04_breadcrumbs_idle"),
    ("light_2026_modern", "08_06_bottom_panel_problems_and_output_toolbar"),
    // Wave 3r
    ("light_2026_modern", "07_04_notification_toast_button_hover"),
    // Wave 3s
    ("light_2026_modern", "04_01_quick_input_initial_help"),
    // Wave 3t
    ("light_2026_modern", "02_05_breadcrumb_segment_hover"),
    // Wave 3u
    ("dark_modern_classic", "07_04_notification_toast_button_hover"),
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_json(rel: &str) -> Value {
    let p = repo_root().join(rel);
    let raw = std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("missing required spec `{}`: {e}", p.display()));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("invalid JSON `{}`: {e}", p.display()))
}

fn build_ui_pair_fixture(spec: &Value, tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("rscode-uipair-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let ws = root.join("ui-pair-ws");
    std::fs::create_dir_all(&ws).expect("mkdir ui-pair-ws");

    let files = spec["fixture"]["files"].as_object().expect("fixture.files");
    for (rel, content) in files {
        let dst = ws.join(rel);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent).expect("mkdir parent");
        }
        std::fs::write(&dst, content.as_str().expect("file text")).expect("write fixture file");
    }

    let git_ok = Command::new("git")
        .current_dir(&ws)
        .args(["init", "-q"])
        .status()
        .is_ok_and(|s| s.success());
    if git_ok {
        // Match capture-vscode-ui-pairs.mjs:255–258 for real line attribution.
        assert!(Command::new("git").current_dir(&ws).args(["add", "."]).status().unwrap().success());
        assert!(Command::new("git").current_dir(&ws).args([
            "-c", "user.name=UI Pair Fixture", "-c", "user.email=uipair@example.com",
            "commit", "--no-gpg-sign", "-q", "-m", "initial fixture",
        ]).status().unwrap().success());
    }
    if let Some(mods) = spec["fixture"]["modified_contents"].as_object() {
        for (rel, content) in mods {
            std::fs::write(ws.join(rel), content.as_str().expect("mod text")).expect("write modified file");
        }
    }
    ws
}

fn prepare_vsix_extensions_dir(tag: &str) -> PathBuf {
    let ext_dir = std::env::temp_dir().join(format!("rscode-ext-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&ext_dir);
    std::fs::create_dir_all(&ext_dir).expect("mkdir extensions dir");
    let fixtures_dir = repo_root().join("specs/ui-pairs/fixtures/vsix");
    if fixtures_dir.is_dir() {
        let registry = rscode_vsix::ExtensionRegistry::new(&ext_dir);
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&fixtures_dir)
            .expect("read vsix fixtures dir")
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "vsix"))
            .collect();
        entries.sort();
        for vsix in entries {
            registry
                .install_vsix_file(&vsix)
                .unwrap_or_else(|e| panic!("install fixture vsix `{}`: {e}", vsix.display()));
        }
    }
    ext_dir
}

fn make_workbench(mode: &str, ws: PathBuf, ext_dir: PathBuf) -> (Harness<WorkbenchApp>, WorkbenchColors) {
    reset_focus_zone_state();
    reset_floating_menu_state();
    reset_hover_tooltip_state();
    clear_post_menu_close_hover_pointer();

    // The recorded accessibility state is visible in 03_10 and 07_02 in all three modes.
    let (jsonc, pkg) = match mode {
        "dark_2026_modern" => (
            r#"{ "workbench.colorTheme": "Dark 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default", "editor.fontSize": 13, "editor.tabSize": 4, "editor.minimap.enabled": true, "files.autoSave": "afterDelay", "workbench.hover.delay": 150, "editor.accessibilitySupport": "on" }"#,
            ThemePackage::dark_2026(),
        ),
        "light_2026_modern" => (
            r#"{ "workbench.colorTheme": "Light 2026", "workbench.experimental.modernUI": true, "window.density.layout": "default", "editor.fontSize": 13, "editor.tabSize": 4, "editor.minimap.enabled": true, "files.autoSave": "afterDelay", "workbench.hover.delay": 150, "editor.accessibilitySupport": "on" }"#,
            ThemePackage::light_2026(),
        ),
        "dark_modern_classic" => (
            r#"{ "workbench.colorTheme": "Default Dark Modern", "workbench.experimental.modernUI": false, "editor.fontSize": 13, "editor.tabSize": 4, "editor.minimap.enabled": true, "files.autoSave": "afterDelay", "workbench.hover.delay": 150, "editor.accessibilitySupport": "on" }"#,
            ThemePackage::dark_modern(),
        ),
        other => panic!("unknown mode `{other}`"),
    };

    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    // Pin Platform::MacOs across all host OSes for deterministic keycap & shortcut replay.
    let mut app = WorkbenchApp::with_options(vec![ws], Platform::MacOs, None, None, false);
    app.set_font_kinds(kinds);
    app.native_menubar_active = true;
    app.menu_bar_visibility = MenuBarVisibility::Hidden;
    app.apply_settings_jsonc(Some(jsonc), None).expect("apply settings");
    app.panel_visible = false;
    // layout.ts PANEL_SIZE, floatingPanels.css:90,113. The same bottom panel loses
    // both card margins in Classic (07_01 records 299px vs Modern's 291px).
    app.panel_height = rscode_workbench::DEFAULT_PANEL_HEIGHT
        - rscode_workbench::vsc_ui::STROKE_THICKNESS - 2.0 * app.shell_metrics().spacing;
    app.set_extensions_dir(ext_dir);

    let mut h = Harness::with(
        Setup::new().size(1280.0, 800.0).scale(1.0).fonts(fonts).motion(false),
        app,
    );
    // Wait briefly for real background `git` subprocess so `01_04` badge `1` and `05_02` `M` populate.
    h.app.execute_command(CommandId::VIEW_SCM);
    h.app.refresh_git_scm();
    for _ in 0..80 {
        std::thread::sleep(Duration::from_millis(10));
        h.advance(Duration::from_millis(20));
        if h.app.scm_view().uncommitted_badge_str().is_some() {
            break;
        }
    }
    h.app.execute_command(CommandId::VIEW_EXPLORER);
    h.settle();
    (h, pkg.colors)
}

fn find_label(h: &Harness<WorkbenchApp>, needle: &str, in_rect: Option<Rect>) -> Option<Element> {
    h.all(Role::Label).into_iter().find(|e| {
        let ok_name = e.name().is_some_and(|n| n.contains(needle));
        let ok_rect = in_rect.is_none_or(|r| {
            let (cx, cy) = e.center();
            r.contains(cx, cy)
        });
        ok_name && ok_rect
    })
}

fn menu_item_point(h: &Harness<WorkbenchApp>, nth: usize, text_match: Option<&str>) -> Option<(f32, f32)> {
    let mr = floating_menu::active_menu_rect()?;
    if let Some(needle) = text_match
        && let Some(el) = find_label(h, needle, Some(mr))
    {
        return Some(el.center());
    }
    Some((mr.x + mr.w * 0.5, mr.y + 6.0 + (nth as f32 + 0.5) * 24.0))
}

fn submenu_item_point(nth: usize) -> Option<(f32, f32)> {
    let sr = floating_menu::active_submenu_rect()?;
    Some((sr.x + sr.w * 0.5, sr.y + 6.0 + (nth as f32 + 0.5) * 24.0))
}

fn sidebar_row_point(h: &Harness<WorkbenchApp>, needle: &str) -> (f32, f32) {
    let sr = h.app.last_layout.side_bar_rect.unwrap_or(Rect::new(48.0, 35.0, 300.0, 740.0));
    find_label(h, needle, Some(sr))
        .map(|el| el.center())
        .unwrap_or((sr.x + 80.0, sr.y + 60.0))
}

fn tab_point(h: &Harness<WorkbenchApp>, name: &str) -> (f32, f32) {
    let er = h.app.last_layout.editor_rect;
    let bar = Rect::new(er.x, er.y, er.w, 34.0);
    find_label(h, name, Some(bar))
        .map(|el| el.center())
        .unwrap_or((er.x + 80.0, er.y + 18.0))
}

fn parse_shortcut_str(raw: &str) -> Option<Shortcut> {
    let mut parts = Vec::new();
    for part in raw.split('+') {
        match part {
            "Meta" | "Cmd" => parts.push("cmd".to_owned()),
            "Alt" | "Option" => parts.push("alt".to_owned()),
            "Shift" => parts.push("shift".to_owned()),
            "Control" | "Ctrl" => parts.push("ctrl".to_owned()),
            other => parts.push(other.to_ascii_lowercase()),
        }
    }
    Shortcut::parse(&parts.join("-"))
}

fn parse_glyph_boxes(frame: &Value) -> Vec<GlyphBox> {
    let Some(arr) = frame.get("glyph_boxes").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let kind = GlyphBoxKind::parse(item.get("kind")?.as_str()?)?;
            let lr = item.get("local_rect")?;
            let fg_rgb = item
                .get("fg_hex")
                .and_then(Value::as_str)
                .and_then(Rgba8::parse_vscode_hex)
                .map_or([0xFF, 0xFF, 0xFF], |c| [c.r, c.g, c.b]);
            let font_weight = item
                .get("font_weight")
                .and_then(Value::as_str)
                .and_then(|s| s.parse().ok())
                .unwrap_or(400);
            Some(GlyphBox {
                kind,
                text: item.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
                x: lr.get("x")?.as_f64()?,
                y: lr.get("y")?.as_f64()?,
                width: lr.get("width")?.as_f64()?,
                height: lr.get("height")?.as_f64()?,
                fg_rgb,
                font_weight,
            })
        })
        .collect()
}

fn export_crop_rgb(snap: &Snapshot, crop: (u32, u32, u32, u32), bg: Rgba8) -> RgbImage {
    let (sx, sy, cw, ch) = crop;
    let mut data = vec![0u8; cw as usize * ch as usize * 3];
    for y in 0..ch {
        for x in 0..cw {
            let c = if sx + x < snap.width && sy + y < snap.height {
                Rgba8::rgb(snap.pixels[((sy + y) * snap.width + (sx + x)) as usize] & 0x00FF_FFFF)
            } else {
                bg
            };
            let i = (y as usize * cw as usize + x as usize) * 3;
            data[i] = c.r;
            data[i + 1] = c.g;
            data[i + 2] = c.b;
        }
    }
    RgbImage { width: cw, height: ch, data }
}

fn crop_box_of(frame: &Value) -> (u32, u32, u32, u32) {
    let cb = &frame["crop_box"];
    (
        cb["x"].as_f64().expect("cb.x").round().max(0.0) as u32,
        cb["y"].as_f64().expect("cb.y").round().max(0.0) as u32,
        cb["width"].as_f64().expect("cb.width").round().max(1.0) as u32,
        cb["height"].as_f64().expect("cb.height").round().max(1.0) as u32,
    )
}

fn collect_crop_actual_glyph_boxes(
    h: &Harness<WorkbenchApp>,
    crop: (u32, u32, u32, u32),
) -> Vec<GlyphBox> {
    let (cx, cy, cw, ch) = crop;
    let cx0 = cx as f32;
    let cy0 = cy as f32;
    let cx1 = (cx + cw) as f32;
    let cy1 = (cy + ch) as f32;
    let mut out = Vec::new();
    let push_clipped = |out: &mut Vec<GlyphBox>, r: Rect, text: String| {
        if out.len() >= 5000 || r.w < 1.0 || r.h < 1.0 {
            return;
        }
        let x0 = r.x.max(cx0);
        let y0 = r.y.max(cy0);
        let x1 = (r.x + r.w).min(cx1);
        let y1 = (r.y + r.h).min(cy1);
        if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
            return;
        }
        out.push(GlyphBox {
            kind: GlyphBoxKind::Text,
            text,
            x: f64::from(x0 - cx0),
            y: f64::from(y0 - cy0),
            width: f64::from(x1 - x0),
            height: f64::from(y1 - y0),
            fg_rgb: [0xFF, 0xFF, 0xFF],
            font_weight: 400,
        });
    };
    for el in h.all(Role::Label) {
        let r = el.rect();
        if r.w >= 2.0 && r.h >= 2.0 {
            push_clipped(&mut out, r, el.name().unwrap_or_default().to_owned());
        }
    }
    for role in [Role::TextInput, Role::Button] {
        for el in h.all(role) {
            let r = el.rect();
            let inner = Rect::new(r.x + 3.0, r.y + 3.0, r.w - 6.0, r.h - 6.0);
            if inner.w >= 2.0 && inner.h >= 2.0 {
                push_clipped(&mut out, inner, el.name().unwrap_or_default().to_owned());
            }
        }
    }
    for (r, text) in h.app.collect_visible_canvas_ink_boxes() {
        push_clipped(&mut out, r, text);
    }
    out
}

fn dismiss_startup_toast_via_ui(h: &mut Harness<WorkbenchApp>) {
    let close_ch = char::from_u32(60022).unwrap_or('×').to_string();
    let corner = Rect::new(1180.0, 560.0, 100.0, 220.0);
    for _ in 0..3 {
        let dismiss_pt = h
            .all(Role::Label)
            .into_iter()
            .filter(|el| {
                let (cx, cy) = el.center();
                corner.contains(cx, cy)
                    && el
                        .name()
                        .is_some_and(|n| n == close_ch.as_str() || n == "×")
            })
            .max_by(|a, b| a.center().0.total_cmp(&b.center().0))
            .map(|el| el.center());
        if let Some(pt) = dismiss_pt {
            h.click_at(pt);
            h.settle();
        } else {
            break;
        }
    }
}

fn find_explorer_blank_point(h: &Harness<WorkbenchApp>, sb: Rect) -> (f32, f32) {
    // Target the Explorer folders pane blank area ABOVE `OUTLINE`/`TIMELINE` headers
    // (`anchor: bottom_center`).
    let outline_y = find_label(h, "Outline", Some(sb))
        .or_else(|| find_label(h, "OUTLINE", Some(sb)))
        .or_else(|| find_label(h, "Timeline", Some(sb)))
        .or_else(|| find_label(h, "TIMELINE", Some(sb)))
        .map(|el| el.rect().y);
    let y = outline_y
        .map(|oy| (oy - 36.0).max(sb.y + 160.0))
        .unwrap_or(sb.y + sb.h - 100.0);
    (sb.x + sb.w * 0.5, y)
}

fn find_preferences_bounds(h: &Harness<WorkbenchApp>, er: Rect) -> Rect {
    if h.app.preferences_modal_open() {
        rscode_workbench::preferences_modal::preferences_modal_rect(
            1280.0,
            800.0,
            h.app.settings_editor.modal_maximized,
        )
    } else {
        er
    }
}

fn find_settings_search_point(h: &Harness<WorkbenchApp>, er: Rect) -> (f32, f32) {
    let bounds = find_preferences_bounds(h, er);
    let top_band = Rect::new(bounds.x, bounds.y, bounds.w, 120.0);
    h.all(Role::TextInput)
        .into_iter()
        .find(|el| {
            let (cx, cy) = el.center();
            // The Search sidebar remains mounted behind the modal.
            top_band.contains(cx, cy) && el.rect().x >= bounds.x
        })
        .map(|el| el.center())
        .unwrap_or((bounds.x + bounds.w * 0.5, bounds.y + 62.0))
}

fn find_settings_autosave_select_point(h: &Harness<WorkbenchApp>, er: Rect) -> (f32, f32) {
    let bounds = find_preferences_bounds(h, er);
    let anchor_y = find_label(h, "Auto Save", Some(bounds))
        .or_else(|| find_label(h, "files.autoSave", Some(bounds)))
        .map(|el| el.rect().y);
    if let Some(ay) = anchor_y {
        // The enum select dropdown sits just below the `Auto Save` description inside the row.
        for candidate in ["off", "afterDelay", "onFocusChange", "onWindowChange"] {
            let row_band = Rect::new(bounds.x + 180.0, ay, bounds.w - 180.0, 120.0);
            if let Some(el) = find_label(h, candidate, Some(row_band)) {
                return el.center();
            }
        }
        return (bounds.x + 320.0, ay + 54.0);
    }
    (bounds.x + 320.0, bounds.y + 220.0)
}

fn find_widget_toggle_replace_point(h: &Harness<WorkbenchApp>, er: Rect) -> (f32, f32) {
    let zone = Rect::new(er.x + er.w - 600.0, er.y, 220.0, 140.0);
    let chev_r = char::from_u32(60086).unwrap_or('▸').to_string();
    let chev_d = char::from_u32(60084).unwrap_or('▾').to_string();
    find_label(h, &chev_r, Some(zone))
        .or_else(|| find_label(h, &chev_d, Some(zone)))
        .or_else(|| find_label(h, "▸", Some(zone)))
        .or_else(|| find_label(h, "▾", Some(zone)))
        .map(|el| el.center())
        .unwrap_or((er.x + er.w - 548.0, er.y + 72.0))
}

fn find_widget_toggle_match_case_point(h: &Harness<WorkbenchApp>, er: Rect) -> (f32, f32) {
    let zone = Rect::new(er.x + er.w - 600.0, er.y, 460.0, 140.0);
    find_label(h, "Aa", Some(zone))
        .map(|el| el.center())
        .unwrap_or((er.x + er.w - 383.0, er.y + 72.0))
}

fn resolve_target_point(h: &Harness<WorkbenchApp>, target: &Value) -> (f32, f32) {
    let semantic = target["semantic"].as_str().unwrap_or_default();
    let ox = target["offset_x"].as_f64().unwrap_or(0.0) as f32;
    let oy = target["offset_y"].as_f64().unwrap_or(0.0) as f32;
    let nth = target["nth"].as_u64().unwrap_or(0) as usize;
    let text_match = target["text_match"].as_str();

    if target["kind"].as_str() == Some("point") {
        return (
            target["x"].as_f64().unwrap_or(640.0) as f32,
            target["y"].as_f64().unwrap_or(786.0) as f32,
        );
    }

    let tb = h.app.last_layout.title_bar_rect.unwrap_or(Rect::new(0.0, 0.0, 1280.0, 35.0));
    let ab = h.app.last_layout.activity_bar_rect.unwrap_or(Rect::new(0.0, 35.0, 48.0, 743.0));
    let sb = h.app.last_layout.side_bar_rect.unwrap_or(Rect::new(48.0, 35.0, 300.0, 743.0));
    let er = h.app.last_layout.editor_rect;
    let pn = h.app.last_layout.panel_rect.unwrap_or(Rect::new(er.x, 505.0, er.w, 295.0));
    let st = h.app.last_layout.status_bar_rect.unwrap_or(Rect::new(0.0, 778.0, 1280.0, 22.0));
    let cc = h.app.last_command_center_rect.unwrap_or(Rect::new(499.0, 6.0, 282.0, 22.0));

    match semantic {
        "statusbar.blank" => (st.x + st.w * 0.5, st.y + st.h * 0.5),
        "statusbar.indentation" => find_label(h, "Spaces:", Some(st))
            .map(|e| e.center())
            .unwrap_or((st.x + st.w - 180.0, st.y + st.h * 0.5)),
        "titlebar.customize_layout" => (tb.x + tb.w - 101.0, tb.y + tb.h * 0.5),
        "titlebar.layout_toggle_primary" => (tb.x + tb.w - 75.0, tb.y + tb.h * 0.5),
        "titlebar.blank" => (tb.x + tb.w - 98.0, tb.y + tb.h * 0.5 + 2.0),
        "titlebar.command_center" => (cc.x + cc.w * 0.5, cc.y + cc.h * 0.5),
        "activitybar.explorer" => (ab.x + ab.w * 0.5, ab.y + 24.0),
        "activitybar.search" => (ab.x + ab.w * 0.5, ab.y + 68.0),
        "tab:README.md" => tab_point(h, "README.md"),
        "tab:app.ts" => tab_point(h, "app.ts"),
        "breadcrumb.segment:1" => (er.x + 110.0, er.y + 44.0),
        "breadcrumb.segment:2" => (er.x + 180.0, er.y + 44.0),
        "explorer.header" => (sb.x + sb.w * 0.5, sb.y + 48.0),
        "explorer.row:src" => {
            let cy = sidebar_row_point(h, "src").1;
            (sb.x + ox.max(40.0), cy)
        }
        "explorer.row:src/app.ts" => sidebar_row_point(h, "app.ts"),
        "explorer.row:src/modules" => sidebar_row_point(h, "modules"),
        "explorer.blank" => {
            let (bx, by) = find_explorer_blank_point(h, sb);
            (bx - 1.0, by - 1.0)
        }
        "editor.canvas" => {
            let er = h.app.last_layout.editor_rect;
            (er.x + 70.0 + ox.max(80.0), er.y + 57.0 + oy.max(40.0))
        }
        "scm.row:src/lib.rs" => {
            let cy = sidebar_row_point(h, "lib.rs").1;
            (sb.x + ox.max(60.0), cy)
        }
        "panel.header" => {
            let bar = Rect::new(pn.x, pn.y, pn.w, 40.0);
            find_label(h, "PROBLEMS", Some(bar))
                .or_else(|| find_label(h, "Problems", Some(bar)))
                .map(|e| e.center())
                .unwrap_or((pn.x + 48.0, pn.y + 18.0))
        }
        "panel.tab:OUTPUT" => find_label(h, "OUTPUT", Some(pn))
            .or_else(|| find_label(h, "Output", Some(pn)))
            .map(|e| e.center())
            .unwrap_or((pn.x + 110.0, pn.y + 18.0)),
        "terminal.canvas" => (pn.x + ox.max(120.0) + 1.0, pn.y + 35.0 + oy.max(50.0)),
        "terminal.list_item:1" => (pn.x + pn.w - 80.0, pn.y + 78.0),
        "quickinput.list" => h
            .app
            .quick_input_rect()
            .map(|r| (r.x + r.w * 0.5, r.y + r.h * 0.5))
            .unwrap_or((640.0, 200.0)),
        "find.toggle_replace" => find_widget_toggle_replace_point(h, er),
        "find.toggle_match_case" => find_widget_toggle_match_case_point(h, er),
        "search.input" => (sb.x + sb.w * 0.5, sb.y + 52.0),
        "search.replace_input" => (sb.x + sb.w * 0.5, sb.y + 84.0),
        "search.toggle_replace" => (sb.x + 10.0, sb.y + 56.0),
        "settings.search" => find_settings_search_point(h, er),
        "settings.select:files.autoSave" => find_settings_autosave_select_point(h, er),
        "sash.sidebar" => (sb.x + sb.w, sb.y + 220.0),
        "sash.sidebar_dragged" => (sb.x + sb.w + ox, sb.y + 220.0),
        "toast.primary_button" => find_label(h, "Allow", None)
            .and_then(|label| h.app.notifications.rects.action_rects.iter()
                .map(|(_, _, rect)| rect)
                .find(|r| r.contains(label.center().0, label.center().1)))
            .map(|r| (r.x + r.w * 0.5, r.y + r.h * 0.5))
            .expect("visible Allow button"),
        "toast.dismiss" => (1252.0, 675.0),
        s if s.starts_with("menu.item:") => menu_item_point(h, nth, text_match)
            .unwrap_or((640.0, 400.0)),
        s if s.starts_with("submenu.item:") => submenu_item_point(nth).unwrap_or((640.0, 400.0)),
        s if s.starts_with("quickinput.row:") => h
            .app
            .quick_input_rect()
            .map(|r| (r.x + r.w * 0.5, r.y + 44.0 + (nth as f32 + 0.5) * 22.0))
            .unwrap_or((640.0, 120.0)),
        _ => (640.0, 400.0),
    }
}

fn expand_folder_by_name(h: &mut Harness<WorkbenchApp>, name: &str) {
    let rel = match name {
        "src" => PathBuf::from("src"),
        "modules" => PathBuf::from("src/modules"),
        other => PathBuf::from(other),
    };
    let already_open = h
        .app
        .workspace_index
        .as_ref()
        .is_some_and(|idx| idx.expanded_paths().iter().any(|p| p == &rel));
    if !already_open {
        let pt = sidebar_row_point(h, name);
        h.click_at(pt);
        h.settle();
    }
}

fn pick(h: &mut Harness<WorkbenchApp>, shortcut: Shortcut, query: &str) {
    h.shortcut(shortcut);
    h.settle();
    h.type_text(query);
    h.settle();
    assert_eq!(h.app.quick_input_items()[0].label, query);
    h.key(Key::Enter);
    h.settle();
}

fn open_pinned(h: &mut Harness<WorkbenchApp>, name: &str) {
    pick(h, Shortcut::command('p'), name);
    let pt = tab_point(h, name);
    h.click_at(pt);
    h.click_at(pt);
    h.settle();
}

// capture-vscode-ui-pairs.mjs runs suites 01–03 in the same window before Quick Input.
fn seed_quick_input_history(h: &mut Harness<WorkbenchApp>) {
    for (shortcut, query) in [
        (Shortcut::command('p'), "README.md"),
        (Shortcut::command('p'), "app.ts"),
        (Shortcut::command('p').shift(), "View: Toggle Terminal"),
        (Shortcut::command('p').shift(), "View: Toggle Maximized Panel"),
    ] {
        pick(h, shortcut, query);
    }
    // 03_10's fuzzy command maximizes the panel. Suite 04 only presses Escape.
    assert!(h.app.last_layout.panel_rect.is_some());
    assert_eq!(h.app.last_layout.editor_rect.h, 0.0);
}

fn run_step(h: &mut Harness<WorkbenchApp>, step: &Value, last_mouse_pos: &mut (f32, f32)) {
    match step["action"].as_str().unwrap_or_default() {
        "open_file" => {
            if let Some(f) = step["file"].as_str() {
                open_pinned(h, f.rsplit('/').next().unwrap());
            }
        }
        "ensure_activity_view" => {
            let label = step["label"].as_str().unwrap_or_default();
            let ab = h
                .app
                .last_layout
                .activity_bar_rect
                .unwrap_or(Rect::new(0.0, 35.0, 48.0, 743.0));
            let is_modern = h.app.shell_metrics().is_modern();
            let pad_y = if is_modern { 4.0 } else { 0.0 };
            let step_h = if is_modern { 44.0 } else { 48.0 };
            let item_h = if is_modern { 36.0 } else { 48.0 };
            let slot_idx = match label {
                "Explorer" => Some(0_usize),
                "Search" => Some(1),
                "Source Control" => Some(2),
                "Run and Debug" => Some(3),
                "Extensions" => Some(4),
                _ => None,
            };
            let target_view = match label {
                "Explorer" => Some(rscode_workbench::ActivityView::Explorer),
                "Search" => Some(rscode_workbench::ActivityView::Search),
                "Source Control" => Some(rscode_workbench::ActivityView::SourceControl),
                "Run and Debug" => Some(rscode_workbench::ActivityView::Debug),
                "Extensions" => Some(rscode_workbench::ActivityView::Extensions),
                _ => None,
            };
            if let (Some(idx), Some(want)) = (slot_idx, target_view)
                && !(h.app.side_bar_visible && h.app.activity_view == want)
            {
                let pt = (
                    ab.x + ab.w * 0.5,
                    ab.y + pad_y + (idx as f32) * step_h + item_h * 0.5,
                );
                h.click_at(pt);
                // Park pointer off the Activity Bar icon so its hover tooltip never occludes
                // the newly opened viewlet (e.g. `08_02` SCM / `08_04` Run and Debug).
                let neutral = (640.0, 786.0);
                h.move_to(neutral);
                *last_mouse_pos = neutral;
                if want == rscode_workbench::ActivityView::Extensions {
                    for _ in 0..80 {
                        std::thread::sleep(Duration::from_millis(10));
                        h.advance(Duration::from_millis(20));
                        // Installation and background bitmap decoding finish on separate frames.
                        let extensions = &h.app.extensions;
                        if extensions.installed_keys.len() >= 3
                            && extensions.installed_keys.iter().all(|key| extensions.icon_cache.get_list_icon(key).is_some())
                        {
                            break;
                        }
                    }
                }
            }
            h.settle();
        }
        "expand_explorer_folder" => {
            if let Some(name) = step["name"].as_str() {
                expand_folder_by_name(h, name);
            }
        }
        "run_command" => match step["command"].as_str().unwrap_or_default() {
            "Search: Ensure Replace Expanded" => {
                if !h.app.search_view.replace_expanded {
                    let sb = h
                        .app
                        .last_layout
                        .side_bar_rect
                        .unwrap_or(Rect::new(48.0, 35.0, 300.0, 743.0));
                    h.click_at((sb.x + 10.0, sb.y + 56.0));
                    h.advance(Duration::from_millis(250));
                }
            }
            "Problems: Focus on Problems View" => {
                h.key(Key::Escape);
                h.advance(Duration::from_millis(100));
                h.shortcut(Shortcut::command('m').shift());
                h.advance(Duration::from_millis(450));
            }
            command => {
                match command {
                    "View: Toggle Terminal" => {
                        h.key(Key::Escape);
                        h.advance(Duration::from_millis(120));
                        let target = serde_json::json!({"semantic": "titlebar.command_center"});
                        h.click_at(resolve_target_point(h, &target));
                        h.settle();
                        h.type_text(&format!(">{command}"));
                        h.advance(Duration::from_millis(400));
                        assert_eq!(h.app.quick_input_items()[0].label, command);
                        let row = serde_json::json!({"semantic": "quickinput.row:0"});
                        *last_mouse_pos = resolve_target_point(h, &row);
                        h.click_at(*last_mouse_pos);
                    }
                    "Terminal: Create New Terminal" => {
                        h.shortcut(Shortcut::parse("ctrl-shift-`").unwrap());
                    }
                    // The recorded MRU identifies the result of Electron's fuzzy query.
                    "View: Toggle Panel" => pick(h, Shortcut::command('p').shift(), "View: Toggle Maximized Panel"),
                    "View: Customize Layout" => {
                        let target = serde_json::json!({"semantic": "titlebar.customize_layout"});
                        *last_mouse_pos = resolve_target_point(h, &target);
                        h.click_at(*last_mouse_pos);
                    }
                    _ => panic!("unknown command {command}"),
                }
                // capture-vscode-ui-pairs.mjs:864 starts the wait after command dispatch.
                h.frame();
                h.advance(Duration::from_millis(650));
            }
        },
        "move_to" => {
            let pt = resolve_target_point(h, &step["target"]);
            let steps = step["steps"].as_u64().unwrap_or(1).max(1) as usize;
            if steps > 1 {
                let start = *last_mouse_pos;
                for i in 1..=steps {
                    let t = i as f32 / steps as f32;
                    let cur = (start.0 + (pt.0 - start.0) * t, start.1 + (pt.1 - start.1) * t);
                    h.move_to(cur);
                    h.advance(Duration::from_millis(20));
                }
            } else {
                h.move_to(pt);
            }
            *last_mouse_pos = pt;
            h.frame();
        }
        "hover_dwell_ms" => {
            let ms = step["ms"].as_u64().unwrap_or(100).min(1500);
            h.advance(Duration::from_millis(ms));
        }
        "mouse_down" => {
            let pt = resolve_target_point(h, &step["target"]);
            h.press_at(pt);
            *last_mouse_pos = pt;
            h.frame();
        }
        "mouse_up" => {
            let pt = resolve_target_point(h, &step["target"]);
            h.release_at(pt);
            *last_mouse_pos = pt;
            h.frame();
        }
        "click" => {
            let pt = resolve_target_point(h, &step["target"]);
            h.click_at(pt);
            *last_mouse_pos = pt;
            h.frame();
        }
        "right_click" => {
            let pt = resolve_target_point(h, &step["target"]);
            h.secondary_click_at(pt);
            *last_mouse_pos = pt;
            h.frame();
        }
        "type_text" => {
            if let Some(txt) = step["text"].as_str() {
                h.type_text(txt);
                h.frame();
            }
        }
        "key_press" => {
            if let Some(k) = step["key"].as_str() {
                match k {
                    "Escape" => { let _ = h.key(Key::Escape); }
                    "Enter" => { let _ = h.key(Key::Enter); }
                    "Tab" => { let _ = h.key(Key::Tab); }
                    other => {
                        if let Some(sc) = parse_shortcut_str(other) {
                            h.shortcut(sc);
                        }
                    }
                }
                h.frame();
            }
        }
        "scroll_wheel" => {
            let pt = resolve_target_point(h, &step["target"]);
            let dy = step["delta_y"].as_f64().expect("wheel delta") as f32;
            // scrollableElement.ts:23,535 normalizes a wheel notch to 50 CSS pixels.
            let dy = if dy == 0.0 { 0.0 } else { dy.signum() * 50.0 };
            h.scroll_at(pt, 0.0, dy);
            h.frame();
        }
        "capture_frame" => {}
        _ => {}
    }
}

fn sample_rgb_u32(snap: &Snapshot, x: f32, y: f32) -> Rgba8 {
    let px = (x.round() as isize).clamp(0, snap.width as isize - 1) as u32;
    let py = (y.round() as isize).clamp(0, snap.height as isize - 1) as u32;
    Rgba8::rgb(snap.pixels[(py * snap.width + px) as usize] & 0x00FF_FFFF)
}

fn rgb_close(a: Rgba8, b: Rgba8, tol: u8) -> bool {
    a.r.abs_diff(b.r) <= tol && a.g.abs_diff(b.g) <= tol && a.b.abs_diff(b.b) <= tol
}

fn assert_has_rgb_in_crop(img: &RgbImage, target: Rgba8, tol: u8, label: &str) {
    let mut found = false;
    for px in img.data.as_chunks::<3>().0 {
        if rgb_close(Rgba8 { r: px[0], g: px[1], b: px[2], a: 255 }, target, tol) {
            found = true;
            break;
        }
    }
    assert!(found, "{label}: expected RGB #{:02X}{:02X}{:02X} (±{tol}) inside crop", target.r, target.g, target.b);
}

#[test]
fn replay_all_144_ui_pair_frames_and_audit() {
    let manifest = load_json("specs/vscode-1.151.1-ui-pairs.json");
    let suites: Vec<Value> = SUITES
        .iter()
        .map(|s| load_json(&format!("specs/ui-pairs/{s}.steps.json")))
        .collect();
    let out_root = std::env::var_os("RSCODE_UI_PAIR_OUT_DIR").map_or_else(
        || repo_root().join("target/visual-audit/ui-pair-crops"),
        PathBuf::from,
    );
    let triptychs_root = out_root
        .parent()
        .map_or_else(|| repo_root().join("target/visual-audit/triptychs"), |p| p.join("triptychs"));
    let ext_dir = prepare_vsix_extensions_dir("uipair-gate");

    let mut total = 0usize;
    let mut live_exact_passed = 0usize;
    let mut idle_titlebar_snap: Option<Vec<u32>> = None;
    let mut actual_dom_rects: Vec<Value> = Vec::new();
    let mut actual_dom_swatches: Vec<Value> = Vec::new();
    let push_rect = |out: &mut Vec<Value>, mode: &str, id: &str, r: Rect| {
        out.push(serde_json::json!({
            "mode": mode,
            "contract_id": id,
            "rect": { "x": r.x, "y": r.y, "width": r.w, "height": r.h }
        }));
    };

    for mode in MODES {
        // capture-vscode-ui-pairs.mjs creates a fresh Git workspace per mode (blame.ts:201).
        let ws = build_ui_pair_fixture(&manifest, "gate");
        let mode_frames = manifest["modes"][mode]["frames"]
            .as_object()
            .unwrap_or_else(|| panic!("missing frames for mode `{mode}`"));
        assert_eq!(mode_frames.len(), 48, "{mode}: must have 48 frames");

        let mut previous = None;
        for suite_json in &suites {
            let is_startup_toast_suite = suite_json["frames"]
                .as_array()
                .is_some_and(|fs| {
                    fs.iter().any(|f| {
                        f.get("capture_phase").and_then(Value::as_str) == Some("startup_toast")
                    })
                });
            let (mut h, colors) = previous.take().unwrap_or_else(|| {
                let (mut h, colors) = make_workbench(mode, ws.clone(), ext_dir.clone());
                // capture-vscode-ui-pairs.mjs:1181–1196 dismisses the startup toast once.
                dismiss_startup_toast_via_ui(&mut h);
                (h, colors)
            });
            let mut last_mouse_pos = (640.0_f32, 400.0_f32);
            let suite_name = suite_json["suite"].as_str().unwrap_or_default();
            // 06_04 closes app.ts with Meta+W. 07_02 records Markdown in the status bar.
            if suite_name == "06_find_search_settings_forms" {
                open_pinned(&mut h, "README.md");
            }
            let is_tabs_suite = suite_name == "02_modern_connected_tabs_breadcrumbs";
            let is_suite_08 = suite_name == "08_blindspot_panels_and_extensions";
            if suite_name == "04_quick_input_highlights_gear_keycaps" {
                seed_quick_input_history(&mut h);
            }
            if is_tabs_suite || suite_name == "03_ten_zone_context_menus_and_submenus" {
                // Match VS Code tab ordering `[app.ts, README.md]` with `app.ts` active organically.
                open_pinned(&mut h, "app.ts");
                open_pinned(&mut h, "README.md");
                h.settle();
                let pt = tab_point(&h, "app.ts");
                h.click_at(pt);
                h.settle();
                h.move_to((640.0, 786.0));
                last_mouse_pos = (640.0, 786.0);
                h.advance(Duration::from_millis(300));
            } else if is_suite_08 {
                open_pinned(&mut h, "README.md");
                open_pinned(&mut h, "lib.rs");
                open_pinned(&mut h, "app.ts");
                h.settle();
                let pt = tab_point(&h, "app.ts");
                h.click_at(pt);
                h.settle();
                h.move_to((640.0, 786.0));
                last_mouse_pos = (640.0, 786.0);
            } else if let Some(setup_steps) = suite_json["setup"].as_array() {
                for step in setup_steps {
                    run_step(&mut h, step, &mut last_mouse_pos);
                }
            }
            for frame_entry in suite_json["frames"].as_array().expect("suite.frames") {
                let frame_id = frame_entry["frame_id"].as_str().expect("frame_id");
                let mframe = mode_frames
                    .get(frame_id)
                    .unwrap_or_else(|| panic!("missing manifest frame {mode}/{frame_id}"));
                let golden_path = repo_root().join(mframe["path"].as_str().expect("golden path"));
                assert!(
                    golden_path.is_file(),
                    "missing required live golden PNG `{}`",
                    golden_path.display()
                );

                // For startup toast capture phase, construct a real workspace with `.vscode/tasks.json`
                // containing `"runOn": "folderOpen"` so `WorkbenchApp::with_options` emits the toast organically.
                if is_startup_toast_suite
                    && frame_entry.get("capture_phase").and_then(Value::as_str)
                        == Some("startup_toast")
                {
                    let toast_ws = build_ui_pair_fixture(&manifest, "t");
                    std::fs::create_dir_all(toast_ws.join(".vscode")).expect("mkdir .vscode");
                    std::fs::write(
                        toast_ws.join(".vscode/tasks.json"),
                        r#"{
  "version": "2.0.0",
  "tasks": [
    {
      "label": "Echo Greeting",
      "type": "shell",
      "command": "echo ok",
      "runOptions": { "runOn": "folderOpen" }
    }
  ]
}"#,
                    )
                    .expect("write tasks.json");
                    let (th, _) = make_workbench(mode, toast_ws, ext_dir.clone());
                    h = th;
                }

                if frame_id == "01_02_titlebar_layout_mousedown_pressed" {
                    idle_titlebar_snap = Some(h.snapshot().pixels.clone());
                }

                for step in frame_entry["steps"].as_array().expect("frame.steps") {
                    // Replay Electron's actual pointer within each target, including fractional DOM centers.
                    if step["action"] == "right_click"
                        || step["action"] == "scroll_wheel" {
                        let recorded = mframe["resolved_steps"].as_array().unwrap().iter()
                            .find(|s| s["action"] == step["action"] && s["semantic"] == step["target"]["semantic"])
                            .expect("recorded Electron pointer");
                        let mut resolved = step.clone();
                        resolved["target"]["kind"] = "point".into();
                        resolved["target"]["x"] = recorded["x"].as_f64().unwrap().floor().into();
                        resolved["target"]["y"] = recorded["y"].as_f64().unwrap().floor().into();
                        run_step(&mut h, &resolved, &mut last_mouse_pos);
                    } else {
                        run_step(&mut h, step, &mut last_mouse_pos);
                    }
                }

                if frame_id == "03_10_ctx_terminal_canvas" {
                    // Harness time advances independently of the background git blame process.
                    let attributed = |h: &Harness<WorkbenchApp>| h.all(Role::Label).iter()
                        .any(|el| el.name().is_some_and(|n| n.starts_with("UI Pair Fixture (")));
                    for _ in 0..200 {
                        if attributed(&h) { break; }
                        std::thread::sleep(Duration::from_millis(10));
                        h.frame();
                    }
                    assert!(attributed(&h), "{mode}: Git attribution did not arrive");
                }
                if frame_id == "06_02_search_sidebar_input_focus" {
                    for _ in 0..200 {
                        if !h.app.search_view.is_searching() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                        h.advance(Duration::from_millis(20));
                    }
                    assert!(!h.app.search_view.is_searching(), "search timed out");
                    h.settle(); // Drain the worker's final batch before sampling.
                    assert!(h.app.search_view.results.total_matches() > 0);
                }
                let crop = crop_box_of(mframe);
                let actual = export_crop_rgb(h.snapshot(), crop, colors.editor_bg);
                let out_path = out_root.join(mode).join(format!("{frame_id}.png"));
                actual.save_png(&out_path).expect("save ui-pair crop PNG");

                // Tier 1B: live-Electron structural/swatch/geometry/state-machine assertions.
                match frame_id {
                    "01_02_titlebar_layout_mousedown_pressed" => {
                        if let Some(prev) = idle_titlebar_snap.take() {
                            assert_ne!(
                                h.snapshot().pixels,
                                prev,
                                "{mode}/{frame_id}: MouseDown must visually change titlebar button state"
                            );
                        }
                    }
                    "01_03_command_center_hover" => {
                        let cc = h.app.last_command_center_rect.expect("cc rect");
                        let cx = cc.x + cc.w * 0.5;
                        assert!(
                            (cx - 666.0).abs() <= 1.0,
                            "{mode}: cc center_x={cx} drifted from live Electron 666.0"
                        );
                        let tb_px = sample_rgb_u32(h.snapshot(), 200.0, 17.0);
                        actual_dom_swatches.push(serde_json::json!({
                            "mode": mode,
                            "surface_id": "titlebar_bg",
                            "hex": format!("#{:02X}{:02X}{:02X}", tb_px.r, tb_px.g, tb_px.b),
                        }));
                        if mode == "dark_2026_modern" {
                            if let Some(r) = h.app.last_layout.title_bar_rect {
                                push_rect(&mut actual_dom_rects, mode, "shell.titlebar", r);
                            }
                            push_rect(&mut actual_dom_rects, mode, "shell.command_center", cc);
                            if let Some(r) = h.app.last_layout.activity_bar_rect {
                                push_rect(&mut actual_dom_rects, mode, "shell.activitybar", r);
                            }
                            if let Some(r) = h.app.last_layout.side_bar_rect {
                                push_rect(&mut actual_dom_rects, mode, "shell.sidebar", r);
                            }
                            push_rect(&mut actual_dom_rects, mode, "shell.editor", h.app.last_layout.editor_rect);
                            if let Some(r) = h.app.last_layout.status_bar_rect {
                                push_rect(&mut actual_dom_rects, mode, "shell.statusbar", r);
                            }
                        }
                        if mode != "dark_modern_classic" {
                            let bg_px = sample_rgb_u32(h.snapshot(), 200.0, 17.0);
                            assert!(
                                rgb_close(bg_px, colors.title_bar_bg, 3),
                                "{mode}: titlebar bg {:?} != {:?}", bg_px, colors.title_bar_bg
                            );
                        }
                    }
                    "01_04_activity_bar_card_idle" => {
                        let exp_icon = match mode {
                            "dark_2026_modern" => Rgba8::rgb(0xEDEDED),
                            "light_2026_modern" => Rgba8::rgb(0x3B3B3B),
                            _ => Rgba8::rgb(0xD7D7D7),
                        };
                        assert_has_rgb_in_crop(&actual, exp_icon, 6, &format!("{mode}/{frame_id} active icon"));
                        assert_eq!(
                            h.app.scm_view().uncommitted_badge_str(),
                            Some("1"),
                            "{mode}/{frame_id}: git modified src/lib.rs must populate SCM badge '1'"
                        );
                    }
                    "02_02_inactive_tab_hover_close_x" => {
                        let tp = tab_point(&h, "README.md");
                        let bg_px = sample_rgb_u32(h.snapshot(), tp.0 - 30.0, tp.1 - 8.0);
                        actual_dom_swatches.push(serde_json::json!({
                            "mode": mode,
                            "surface_id": "editor_tab_hover_bg",
                            "hex": format!("#{:02X}{:02X}{:02X}", bg_px.r, bg_px.g, bg_px.b),
                        }));
                    }
                    "02_03_tab_right_click_menu" => {
                        if let Some(mr) = floating_menu::active_menu_rect() {
                            push_rect(&mut actual_dom_rects, mode, "floating_menu.container", mr);
                        }
                    }
                    "03_01_ctx_titlebar_blank" => {
                        if let Some(mr) = floating_menu::active_menu_rect() {
                            let px = sample_rgb_u32(h.snapshot(), mr.x + 8.0, mr.y + 4.0);
                            actual_dom_swatches.push(serde_json::json!({
                                "mode": mode,
                                "surface_id": "floating_menu_bg",
                                "hex": format!("#{:02X}{:02X}{:02X}", px.r, px.g, px.b),
                            }));
                        }
                    }
                    "07_01_panel_tab_hover_and_switch" => {
                        if let Some(pr) = h.app.last_layout.panel_rect {
                            if mode == "dark_2026_modern" {
                                push_rect(&mut actual_dom_rects, mode, "shell.panel", pr);
                            }
                            if let Some(el) = find_label(&h, "OUTPUT", Some(Rect::new(pr.x, pr.y, pr.w, 40.0)))
                                .or_else(|| find_label(&h, "Output", Some(Rect::new(pr.x, pr.y, pr.w, 40.0))))
                            {
                                let c = el.center();
                                let px = sample_rgb_u32(h.snapshot(), c.0, pr.y + 9.0);
                                actual_dom_swatches.push(serde_json::json!({
                                    "mode": mode,
                                    "surface_id": "panel_tab_hover_bg",
                                    "hex": format!("#{:02X}{:02X}{:02X}", px.r, px.g, px.b),
                                }));
                            }
                        }
                    }
                    "08_01_search_widget_replace_expanded" => {
                        let sb = h.app.last_layout.side_bar_rect.unwrap_or(Rect::new(48.0, 35.0, 300.0, 743.0));
                        let px = sample_rgb_u32(h.snapshot(), sb.x + 12.0, sb.y + 200.0);
                        actual_dom_swatches.push(serde_json::json!({
                            "mode": mode,
                            "surface_id": "search_sidebar_bg",
                            "hex": format!("#{:02X}{:02X}{:02X}", px.r, px.g, px.b),
                        }));
                        let search = &h.app.search_view;
                        push_rect(&mut actual_dom_rects, mode, "search.input", search.query_rect.expect("Search field"));
                        push_rect(&mut actual_dom_rects, mode, "search.replace_input", search.replace_rect.expect("Replace field"));
                    }
                    "08_02_scm_commit_autogrow_and_split_button" => {
                        let sb = h.app.last_layout.side_bar_rect.unwrap_or(Rect::new(48.0, 35.0, 300.0, 743.0));
                        let px = sample_rgb_u32(h.snapshot(), sb.x + 12.0, sb.y + 240.0);
                        actual_dom_swatches.push(serde_json::json!({
                            "mode": mode,
                            "surface_id": "scm_sidebar_bg",
                            "hex": format!("#{:02X}{:02X}{:02X}", px.r, px.g, px.b),
                        }));
                        let field = h.app.scm_view().commit_input_rect.expect("commit message field");
                        push_rect(&mut actual_dom_rects, mode, "scm.commit_input", field);
                    }
                    "02_01_connected_tabs_idle" => {
                        let g = h.app.editor_groups.active_group().expect("active group");
                        assert_eq!(g.active_tab, 0, "{mode}: app.ts must be active tab 0");
                        assert!(g.tabs[0].rel_path.ends_with("app.ts"), "{mode}: tab[0] must be app.ts");
                    }
                    "04_02_quick_input_view_prefix_highlights" => {
                        let items = h.app.quick_input_items();
                        assert_eq!(items[0].inline_group, Some("recently used"));
                        assert_eq!(items[2].inline_group, Some("other commands"));
                        assert!(
                            items.iter().any(|it| it.label.starts_with("View:")),
                            "{mode}/{frame_id}: >View: must show localized 'View: ...' labels"
                        );
                        assert!(
                            items.iter().any(|it| it.hint.contains('⌘')),
                            "{mode}/{frame_id}: macOS Command Palette hints must emit '⌘' for split keycaps"
                        );
                        let hl = match mode {
                            "light_2026_modern" => Rgba8::rgb(0x0069CC),
                            "dark_2026_modern" => Rgba8::rgb(0x48A0C7),
                            _ => Rgba8::rgb(0x2AAAFF),
                        };
                        assert_has_rgb_in_crop(&actual, hl, 6, &format!("{mode}/{frame_id} highlight"));
                    }
                    "04_03_quick_input_focused_gear_keycaps" => {
                        let items = h.app.quick_input_items();
                        assert!(
                            items.iter().any(|it| it.label == "View: Close All Editor Groups"),
                            "{mode}/{frame_id}: >View: Close All must match 'View: Close All Editor Groups'"
                        );
                        assert!(
                            items.iter().any(|it| it.label == "View: Close All Editors"),
                            "{mode}/{frame_id}: >View: Close All must match 'View: Close All Editors'"
                        );
                        assert!(
                            items.iter().any(|it| it.hint == "⌘K ⇧⌘W"),
                            "{mode}/{frame_id}: Close All Editor Groups hint must be split macOS chord '⌘K ⇧⌘W'"
                        );
                    }
                    "05_02_explorer_row_focused_active" => {
                        assert_has_rgb_in_crop(&actual, colors.focus_border.opaque(), 24, &format!("{mode}/{frame_id} focusBorder"));
                    }
                    "06_01_editor_find_replace_aa_active" => {
                        assert!(h.app.find_widget.replace_expanded, "{mode}/{frame_id}: Replace row must expand");
                        assert!(h.app.find_widget.case_sensitive, "{mode}/{frame_id}: Aa Match Case must be active");
                    }
                    "07_04_notification_toast_button_hover" => {
                        assert_has_rgb_in_crop(
                            &actual,
                            colors.button.background.opaque(),
                            28,
                            &format!("{mode}/{frame_id} primary toast button accent blue"),
                        );
                        assert_has_rgb_in_crop(
                            &actual,
                            colors.button.foreground.opaque(),
                            10,
                            &format!("{mode}/{frame_id} primary toast button fg"),
                        );
                    }
                    "05_04_explorer_tree_filter_highlight" => {
                        assert!(h.app.explorer_panes.ux.filter.open);
                        assert!(!h.app.find_widget.open, "list.find must not open editor Replace");
                    }
                    "05_05_explorer_tree_scroll_active_scrollbar" => {
                        let expanded = h
                            .app
                            .workspace_index
                            .as_ref()
                            .map(|idx| idx.expanded_paths())
                            .unwrap_or_default();
                        assert!(
                            expanded.iter().any(|p| p == Path::new("src")),
                            "{mode}/{frame_id}: `src` must be deterministically expanded"
                        );
                        assert!(
                            expanded.iter().any(|p| p == Path::new("src/modules")),
                            "{mode}/{frame_id}: `src/modules` must be deterministically expanded"
                        );
                    }
                    _ => {}
                }

                // Compare directly against live VS Code 1.151.1 Electron golden PNG (no self-baseline),
                // using two-sided tight glyph-ink exclusion (matching `m21_fullwindow_live_gate`).
                let golden = RgbImage::load_png(&golden_path).expect("decode live Electron golden PNG");
                let glyph_boxes = parse_glyph_boxes(mframe);
                let actual_boxes = collect_crop_actual_glyph_boxes(&h, crop);
                let actual_boxes_json: Vec<Value> = actual_boxes
                    .iter()
                    .map(|b| {
                        serde_json::json!({
                            "kind": b.kind.as_str(),
                            "text": b.text,
                            "x": b.x,
                            "y": b.y,
                            "width": b.width,
                            "height": b.height,
                        })
                    })
                    .collect();
                let boxes_path = out_root.join(mode).join(format!("{frame_id}.actual_boxes.json"));
                let _ = std::fs::write(
                    &boxes_path,
                    serde_json::to_string(&actual_boxes_json).expect("serialize actual_boxes"),
                );
                let live_metrics = audit_dual_two_sided(
                    RgbView { width: golden.width, height: golden.height, data: &golden.data },
                    RgbView { width: actual.width, height: actual.height, data: &actual.data },
                    &glyph_boxes,
                    &actual_boxes,
                );
                if live_metrics.passed {
                    live_exact_passed += 1;
                } else {
                    let failed_glyph_rects: Vec<(f64, f64, f64, f64)> = live_metrics
                        .glyph_checks
                        .iter()
                        .filter(|c| !c.passed)
                        .map(|c| (c.x, c.y, c.width, c.height))
                        .collect();
                    let (diag, _) = triptych::render_diagnostic_triptych_with_audit(
                        &golden,
                        &actual,
                        &glyph_boxes,
                        &actual_boxes,
                        &failed_glyph_rects,
                    );
                    let _ = diag.save_png(&triptychs_root.join(mode).join(format!("{frame_id}.png")));
                }
                // ADR-0012 Lock 4: Strict full-audit ratchet (`assert!(live_metrics.passed)`).
                if LOCKED_PASSING_CELLS.contains(&(mode, frame_id)) {
                    assert!(
                        live_metrics.passed,
                        "{mode}/{frame_id}: LOCKED_PASSING_CELLS cell regressed: reasons={:?}",
                        live_metrics.failure_reasons
                    );
                }
                // Preserved v0.3.4 structural-only non-regression guard pending centroid/fg fixes.
                if LOCKED_STRUCTURAL_CELLS.contains(&(mode, frame_id)) {
                    assert!(
                        live_metrics.structural_diff_ratio <= 0.005
                            && live_metrics.missing_ink_boxes == 0,
                        "{mode}/{frame_id}: LOCKED_STRUCTURAL_CELLS cell regressed: diff={:.4}%, miss={}",
                        live_metrics.structural_diff_ratio * 100.0,
                        live_metrics.missing_ink_boxes
                    );
                }
                match (mode, frame_id) {
                    ("dark_2026_modern", "07_04_notification_toast_button_hover") => {
                        assert!(
                            live_metrics.structural_diff_ratio <= 0.10,
                            "{mode}/{frame_id}: toast hover regressed: diff={:.2}% > 10.00%",
                            live_metrics.structural_diff_ratio * 100.0
                        );
                    }
                    ("light_2026_modern", "07_04_notification_toast_button_hover")
                    | ("dark_modern_classic", "07_04_notification_toast_button_hover") => {
                        assert!(
                            live_metrics.structural_diff_ratio <= 0.22,
                            "{mode}/{frame_id}: toast hover regressed: diff={:.2}% > 22.00%",
                            live_metrics.structural_diff_ratio * 100.0
                        );
                    }
                    ("dark_2026_modern", "04_02_quick_input_view_prefix_highlights")
                    | ("light_2026_modern", "04_02_quick_input_view_prefix_highlights")
                    | ("dark_2026_modern", "04_04_quick_input_hover_nonselected_row")
                    | ("light_2026_modern", "04_04_quick_input_hover_nonselected_row") => {
                        assert!(
                            live_metrics.merged_keycap_gaps <= 2,
                            "{mode}/{frame_id}: merged_keycap_gaps regressed: {} > 2",
                            live_metrics.merged_keycap_gaps
                        );
                    }
                    ("dark_2026_modern", "04_03_quick_input_focused_gear_keycaps")
                    | ("light_2026_modern", "04_03_quick_input_focused_gear_keycaps") => {
                        assert!(
                            live_metrics.merged_keycap_gaps <= 3,
                            "{mode}/{frame_id}: merged_keycap_gaps regressed: {} > 3",
                            live_metrics.merged_keycap_gaps
                        );
                    }
                    ("dark_modern_classic", "04_02_quick_input_view_prefix_highlights")
                    | ("dark_modern_classic", "04_04_quick_input_hover_nonselected_row") => {
                        assert!(
                            live_metrics.merged_keycap_gaps <= 6,
                            "{mode}/{frame_id}: merged_keycap_gaps regressed: {} > 6",
                            live_metrics.merged_keycap_gaps
                        );
                    }
                    ("dark_modern_classic", "04_03_quick_input_focused_gear_keycaps") => {
                        assert!(
                            live_metrics.merged_keycap_gaps <= 8,
                            "{mode}/{frame_id}: merged_keycap_gaps regressed: {} > 8",
                            live_metrics.merged_keycap_gaps
                        );
                    }
                    _ => {}
                }
                total += 1;

                if let Some(teardown) = frame_entry.get("teardown").and_then(Value::as_array) {
                    for step in teardown {
                        run_step(&mut h, step, &mut last_mouse_pos);
                    }
                }
            }
            // Preserve Explorer expansion and wheel offset through Search and the sash drag.
            if matches!(suite_name, "05_explorer_focus_blur_toolbar_scroll" | "06_find_search_settings_forms") {
                previous = Some((h, colors));
            }
        }
        let _ = std::fs::remove_dir_all(ws.parent().unwrap_or(&ws));
    }
    let _ = std::fs::remove_dir_all(&ext_dir);
    let rects_path = out_root
        .parent()
        .map_or_else(|| repo_root().join("target/visual-audit/dom-actual-rects.json"), |p| p.join("dom-actual-rects.json"));
    if let Some(parent) = rects_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(
        &rects_path,
        serde_json::to_string_pretty(&actual_dom_rects).expect("serialize dom-actual-rects"),
    );
    let swatches_path = out_root
        .parent()
        .map_or_else(|| repo_root().join("target/visual-audit/dom-actual-swatches.json"), |p| p.join("dom-actual-swatches.json"));
    let _ = std::fs::write(
        &swatches_path,
        serde_json::to_string_pretty(&actual_dom_swatches).expect("serialize dom-actual-swatches"),
    );
    assert_eq!(total, 144, "must replay and evaluate all 3 × 48 = 144 frames");
    eprintln!(
        "ui-pair live-Electron replay complete: {total}/144 replayed, {live_exact_passed}/144 strict live_metrics.passed, locked_passing_cells={}, locked_structural_cells={}",
        LOCKED_PASSING_CELLS.len(),
        LOCKED_STRUCTURAL_CELLS.len()
    );
}

#[test]
fn full_window_pixel_check_and_smoke_steps_contract() {
    let steps_path = repo_root().join("specs/ui-steps/smoke.steps.json");
    let suite = pixel_check::load_ui_step_suite(&steps_path)
        .expect("specs/ui-steps/smoke.steps.json must validate");
    assert_eq!(suite.viewport, [1280, 800]);
    assert!(suite.frames.len() >= 4);

    let g = RgbImage::filled(1280, 800, [0x12, 0x13, 0x14]);
    let mut a = RgbImage::filled(1280, 800, [0x12, 0x13, 0x14]);
    let ok = pixel_check::pixel_check_full_window(
        RgbView { width: g.width, height: g.height, data: &g.data },
        RgbView { width: a.width, height: a.height, data: &a.data },
        &[],
    );
    assert!(ok.passed);

    // Partial ROI must fail full-window check explicitly.
    let small = RgbImage::filled(400, 300, [0x12, 0x13, 0x14]);
    let bad_dim = pixel_check::pixel_check_full_window(
        RgbView { width: small.width, height: small.height, data: &small.data },
        RgbView { width: small.width, height: small.height, data: &small.data },
        &[],
    );
    assert!(!bad_dim.passed);

    // Structural drift > 0.5% must fail full-window check and mark heatmap red.
    for y in 40..240 {
        for x in 260..360 {
            a.set_pixel(x, y, [0x22, 0x24, 0x26]);
        }
    }
    let bad = pixel_check::pixel_check_full_window(
        RgbView { width: g.width, height: g.height, data: &g.data },
        RgbView { width: a.width, height: a.height, data: &a.data },
        &[],
    );
    assert!(!bad.passed);
    let hm = pixel_check::render_diff_heatmap(&g, &a, &[]);
    let px = hm.pixel(300, 120);
    assert!(px[0] > 170 && px[1] < 60, "expected red heatmap mismatch px, got {px:?}");
}
