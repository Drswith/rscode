//! Real forwarded requests, matching command_line/tests.rs. All paths live in the fixture.
use super::support::selection;
use super::{Desktop, Project, fs, run, tab, tabs};
use std::ffi::OsString;
use std::path::Path;

fn forward(p: &Project, h: &mut Desktop, args: &[&str]) {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    h.app.open_cli_targets(&args, Some(&p.path("folder")));
    h.settle();
}

fn files() -> Project {
    let p = Project::new("one\ntwo\nthree");
    for name in ["b.txt", "c.txt", "d.txt"] {
        fs::write(p.path("folder").join(name), p.disk()).unwrap();
    }
    p
}

#[test]
fn cli_goto_opens_b_at_line_two_column_three() {
    let p = files();
    let mut h = p.window();
    forward(&p, &mut h, &["-g", "b.txt:2:3"]);
    assert_eq!(tab(&h).unwrap().rel_path, Path::new("b.txt"));
    assert_eq!(selection(&h), (6, 6));
}

#[test]
#[ignore = "explicit difference suite"]
fn cli_diff_and_merge() {
    let p = files();
    let mut h = p.window();
    forward(&p, &mut h, &["--diff", "a.txt", "b.txt"]);
    let diff = h.app.active_diff_tab().is_some();
    let before = tabs(&h).len();
    forward(&p, &mut h, &["--merge", "a.txt", "b.txt", "c.txt", "d.txt"]);
    let result = tab(&h).unwrap().title.clone();
    let after = tabs(&h).len();
    assert!(
        diff && before == 1 && after == 2 && result == "d.txt",
        "[RK-3700] diff={diff}, after diff={before} tabs, after merge={after} tabs with {result} active"
    );
}

fn marker(p: &Project) -> bool {
    p.path("folder/marker").exists()
}

#[test]
#[ignore = "explicit difference suite"]
fn cli_new_associated_file_created_on_save() {
    let p = files();
    fs::write(p.path("folder/marker"), "").unwrap();
    let mut h = p.window();
    forward(
        &p,
        &mut h,
        &["--wait", "--waitMarkerFilePath", "marker", "new.txt"],
    );
    let file = p.path("folder/new.txt");
    let opened = tab(&h).map(|t| t.title.clone());
    let existed = file.exists();
    run(&mut h, "workbench.action.files.save");
    let saved = file.exists();
    let held = marker(&p);
    run(&mut h, "workbench.action.closeActiveEditor");
    let after = marker(&p);
    assert!(
        opened.as_deref() == Some("new.txt") && !existed && saved && held && !after,
        "[RK-3705] requested new.txt, active={opened:?}, existed={existed}, saved={saved}, wait before and after close={held}/{after}"
    );
}
