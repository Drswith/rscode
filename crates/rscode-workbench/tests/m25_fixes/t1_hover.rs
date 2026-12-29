//! Deterministic M25-T1 (`DRS-376`, Fixes #4 + #5) hover delay, per-bar `HoverGroup`
//! isolation, pointerless below-cursor Explorer row hover, and same-frame caret alignment tests.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use cpui::{App, Color, Rect, Side, Style, Ui};
use cpui_test::{Harness, Role, Setup};
use rscode_theme::{IconThemeProvider, VsCodeIconTheme, WorkbenchColors};
use rscode_workbench::vsc_ui::{
    HoverGroup, tooltip::with_hover_group, VscHoverTooltip, VscPalette, active_tooltip_id, hover_caret_render_count,
    last_hover_caret_rect, reset_hover_tooltip_state, set_active_vsc_palette,
};
use rscode_workbench::{PanelTab, WorkbenchApp};
use rscode_workspace::Platform;

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn make_temp_workspace(tag: &str) -> PathBuf {
    let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "rscode-m25-t1-{tag}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("create src dir");
    fs::write(dir.join("README.md"), "# M25 Hover Test\n").expect("write README.md");
    fs::write(dir.join("src/app.ts"), "export const x = 1;\n").expect("write src/app.ts");
    dir
}

fn make_macos_workbench(ws: PathBuf) -> Harness<WorkbenchApp> {
    reset_hover_tooltip_state();
    let mut fonts = cpui_test::fonts();
    let kinds = WorkbenchApp::configure_fonts(&mut fonts);
    let mut app = WorkbenchApp::with_options(vec![ws], Platform::MacOs, None, None, false);
    app.set_font_kinds(kinds);
    app.native_menubar_active = true;
    app.side_bar_visible = true;
    app.panel_visible = true;
    app.panel_tab = PanelTab::Terminal;
    let mut h = Harness::with(Setup::new().size(1280, 800).scale(1.0).fonts(fonts).motion(false), app);
    h.settle();
    h
}

fn find_label_center_in(h: &Harness<WorkbenchApp>, text: &str, region: Rect) -> Option<(f32, f32)> {
    h.all(Role::Label).into_iter().find_map(|el| {
        let c = el.center();
        (el.name() == Some(text) && region.contains(c.0, c.1)).then_some(c)
    })
}

fn park_and_cool(h: &mut Harness<WorkbenchApp>) {
    h.move_to((700.0, 400.0));
    h.advance(Duration::from_millis(600));
    h.frame();
    assert!(active_tooltip_id().is_none(), "tooltip must close when parked on editor canvas");
}

#[test]
fn m25_t1_default_macos_hover_delay_blocks_at_200ms_and_shows_at_1550ms() {
    let ws = make_temp_workspace("delay");
    let mut h = make_macos_workbench(ws.clone());

    let sb_rect = h.app.last_layout.primary_outer_rect.expect("primary sidebar rect");
    let ab_rect = h.app.last_layout.activity_bar_rect.expect("activity bar rect");
    let panel_rect = h.app.last_layout.panel_rect.expect("panel rect");
    let status_rect = h.app.last_layout.status_bar_rect.expect("status bar rect");

    let icons = VsCodeIconTheme::builtin();
    let plus_glyph = icons.codicon_char("add").expect("add codicon").to_string();
    let search_glyph = icons.codicon_char("search").expect("search codicon").to_string();

    let explorer_row = find_label_center_in(&h, "README.md", sb_rect)
        .expect("README.md row visible in Explorer");
    let panel_tab = find_label_center_in(&h, "Output", panel_rect)
        .expect("Output tab visible in panel");
    let panel_header = Rect::new(panel_rect.x, panel_rect.y, panel_rect.w, 40.0);
    let term_plus = find_label_center_in(&h, &plus_glyph, panel_header)
        .expect("terminal + button visible in panel header");
    let activity_search = find_label_center_in(&h, &search_glyph, ab_rect)
        .expect("Search icon visible in Activity Bar");
    let status_item = find_label_center_in(&h, "TypeScript", status_rect)
        .or_else(|| find_label_center_in(&h, "Rust", status_rect))
        .or_else(|| find_label_center_in(&h, "UTF-8", status_rect))
        .expect("status bar item visible");

    for (name, pt) in [
        ("Explorer row", explorer_row),
        ("Panel tab", panel_tab),
        ("Terminal +", term_plus),
        ("Activity Bar Search", activity_search),
        ("Status bar item", status_item),
    ] {
        park_and_cool(&mut h);
        h.move_to(pt);
        h.advance(Duration::from_millis(200));
        assert!(
            active_tooltip_id().is_none(),
            "{name} must NOT show tooltip at 200ms under default macOS 1500ms delay"
        );
        h.advance(Duration::from_millis(1350));
        assert!(
            active_tooltip_id().is_some(),
            "{name} MUST show tooltip at 1550ms under default macOS 1500ms delay"
        );
    }

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn m25_t1_cross_bar_hover_does_not_inherit_warm_window() {
    let ws = make_temp_workspace("isolation");
    let mut h = make_macos_workbench(ws.clone());

    let sb_rect = h.app.last_layout.primary_outer_rect.expect("primary sidebar rect");
    let ab_rect = h.app.last_layout.activity_bar_rect.expect("activity bar rect");
    let panel_rect = h.app.last_layout.panel_rect.expect("panel rect");
    let panel_header = Rect::new(panel_rect.x, panel_rect.y, panel_rect.w, 40.0);

    let icons = VsCodeIconTheme::builtin();
    let search_glyph = icons.codicon_char("search").expect("search codicon").to_string();
    let files_glyph = icons.codicon_char("files").expect("files codicon").to_string();
    let plus_glyph = icons.codicon_char("add").expect("add codicon").to_string();

    let activity_search = find_label_center_in(&h, &search_glyph, ab_rect)
        .expect("Search icon in Activity Bar");
    let activity_files = find_label_center_in(&h, &files_glyph, ab_rect)
        .expect("Explorer icon in Activity Bar");
    let explorer_row = find_label_center_in(&h, "README.md", sb_rect)
        .expect("README.md row in Explorer");
    let term_plus = find_label_center_in(&h, &plus_glyph, panel_header)
        .expect("terminal + button in panel header");
    let panel_tab = find_label_center_in(&h, "Output", panel_rect)
        .expect("Output tab in panel");

    // Warm up Activity Bar Search.
    h.move_to(activity_search);
    h.advance(Duration::from_millis(1550));
    assert!(active_tooltip_id().is_some(), "Activity Bar tooltip should be active");

    // Same-bar warm handoff within ActivityBar succeeds immediately.
    h.move_to(activity_files);
    h.frame();
    assert!(
        active_tooltip_id().is_some(),
        "same-bar warm handoff inside ActivityBar should show immediately"
    );

    // Cross-bar move ActivityBar -> ExplorerTree must restart cold delay.
    h.move_to(explorer_row);
    h.advance(Duration::from_millis(50));
    assert!(
        active_tooltip_id().is_none(),
        "Explorer row must NOT inherit warm tooltip from ActivityBar"
    );

    // Warm ActivityBar again, then cross-bar move to PanelActions (terminal +).
    h.move_to(activity_search);
    h.advance(Duration::from_millis(1550));
    assert!(active_tooltip_id().is_some());
    h.move_to(term_plus);
    h.advance(Duration::from_millis(50));
    assert!(
        active_tooltip_id().is_none(),
        "Terminal + must NOT inherit warm tooltip from ActivityBar"
    );

    // Warm PanelTabs (`Output`), then cross-bar move to PanelActions (terminal +).
    h.move_to(panel_tab);
    h.advance(Duration::from_millis(1550));
    assert!(active_tooltip_id().is_some(), "Panel tab tooltip should be active");
    h.move_to(term_plus);
    h.advance(Duration::from_millis(50));
    assert!(
        active_tooltip_id().is_none(),
        "Terminal + (PanelActions) must NOT inherit warm tooltip from Output tab (PanelTabs)"
    );

    h.advance(Duration::from_millis(1550));
    let plus_id = active_tooltip_id().expect("terminal action should be active");
    let maximize = icons.codicon_char("screen-full").unwrap().to_string();
    h.move_to(find_label_center_in(&h, &maximize, panel_header).unwrap());
    assert_ne!(active_tooltip_id().expect("maximize must inherit terminal warmth"), plus_id);
    h.move_to(panel_tab);
    assert!(active_tooltip_id().is_none(), "actions must not warm tabs");

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn explorer_twistie_keeps_row_clicks_without_showing_the_path() {
    let ws = make_temp_workspace("twistie");
    let mut h = make_macos_workbench(ws.clone());
    let sidebar = h.app.last_layout.primary_outer_rect.unwrap();
    let label = find_label_center_in(&h, "src", sidebar).unwrap();
    rscode_workbench::begin_explorer_geom_capture();
    h.frame();
    let folder = rscode_workbench::take_explorer_geom_capture()
        .into_iter().find(|r| r.name == "src").unwrap();
    let slot = folder.slot_rect;
    let arrow = (slot.x + slot.w * 0.5, label.1);
    h.move_to(label);
    h.advance(Duration::from_millis(1550));
    assert!(active_tooltip_id().is_some());
    h.move_to(arrow);
    h.advance(Duration::from_millis(1550));
    assert!(active_tooltip_id().is_none());
    h.click_at(arrow);
    h.settle();
    assert!(find_label_center_in(&h, "app.ts", sidebar).is_some());
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn m25_t1_explorer_row_hover_is_pointerless_and_below_cursor() {
    let ws = make_temp_workspace("explorer-pointerless");
    let mut h = make_macos_workbench(ws.clone());
    let sb_rect = h.app.last_layout.primary_outer_rect.expect("primary sidebar rect");
    let row_pt = find_label_center_in(&h, "README.md", sb_rect)
        .expect("README.md row in Explorer");

    reset_hover_tooltip_state();
    assert_eq!(hover_caret_render_count(), 0);
    h.move_to((row_pt.0 - 15., row_pt.1));
    h.advance(Duration::from_millis(700));
    h.move_to(row_pt);
    h.advance(Duration::from_millis(850));
    h.frame();

    assert!(active_tooltip_id().is_some(), "Explorer row tooltip should appear at 1550ms");
    assert_eq!(
        hover_caret_render_count(),
        0,
        "Explorer row hover MUST render zero caret nodes"
    );

    let file = h.app.workspace_index.as_ref().unwrap().root().join("README.md");
    let expected = std::env::home_dir()
        .filter(|_| !cfg!(windows))
        .and_then(|home| home.canonicalize().ok())
        .and_then(|home| file.strip_prefix(home).ok())
        .map_or_else(|| file.clone(), |rel| PathBuf::from("~").join(rel));
    let tip_rect = h
        .all(Role::Label)
        .into_iter()
        .filter(|el| el.name() == expected.to_str())
        .map(|el| el.rect())
        .find(|r| r.y > row_pt.1 + 4.0)
        .expect("expected pointerless README.md hover card positioned below cursor");
    assert!(
        tip_rect.x >= 0.0 && tip_rect.x + tip_rect.w <= 1280.0 && tip_rect.y + tip_rect.h <= 800.0,
        "Explorer hover card must stay clamped within viewport: {tip_rect:?}"
    );
    assert!((tip_rect.x - row_pt.0.round() - 19.).abs() <= 1.);
    h.move_to((row_pt.0 + 40., row_pt.1 + 2.));
    h.advance(Duration::from_millis(250));
    assert_eq!(h.find(Role::Label, expected.to_str().unwrap()).unwrap().rect(), tip_rect);
    h.move_to((700., 400.));
    h.advance(Duration::from_millis(50));
    h.move_to((row_pt.0 + 5., row_pt.1));
    assert_eq!(h.find(Role::Label, expected.to_str().unwrap()).unwrap().rect(), tip_rect);
    let folder = find_label_center_in(&h, "src", sb_rect).unwrap();
    h.move_to(folder);
    let folder_tip = h.find(Role::Label, expected.with_file_name("src").to_str().unwrap()).unwrap();
    assert!((folder_tip.rect().x - folder.0.round() - 19.).abs() <= 1.);

    h.scroll_at(row_pt, 0.0, -50.0);
    h.advance(Duration::from_millis(1550));
    assert!(active_tooltip_id().is_none(), "scroll must dismiss a stationary path hover");
    h.move_to((row_pt.0 + 2.0, row_pt.1));
    assert!(active_tooltip_id().is_none(), "movement must restart the cold delay");
    h.advance(Duration::from_millis(1550));
    assert!(active_tooltip_id().is_some(), "movement must rearm path hovers");

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn problems_view_toggle_rearms_hover_for_the_replacement_action() {
    let ws = make_temp_workspace("problems-toggle");
    let mut h = make_macos_workbench(ws.clone());
    h.app.execute_command(rscode_workspace::CommandId::VIEW_PROBLEMS);
    h.settle();
    let panel = h.app.last_layout.panel_rect.unwrap();
    let icon = VsCodeIconTheme::builtin().codicon_char("list-flat").unwrap().to_string();
    let point = find_label_center_in(&h, &icon, panel).unwrap();
    h.move_to(point);
    let sample = |h: &mut Harness<WorkbenchApp>| {
        let snap = h.snapshot();
        snap.pixels[point.1 as usize * snap.width as usize + point.0 as usize - 9]
    };
    let hover = sample(&mut h);
    h.press_at(point);
    assert_ne!(sample(&mut h), hover);
    h.release_at(point);
    h.settle();
    assert!(active_tooltip_id().is_none());
    h.advance(Duration::from_millis(1550));
    assert!(h.find(Role::Label, "View as Tree").is_some());
    let _ = fs::remove_dir_all(ws);
}

#[test]
fn m25_t1_filter_to_empty_dismisses_path_until_pointer_moves() {
    let ws = make_temp_workspace("filter-empty");
    let mut h = make_macos_workbench(ws.clone());
    let sidebar = h.app.last_layout.primary_outer_rect.unwrap();
    h.click_at(find_label_center_in(&h, "src", sidebar).unwrap());
    h.key(cpui::Key::F3);
    h.settle();
    assert!(h.app.explorer_panes.ux.filter.open);
    let glyph = VsCodeIconTheme::builtin().codicon_char("list-filter").unwrap().to_string();
    let toggle = find_label_center_in(&h, &glyph, sidebar).unwrap();
    h.click_at(toggle);
    h.click_at((toggle.0 - 40.0, toggle.1));
    assert_eq!(h.app.explorer_panes.ux.filter.mode, rscode_workbench::explorer::filter::TreeFilterMode::Filter);
    let row = find_label_center_in(&h, "README.md", sidebar).unwrap();
    let delay = Duration::from_millis(1550);
    h.move_to(row);
    h.advance(Duration::from_millis(200));
    assert!(active_tooltip_id().is_none());
    h.type_text("z");
    assert_eq!(h.app.explorer_panes.ux.filter.query, "z");
    assert!(h.app.explorer_panes.ux.cached_filtered_rows.is_empty());
    h.key(cpui::Key::Backspace);
    assert!(h.app.explorer_panes.ux.filter.query.is_empty());
    assert_eq!(find_label_center_in(&h, "README.md", sidebar), Some(row));
    h.advance(Duration::from_millis(1400));
    assert!(active_tooltip_id().is_none(), "empty filter results must cancel pending hover");

    park_and_cool(&mut h);
    h.move_to(row);
    h.advance(Duration::from_millis(200));
    assert!(active_tooltip_id().is_none());
    h.advance(Duration::from_millis(1350));
    assert!(active_tooltip_id().is_some());
    h.type_text("z");
    assert_eq!(h.app.explorer_panes.ux.filter.query, "z");
    assert!(h.app.explorer_panes.ux.cached_filtered_rows.is_empty());
    assert!(active_tooltip_id().is_none());
    h.advance(delay);
    assert!(active_tooltip_id().is_none());
    h.key(cpui::Key::Backspace);
    h.advance(delay);
    assert!(h.app.explorer_panes.ux.filter.query.is_empty());
    assert!(active_tooltip_id().is_none());
    let restored = find_label_center_in(&h, "README.md", sidebar).unwrap();
    assert_eq!(row, restored);
    h.move_to((restored.0 + 2.0, restored.1));
    assert!(active_tooltip_id().is_none());
    h.advance(delay);
    assert!(active_tooltip_id().is_some());
    let _ = fs::remove_dir_all(ws);
}

struct AdjacentCaretButtonsApp {
    colors: WorkbenchColors,
    side: Side,
    anchors: [Rect; 3],
    groups: [HoverGroup; 3],
    card: Option<Rect>,
}

impl App for AdjacentCaretButtonsApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        set_active_vsc_palette(VscPalette::from_workbench_colors(&self.colors, true));
        let layout = if matches!(self.side, Side::Left | Side::Right) {
            Style::column().fill().p(19.0).gap(4.0)
        } else {
            Style::row().fill().p(16.0).gap(4.0)
        };
        ui.container(layout.bg(Color::hex(self.colors.editor_bg.to_rgb_u32())))
            .children(|ui| {
                let specs = [
                    ("A", 28.0, 22.0, "First Action"),
                    ("B", 45.0, 22.0, "Second Action Label"),
                    ("C", 32.0, 22.0, "Third"),
                ];
                for (i, (glyph, w, h, tip)) in specs.into_iter().enumerate() {
                    let (_, resp) = ui
                        .container(Style::row().size(w, h).bg(Color::hex(0x2A2B2C)).center())
                        .children_with_response(|ui| {
                            ui.text(glyph).text_size(12.0).text_color(Color::hex(0xFFFFFF));
                        });
                    self.anchors[i] = resp.rect();
                    if let Some(card) = with_hover_group(self.groups[i], || {
                        VscHoverTooltip::show_attached(ui, &resp, tip, Some("⌘K"), self.side)
                    }) {
                        self.card = Some(card);
                    }
                }
            });
    }
}

fn caret_buttons(side: Side, groups: [HoverGroup; 3]) -> Harness<AdjacentCaretButtonsApp> {
    reset_hover_tooltip_state();
    let mut h = Harness::with(
        Setup::new().size(480, 240).scale(1.0).fonts(cpui_test::fonts()).motion(false),
        AdjacentCaretButtonsApp {
            colors: WorkbenchColors::dark_modern(),
            side,
            anchors: [Rect::default(); 3],
            groups,
            card: None,
        },
    );
    h.frame();
    h.frame();
    h
}

#[test]
fn m25_t1_overlay_groups_restart_cold_delay() {
    let mut h = caret_buttons(Side::Bottom, [
        HoverGroup::QuickInput, HoverGroup::Preferences, HoverGroup::Notifications,
    ]);
    for i in [0, 1, 2, 0] {
        let r = h.app.anchors[i];
        h.move_to((r.x + r.w * 0.5, r.y + r.h * 0.5));
        h.advance(Duration::from_millis(50));
        assert!(active_tooltip_id().is_none(), "warm leak into {:?}", h.app.groups[i]);
        h.advance(Duration::from_millis(70));
        assert!(active_tooltip_id().is_some());
    }
}

#[test]
fn m25_t1_warm_switch_caret_aligns_on_frame_1() {
    for side in [Side::Bottom, Side::Right] {
        let mut h = caret_buttons(side, [HoverGroup::QuickInput; 3]);
        let centers: Vec<(f32, f32)> = h
            .app
            .anchors
            .iter()
            .map(|r| (r.x + r.w * 0.5, r.y + r.h * 0.5))
            .collect();

        // Cold hover on button A until active.
        h.move_to(centers[0]);
        h.advance(Duration::from_millis(120));
        assert!(active_tooltip_id().is_some(), "tooltip A must be active ({side:?})");

        // Warm-switch directly to B and C and check frame 1 alignment (zero extra frames).
        for idx in [1, 2, 0] {
            let before = hover_caret_render_count();
            h.move_to(centers[idx]);
            assert!(hover_caret_render_count() > before);
            if side == Side::Right {
                let raw_y = centers[idx].1 + 23.0 * 0.5 - 25.0;
                if idx == 1 {
                    assert_eq!(raw_y, 42.5);
                }
                assert_eq!(raw_y.fract(), 0.5);
                assert_eq!(h.app.card.unwrap().y, raw_y.round());
            }
            let (caret_rect, anchor_rect, rendered_side) = last_hover_caret_rect()
                .unwrap_or_else(|| panic!("missing caret telemetry on frame 1 ({side:?} -> {idx})"));
            assert_eq!(rendered_side, side);
            let expected_anchor = h.app.anchors[idx];
            assert!(
                (anchor_rect.x - expected_anchor.x).abs() <= 0.1
                    && (anchor_rect.y - expected_anchor.y).abs() <= 0.1,
                "caret used stale anchor {anchor_rect:?} instead of {expected_anchor:?} ({side:?})"
            );
            if side == Side::Bottom && idx == 1 {
                assert_eq!(centers[idx].0.fract(), 0.5);
                assert_eq!(caret_rect.x + caret_rect.w * 0.5, centers[idx].0.round());
            }
            let delta = match side {
                Side::Top | Side::Bottom => {
                    ((caret_rect.x + caret_rect.w * 0.5) - (expected_anchor.x + expected_anchor.w * 0.5)).abs()
                }
                Side::Left | Side::Right => {
                    ((caret_rect.y + caret_rect.h * 0.5) - (expected_anchor.y + expected_anchor.h * 0.5)).abs()
                }
            };
            assert!(
                delta <= 0.5,
                "frame-1 warm-switch caret center drifted {delta:.2}px (> 0.5px) for {side:?} btn {idx}"
            );
        }
    }
}
