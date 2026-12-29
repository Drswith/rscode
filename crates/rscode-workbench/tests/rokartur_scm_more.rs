//! Multi-repository pane checks adapted from rokartur/rscode edb1012d.
//! Copyright (c) 2026 - present Artur Rok, Apache-2.0.
//! Uses the same isolated child and private Git setup as rokartur_storage_extra.
#[allow(dead_code)]
#[path = "rokartur/support.rs"]
mod support;
use cpui::{Key, Rect};
use cpui_test::Role;
use rscode_workbench::{ActivityView, WorkbenchApp};
use rscode_workspace::{CommandId, Platform};
use std::{env, fs, path::Path, process::Command, time::Duration};
use support::{Desktop, center, desktop, fixture, shortcut, wait_for};

// WorkspaceIndex also starts a Git reader. Run the whole case under an isolated
// home so even commands launched internally inherit the same Git restrictions.
fn isolated(run: impl FnOnce(&Path)) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if env::var("RSCODE_REPOSITORIES_CASE").as_deref() == Ok(name) {
        let project = fixture();
        run(&project.0);
        return;
    }
    let home = fixture();
    let root = &home.0;
    let hooks = root.join("hooks");
    fs::create_dir(&hooks).unwrap();
    fs::write(root.join("config"), "").unwrap();
    let mut cmd = Command::new(env::current_exe().unwrap());
    cmd.env_clear();
    for key in [
        "PATH",
        "TMPDIR",
        "TMP",
        "TEMP",
        "SYSTEMROOT",
        "WINDIR",
        "LD_LIBRARY_PATH",
        "DYLD_FALLBACK_LIBRARY_PATH",
        "DYLD_LIBRARY_PATH",
        "PATHEXT",
    ] {
        if let Some(v) = env::var_os(key) {
            cmd.env(key, v);
        }
    }
    let o = cmd
        .current_dir(root)
        .env("RSCODE_REPOSITORIES_CASE", name)
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("XDG_CONFIG_HOME", root)
        .env("GIT_CONFIG_GLOBAL", root.join("config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_TEMPLATE_DIR", &hooks)
        .env("GIT_CONFIG_COUNT", "3")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", &hooks)
        .env("GIT_CONFIG_KEY_1", "core.fsmonitor")
        .env("GIT_CONFIG_VALUE_1", "false")
        .env("GIT_CONFIG_KEY_2", "commit.gpgSign")
        .env("GIT_CONFIG_VALUE_2", "false")
        .args([
            "--exact",
            name,
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
            "--color",
            "never",
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        out.contains("running 1 test"),
        "missing child {name}: {out} {err}"
    );
    if !o.status.success()
        && err.matches("panicked at").count() == 1
        && out.contains("1 failed")
        && let Some(line) = err
            .lines()
            .skip_while(|s| !s.contains("panicked at"))
            .nth(1)
        && line.starts_with("[RK-")
    {
        panic!("{line}")
    }
    assert!(
        o.status.success() && out.contains("1 passed") && !err.contains("panicked at"),
        "{name}: {out} {err}"
    );
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn repo(dir: &Path, files: &[&str]) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "--template=", "-b", "main"]);
    git(dir, &["config", "user.name", "Fixture"]);
    git(dir, &["config", "user.email", "test@example.invalid"]);
    for name in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "a\n").unwrap();
    }
    git(dir, &["add", "--", "."]);
    git(dir, &["commit", "--allow-empty", "-m", "initial"]);
}

fn create(root: &Path, name: &str) {
    let dir = root.join(name);
    let leaf = dir.file_name().unwrap().to_str().unwrap();
    let filename = format!("{leaf}.txt");
    repo(&dir, &[&filename]);
    // Keep the independent child out of the parent repository’s Changes list.
    if name == "zeta" {
        fs::create_dir_all(dir.join(".git/info")).unwrap();
        fs::write(dir.join(".git/info/exclude"), "/sub/\n").unwrap();
    }
    fs::write(dir.join(filename), "modified\n").unwrap();
}

fn refresh(h: &mut Desktop, count: usize) {
    wait_for(h, |a| {
        let entries = &a.scm_view().repo_entries;
        entries.len() == count
            && entries.iter().all(|r| {
                let expected = format!("{}.txt", r.display_name);
                r.snapshot.as_ref().is_some_and(|s| {
                    s.working_tree
                        .iter()
                        .any(|file| file.rel_path == Path::new(&expected))
                })
            })
    });
    h.frame();
    h.settle();
}

// An empty list on re-entry deliberately relies on the saved untitled session.
fn open(root: &Path, create_roots: &[&str], count: usize) -> Desktop {
    fs::create_dir_all(root.join("user/User")).unwrap();
    let mut a = WorkbenchApp::with_options(
        vec![],
        Platform::MacOs,
        Some(root.join("user/User/settings.json")),
        Some(root.join("user/session.jsonc")),
        false,
    );
    a.set_local_history_root_for_test(root.join("user/History"));
    a.set_extensions_dir(root.join("extensions"));
    for &name in create_roots {
        create(root, name);
    }
    for &name in create_roots {
        a.add_root_folder(root.join(name), None);
    }
    let mut h = desktop(a);
    if h.app.activity_view != ActivityView::SourceControl || !h.app.side_bar_visible {
        shortcut(&mut h, "ctrl-shift-g");
    }
    assert_eq!(h.app.activity_view, ActivityView::SourceControl);
    refresh(&mut h, count);
    h
}

fn side(h: &Desktop) -> Rect {
    h.app.last_layout.side_bar_rect.unwrap()
}

// Each name occurs again in the collapsible Changes section. Restrict clicks
// to its first occurrence, the row under SOURCE CONTROL PROVIDERS.
fn first(h: &Desktop, name: &str) -> Option<Rect> {
    let sidebar = side(h);
    h.all(Role::Label)
        .into_iter()
        .filter(|e| e.name() == Some(name) && sidebar.contains(e.center().0, e.center().1))
        .map(|e| e.rect())
        .min_by(|a, b| a.y.total_cmp(&b.y))
}

fn row(h: &Desktop, name: &str) -> Rect {
    first(h, name).unwrap_or_else(|| panic!("missing repository row {name}"))
}

fn selected(h: &Desktop) -> Option<&str> {
    let model = h.app.scm_view();
    model
        .repo_entries
        .iter()
        .find(|e| Some(e.root_id) == model.selected_repo)
        .map(|e| e.display_name.as_str())
}

fn choose(h: &mut Desktop, name: &str) {
    h.click_at(center(row(h, name)));
    h.leave();
    h.settle();
    assert_eq!(selected(h), Some(name));
}

fn focus(h: &mut Desktop) {
    h.app
        .execute_command(CommandId("workbench.scm.repositories.focus"));
    h.frame();
    h.settle();
}

fn pixel(h: &Desktop, x: f32, y: f32) -> u32 {
    let s = h.snapshot();
    s.pixels[y as usize * s.width as usize + x as usize]
}

const THREE: [&str; 3] = ["alpha", "beta", "gamma"];
fn files(h: &Desktop) -> [bool; 3] {
    THREE.map(|n| first(h, &format!("{n}.txt")).is_some())
}
fn fills(h: &Desktop) -> [u32; 3] {
    THREE.map(|n| pixel(h, side(h).right() - 48., center(row(h, n)).1))
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_focus_orders_nested_providers_above_changes() {
    isolated(|root| {
        let mut h = open(root, &["zeta", "alpha", "zeta/sub"], 3);
        let hidden = first(&h, "SOURCE CONTROL PROVIDERS").is_none();
        focus(&mut h);
        let [zeta, sub, alpha] = ["zeta", "sub", "alpha"].map(|n| first(&h, n));
        let nested = match (zeta, sub, alpha, first(&h, "zeta.txt")) {
            (Some(z), Some(s), Some(a), Some(changes)) => {
                z.y < s.y && s.y < a.y && s.x > z.x && z.x == a.x && a.y < changes.y
            }
            _ => false,
        };
        assert!(
            hidden && nested,
            "[RK-8920] Repositories should start hidden and focus should show zeta, indented sub, then alpha above Changes"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_nested_provider_paints_the_parent_guide() {
    isolated(|root| {
        let mut h = open(root, &["zeta", "zeta/sub"], 2);
        focus(&mut h);
        choose(&mut h, "sub");
        let child = row(&h, "sub");
        let parent = row(&h, "zeta");
        let x = side(&h).x + 4. + 16.;
        // Sample the central 15 rows, clear of any top/bottom focus outline.
        // Compare adjacent pixels to reject a solid row background.
        let guide = (-7..=7).all(|dy| {
            let y = center(child).1 + dy as f32;
            let stroke = pixel(&h, x, y);
            stroke != pixel(&h, x - 1., y) && stroke != pixel(&h, x + 1., y)
        });
        assert!(
            child.x > parent.x && guide,
            "[RK-8921] Selecting the nested sub repository should draw its parent guide 20px from the pane edge"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_toggle_and_escape_keep_provider_contents_separate_from_selection() {
    isolated(|root| {
        let mut h = open(root, &THREE, 3);
        focus(&mut h);
        choose(&mut h, "alpha");
        let [active, b, c] = fills(&h);
        assert_ne!(active, b);
        assert_eq!(b, c);
        h.key(Key::Down);
        h.settle();
        shortcut(&mut h, "ctrl-space");
        let toggled = (files(&h), fills(&h).map(|bg| bg == active));
        h.key(Key::Escape);
        h.settle();
        let cleared = (files(&h), fills(&h).map(|bg| bg == active));
        choose(&mut h, "gamma");
        choose(&mut h, "beta");
        let resynced = (files(&h), fills(&h).map(|bg| bg == active));
        assert!(
            toggled == ([true, false, false], [true, true, false])
                && cleared == ([true, false, false], [false; 3])
                && resynced == ([false, true, false], [false, true, false]),
            "[RK-8922] Down and Ctrl+Space should select alpha and beta, Escape should clear row fills, and both should leave only alpha files visible until switching repositories"
        );
    });
}

#[test]
#[ignore = "explicit difference suite"]
fn scm_reopen_preserves_visible_beta_and_sorts_late_delta_by_name() {
    isolated(|root| {
        let mut h = open(root, &THREE, 3);
        choose(&mut h, "beta");
        h.app.execute_command(CommandId(
            "workbench.scm.action.repositories.setSortKey.name",
        ));
        h.advance(Duration::from_secs(5));
        h.frame();
        h.settle();
        h.app.save_session_now().unwrap();
        drop(h);
        assert!(root.join("user/session.jsonc").is_file());
        let mut reopened = open(root, &[], 3);
        let visible = files(&reopened);
        let restored = selected(&reopened) == Some("beta") && visible == [false, true, false];
        create(root, "delta");
        reopened.app.add_root_folder(root.join("delta"), None);
        refresh(&mut reopened, 4);
        reopened.resize(1024, 1050);
        reopened.settle();
        let order = ["alpha", "beta", "delta", "gamma"];
        let providers = order.map(|n| row(&reopened, n).y);
        let changes = order.map(|n| first(&reopened, &format!("{n}.txt")));
        let ordered_files = changes
            .windows(2)
            .all(|pair| matches!((pair[0],pair[1]),(Some(a),Some(b)) if a.y < b.y));
        let all_by_name = providers.windows(2).all(|ys| ys[0] < ys[1]) && ordered_files;
        assert!(
            restored && all_by_name,
            "[RK-8923] Reopening should restore beta alone and a newly discovered delta should show all repositories in alpha, beta, delta, gamma order"
        );
    });
}
