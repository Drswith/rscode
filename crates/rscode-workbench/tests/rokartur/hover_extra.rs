//! Additional hover interaction cases from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
use super::{
    CommandId, Desktop, Duration, Fixture, Key, Rect, Role, center, find, fixture, fs, icon, label,
    provider, show,
};
use cpui::{App, Shortcut, Side, Ui};
use cpui_test::{Harness, Setup};
use rscode_workbench::vsc_ui::{VscHoverTooltip, active_tooltip_id, is_tooltip_alt_locked};

fn status(message: &str) -> (Desktop, Rect) {
    let mut h = super::support::sample();
    h.app.colors.status_bar_item_hover_fg = rscode_theme::Rgba8::rgb(0xff0000);
    h.app.ext_ui_mut().apply_ui_op(
        "test.hover",
        rscode_ext_host::PureCpuExtensionUiOp::UpsertStatusBarItem {
            item_id: "plain".into(),
            text: "$(check) Plain".into(),
            tooltip: Some(message.into()),
            command: Some("noop".into()),
        },
    );
    h.frame();
    h.settle();
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    let item = h
        .all(Role::Label)
        .into_iter()
        .find(|e| {
            e.name().is_some_and(|n| n.contains("Plain"))
                && bar.contains(e.center().0, e.center().1)
        })
        .unwrap()
        .rect();
    (h, item)
}
fn over(h: &mut Desktop, r: Rect) {
    h.move_to(center(r));
    h.frame();
    h.advance(Duration::from_secs(2));
    h.frame();
    assert!(active_tooltip_id().is_some());
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_extension_status_check_takes_hover_red() {
    let (mut h, item) = status("Live item");
    over(&mut h, item);
    let snap = h.snapshot();
    let red = |r: Rect| {
        (r.y as usize..r.bottom() as usize).any(|y| {
            (r.x as usize..r.right() as usize).any(|x| {
                let p = snap.pixels[y * snap.width as usize + x];
                ((p >> 16) & 255) > 180 && ((p >> 8) & 255) < 60 && (p & 255) < 60
            })
        })
    };
    assert!(red(item));
    let bar = h.app.last_layout.status_bar_rect.unwrap();
    let check = icon("check");
    let rendered = h.all(Role::Label).into_iter().any(|e| {
        e.name().is_some_and(|n| n.contains(&check))
            && bar.contains(e.center().0, e.center().1)
            && e.rect().right() >= item.x - 5.
            && e.rect().x <= item.right()
            && red(e.rect())
    });
    assert!(
        rendered,
        "[RK-6400] hovered extension status item uses the red text color but does not render a red check icon"
    );
}

fn locked() -> Desktop {
    let (mut h, item) = status("Sticky");
    over(&mut h, item);
    assert!(find(&h, "Sticky").is_some());
    h.shortcut(Shortcut::new(' ').alt());
    h.frame();
    assert!(is_tooltip_alt_locked());
    h.move_to((510., 300.));
    h.advance(Duration::from_millis(300));
    h.frame();
    assert!(find(&h, "Sticky").is_some());
    h
}

#[test]
fn hover_extra_locked_tooltip_survives_neighbor_until_outside_press() {
    let mut h = locked();
    let other = label(
        &h,
        h.app.last_layout.status_bar_rect.unwrap(),
        &icon("error"),
    );
    over(&mut h, other);
    assert!(find(&h, "Sticky").is_some());
    h.move_to((510., 300.));
    h.shortcut(Shortcut::new(' ').alt());
    h.frame();
    h.advance(Duration::from_millis(300));
    assert!(find(&h, "Sticky").is_some());
    h.click_at((510., 300.));
    h.settle();
    assert!(find(&h, "Sticky").is_none() && active_tooltip_id().is_none());
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_sticky_key() {
    let mut h = locked();
    h.shortcut(Shortcut::new('x'));
    h.settle();
    assert!(
        find(&h, "Sticky").is_some(),
        "[RK-6401] x dismissed the locked Sticky tooltip after pointer exit"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_accessible_view_takes_tooltip() {
    let (mut h, item) = status("Some [docs](https://example.com)");
    over(&mut h, item);
    h.app
        .execute_command(CommandId("editor.action.accessibleView"));
    h.frame();
    h.settle();
    let read = h.focused().is_some_and(|e| e.name() == Some("Some docs"))
        || find(&h, "Some docs").is_some();
    assert!(
        read && active_tooltip_id().is_none(),
        "[RK-6402] Accessible View did not replace the workbench tooltip with Some docs"
    );
    h.key(Key::Escape);
    h.settle();
    assert!(active_tooltip_id().is_some());
}

struct Tip {
    message: String,
    card: Option<Rect>,
}
impl App for Tip {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let (_, r) = ui
            .container(
                cpui::Style::row()
                    .absolute()
                    .left(300.)
                    .top(400.)
                    .w(16.)
                    .h(22.),
            )
            .children_with_response(|_| {});
        self.card = VscHoverTooltip::show_attached(ui, &r, &self.message, None::<&str>, Side::Top);
    }
}

fn tooltip(message: &str) -> Harness<Tip> {
    let mut h = Harness::with(
        Setup::new().size(1024, 768).motion(false),
        Tip {
            message: message.into(),
            card: None,
        },
    );
    h.settle();
    h.move_to((308., 411.));
    h.frame();
    h.ctx.input.shortcuts.push(Shortcut::new(' ').alt());
    h.advance(Duration::from_secs(2));
    if h.app.card.is_none() {
        h.frame();
    }
    assert!(h.app.card.is_some());
    h
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_markdown_breakpoint_wrap() {
    let h = tooltip(
        "Some of your breakpoints could not be set. If you're having an issue, you can [troubleshoot your launch configuration](command:extension.js-debug.createDiagnostics).",
    );
    let r = h.app.card.unwrap();
    assert!(
        r.w == 518. && r.h == 44. && r.bottom() <= 400.,
        "[RK-6403] the breakpoint tooltip should wrap into two lines in a 518 by 44 card above its anchor"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_tall_tooltip_scroll() {
    let message = (1..=60)
        .map(|n| format!("Paragraph {n}"))
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut h = tooltip(&message);
    let r = h.app.card.unwrap();
    h.shortcut(Shortcut::new(' ').alt());
    h.frame();
    let p = (r.x + r.w.min(500.) / 2., r.bottom() - 20.);
    h.move_to(p);
    h.advance(Duration::from_millis(100));
    h.scroll_at(p, 0., 1000.);
    h.advance(Duration::from_millis(500));
    h.frame();
    assert!(
        r.h == 384.
            && r.y >= 0.
            && r.bottom() <= 768.
            && h.app.card.is_some()
            && h.find(Role::Label, "Paragraph 60").is_some(),
        "[RK-6404] the 60-paragraph tooltip should occupy half a 768px viewport and remain open at the last paragraph after scrolling"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_alt_click_file_link() {
    let (_tmp, mut h) = provider("text", "[Follow link](FILE_URI)");
    show(&mut h);
    let at = center(find(&h, "Follow link").unwrap());
    h.click_at(at);
    h.settle();
    assert_eq!(h.app.editor_groups.leaf_count(), 1);
    if !h.app.hover_card().open {
        show(&mut h);
    }
    let at = center(find(&h, "Follow link").unwrap());
    // Mirrors cpui's Alt state used by its own tooltip controller.
    h.ctx.input.shortcuts.push(Shortcut::new(' ').alt());
    h.press_at(at);
    h.ctx.input.shortcuts.push(Shortcut::new(' ').alt());
    h.release_at(at);
    h.settle();
    assert!(
        h.app.editor_groups.leaf_count() == 2,
        "[RK-6405] Alt-clicking a rendered local file link did not open the second editor group"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_positioned_file_links_keep_editor_type() {
    let files = fixture();
    let a = files.0.join("b.bin");
    let b = files.0.join("c.code-search");
    fs::write(&a, [0x89, 0, 1, 2, 0, 0, b'\n', b'x']).unwrap();
    fs::write(&b, "# Query: text\n\n").unwrap();
    let body = format!(
        "[Binary]({}#L2,1)\n\n[Search]({}#L2,1)\n\n[Heading](#heading)",
        rscode_lsp::path_to_uri(&a).unwrap().as_str(),
        rscode_lsp::path_to_uri(&b).unwrap().as_str()
    );
    let (_tmp, mut h) = provider("text\n", &body);
    show(&mut h);
    let tabs = |h: &Desktop| {
        h.app
            .editor_groups
            .active_group()
            .unwrap()
            .tabs
            .iter()
            .map(|t| t.rel_path.clone())
            .collect::<Vec<_>>()
    };
    let before = tabs(&h);
    h.click_at(center(find(&h, "Heading").unwrap()));
    h.settle();
    assert_eq!(tabs(&h), before);
    for name in ["Binary", "Search"] {
        if !h.app.hover_card().open {
            show(&mut h);
        }
        h.click_at(center(find(&h, name).unwrap()));
        h.settle();
    }
    let opened = tabs(&h);
    assert!(
        opened.iter().any(|p| p.ends_with("b.bin"))
            && !opened.iter().any(|p| p.ends_with("c.code-search")),
        "[RK-6406] positioned links should keep b.bin in the editor list and c.code-search out of regular file tabs"
    );
}

fn run(h: &mut Desktop, id: CommandId) {
    h.app.execute_command(id);
    h.settle();
}
#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_link_copy_retains_url() {
    let url = "https://example.com/path?query=a%20b&other=1#fragment";
    let (_tmp, mut h) = provider(url, &format!("[Follow link]({url})"));
    show(&mut h);
    let r = find(&h, "Follow link").unwrap();
    h.move_to(center(r));
    h.settle();
    assert!(find(&h, url).is_none());
    let copy = icon("copy");
    let button = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.name() == Some(&copy) && (e.rect().y - r.y).abs() < 24. && e.rect().x >= r.x);
    assert!(
        button.is_some(),
        "[RK-6409] the Follow link hover part lacks a button for copying its full URL"
    );
    let pos = button.unwrap().center();
    let a = h.press_at(pos);
    let b = h.release_at(pos);
    assert_eq!(a.clipboard.or(b.clipboard).as_deref(), Some(url));
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_keyboard_copy_from_two_links() {
    let (_tmp, mut h) = provider(
        "text",
        "see [docs](command:editor.action.hideHover) and [more](command:editor.action.hideHover)",
    );
    show(&mut h);
    show(&mut h);
    assert!(
        find(&h, "see docs and more").is_some()
            || (find(&h, "docs").is_some() && find(&h, "more").is_some())
    );
    for _ in 0..5 {
        h.key(Key::Tab);
        h.settle();
    }
    let space = h.key(Key::Space);
    assert!(
        space.clipboard.as_deref() == Some("see docs and more"),
        "[RK-6410] Space after five Tab stops in the two-link hover did not copy see docs and more"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_resize_drag() {
    let docs = (1..=30)
        .map(|n| format!("paragraph {n} {}", "lorem ipsum ".repeat(6)))
        .collect::<Vec<_>>();
    let (_tmp, mut h) = provider("text", &docs.join("\n\n"));
    show(&mut h);
    // Measure the card from the uniform padding on both axes, independently
    // of its internal geometry calculations and of font metrics.
    let bounds = |h: &mut Desktop| -> Option<Rect> {
        let first = find(h, docs[0].trim_end())?;
        let snap = h.snapshot();
        let x = first.x as usize - 4;
        let y = first.y as usize - 4;
        let pixel = |x: usize, y: usize| snap.pixels[y * snap.width as usize + x];
        let inside = pixel(x, y);
        let left = (0..x).rev().find(|&col| pixel(col, y) != inside)?;
        let top = (0..y).rev().find(|&row| pixel(x, row) != inside)?;
        let bottom = (y..snap.height as usize).find(|&row| pixel(x, row) != inside)?;
        let right = (x..snap.width as usize).find(|&col| pixel(col, y) != inside)?;
        Some(Rect::new(
            left as f32,
            top as f32,
            (right + 1 - left) as f32,
            (bottom + 1 - top) as f32,
        ))
    };
    let r = bounds(&mut h).unwrap();
    assert!(r.w > 150. && r.h > 100.);
    let south = (center(r).0, r.bottom() - 1.);
    h.move_to(south);
    h.advance(Duration::from_millis(300));
    h.frame();
    h.drag_at(south, (south.0, south.1 - 54.));
    h.settle();
    let reduced = bounds(&mut h);
    let east = (r.right() - 1., center(r).1);
    h.drag_at(east, (east.0 - 40., east.1));
    h.settle();
    let narrower = bounds(&mut h);
    assert!(
        reduced.is_some_and(|a| a.w == r.w && a.h == r.h - 54.)
            && narrower.is_some_and(|a| a.w == r.w - 40. && a.h == r.h - 54.),
        "[RK-6411] dragging the south and east borders did not shrink the content hover by 54px and 40px"
    );
    show(&mut h);
    assert_eq!(bounds(&mut h), Some(r));
}

fn history(stats: &str) -> (Fixture, Desktop, Rect) {
    use rscode_workbench::{begin_scm_graph_geom_capture, take_scm_graph_geom_capture};
    use rscode_workspace::{
        GitHistorySnapshot, GitScmSnapshot, assign_swimlanes, parse_git_log_output,
    };
    let (tmp, mut h) = super::support::workspace();
    super::support::shortcut(&mut h, "ctrl-shift-g");
    let worker = rscode_workspace::GitScmWorker::open(tmp.0.clone(), Box::new(|| {})).unwrap();
    worker.set_autorefresh(false);
    h.app.attach_git_scm_worker(worker);
    h.app.scm_view_mut().set_snapshot(GitScmSnapshot {
        branch: Some("main".into()),
        ..Default::default()
    });
    h.app.scm_view_mut().set_has_git_repo(true);
    let mut commits=parse_git_log_output(b"abc1234\x1f\x1fAna\x1f1\x1fHEAD -> refs/heads/main, refs/remotes/origin/main, tag: refs/tags/v0.21.0\x1ftest in the history of the local repository",Some("abc1234"));
    commits[0].stats = stats.to_owned();
    let max_lanes = assign_swimlanes(&mut commits);
    h.app.scm_view_mut().set_history(GitHistorySnapshot {
        commits,
        head_hash: Some("abc1234".into()),
        max_lanes,
    });
    h.frame();
    h.settle();
    begin_scm_graph_geom_capture();
    h.frame();
    let captured = take_scm_graph_geom_capture();

    let row = captured.commit_rows[0];
    h.move_to(center(row));
    h.frame();
    h.advance(Duration::from_secs(2));
    h.frame();
    (tmp, h, row)
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_history_ref_icons_and_row() {
    let (_tmp, h, row) = history("");
    let labels = h
        .all(Role::Label)
        .into_iter()
        .filter(|e| e.rect().x > row.right())
        .collect::<Vec<_>>();
    let locate = |name: &str| {
        labels
            .iter()
            .find(|e| e.name() == Some(name))
            .map(|e| e.rect())
    };
    let refs = ["main", "origin/main", "v0.21.0"].map(|name| locate(name).unwrap());
    let symbols = ["target", "cloud", "tag"].map(|name| locate(&icon(name)));
    assert!(
        refs.windows(2)
            .all(|p| p[0].y == p[1].y && p[0].right() < p[1].x)
            && symbols.iter().all(|s| s.is_some_and(|r| r.w == 14.)),
        "[RK-6412] history hover should align main, origin/main and v0.21.0 with 14px target, cloud and tag icons on one row"
    );
}

fn sidebar_title(command: CommandId) -> Desktop {
    let mut h = super::support::sample();
    run(&mut h, command);
    run(&mut h, CommandId("workbench.action.focusActivityBar"));
    run(&mut h, CommandId("workbench.action.focusNextPart"));
    h.advance(Duration::from_secs(2));
    h.frame();
    h
}
fn tab(h: &mut Desktop, back: bool) {
    let k = Shortcut::new(Key::Tab);
    h.shortcut(if back { k.shift() } else { k });
    h.settle();
    h.advance(Duration::from_secs(2));
    h.frame();
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_explorer_title_before_header() {
    let mut h = sidebar_title(CommandId("workbench.view.explorer"));
    let title = "Views and More Actions...";
    assert!(h.app.side_bar_visible);
    assert!(find(&h, title).is_some());
    tab(&mut h, false);
    let body = find(&h, title).is_none();
    tab(&mut h, true);
    run(&mut h, CommandId("workbench.action.showHover"));
    let back = find(&h, title).is_some();
    assert!(body && back);
    h.key(Key::Escape);
    tab(&mut h, false);
    let before = h.app.explorer_panes.to_session_maps().1;
    h.key(Key::Enter);
    h.settle();
    assert!(
        before != h.app.explorer_panes.to_session_maps().1,
        "[RK-6413] Tab after Views and More Actions did not make the first Explorer header expandable with Enter"
    );
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_search_toggle_to_query() {
    let mut h = sidebar_title(CommandId("workbench.view.search"));
    assert_eq!(h.app.activity_view, rscode_workbench::ActivityView::Search);
    let title = "Open New Search Editor";
    assert!(find(&h, title).is_some());
    tab(&mut h, false);
    tab(&mut h, true);
    let restored = find(&h, title).is_some();
    tab(&mut h, false);
    let before = h.app.search_view.replace_expanded;
    h.key(Key::Enter);
    h.settle();
    let toggled = h.app.search_view.replace_expanded != before;
    tab(&mut h, false);
    h.type_text("needle");
    h.settle();
    assert!(restored && toggled);
    assert!(
        h.app.search_view.query == "needle",
        "[RK-6414] Tab after Toggle Replace did not put the typed needle in the Search query"
    );
}

#[test]
fn hover_extra_history_row_spacing() {
    let (_tmp, h, row) = history("");
    let lines = [
        "Ana",
        "test in the history of the local repository",
        "abc1234",
    ]
    .map(|name| {
        h.all(Role::Label)
            .into_iter()
            .find(|e| e.rect().x > row.right() && e.name() == Some(name))
            .unwrap()
            .rect()
    });
    for pair in lines.windows(2) {
        assert!((center(pair[1]).1 - center(pair[0]).1 - 23.).abs() <= 0.5);
    }
}

#[test]
#[ignore = "explicit difference suite"]
fn hover_extra_history_stats_colors() {
    let stats = "3 files changed, 12 insertions(+), 4 deletions(-)";
    let (_tmp, h, row) = history(stats);
    let line = h
        .all(Role::Label)
        .into_iter()
        .find(|e| e.rect().x > row.right() && e.name() == Some(stats))
        .unwrap()
        .rect();
    let s = h.snapshot();
    let mut green = false;
    let mut red = false;
    for y in line.y as usize..line.bottom() as usize {
        for x in line.x as usize..line.right() as usize {
            let p = s.pixels[y * s.width as usize + x];
            let r = ((p >> 16) & 255) as i32;
            let g = ((p >> 8) & 255) as i32;
            green |= g - r > 30;
            red |= r - g > 80;
        }
    }
    assert!(
        green && red,
        "[RK-6415] the history hover stats line should show green insertions and red deletions"
    );
}
