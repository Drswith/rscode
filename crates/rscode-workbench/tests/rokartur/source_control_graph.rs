//! SCM graph and live Git interaction ports. See the attribution on the test entry point.
use super::{
    Desktop, Key, Role, by_name, center, configure, hover, icon, menu, names, open, support,
};
use rscode_workbench::{
    ScmGraphGeom, WorkbenchApp, begin_scm_graph_geom_capture, take_scm_graph_geom_capture,
};
use rscode_workspace::{Platform, read_git_history};
use std::{env, fs, path::Path, process::Command};
use support::{desktop, fixture, wait_for};

// All Git operations, including those on app worker threads, inherit this private
// environment from a new libtest process. Never mutate the environment of other tests.
fn isolated(name: &str, run: impl FnOnce(&Path)) {
    let scratch = fixture();
    let root = &scratch.0;
    if env::var("RK_SCM_CASE").as_deref() == Ok(name)
        && env::var("GIT_CONFIG_NOSYSTEM").as_deref() == Ok("1")
    {
        for (key, _) in env::vars_os() {
            let key = key.to_string_lossy().to_ascii_uppercase();
            if key.starts_with("GIT_") {
                assert!(matches!(
                    key.as_str(),
                    "GIT_AUTHOR_NAME"
                        | "GIT_COMMITTER_NAME"
                        | "GIT_AUTHOR_EMAIL"
                        | "GIT_COMMITTER_EMAIL"
                        | "GIT_CONFIG_NOSYSTEM"
                        | "GIT_CONFIG_GLOBAL"
                        | "GIT_CONFIG_COUNT"
                        | "GIT_CONFIG_KEY_0"
                        | "GIT_CONFIG_KEY_1"
                        | "GIT_CONFIG_KEY_2"
                        | "GIT_CONFIG_KEY_3"
                        | "GIT_CONFIG_VALUE_0"
                        | "GIT_CONFIG_VALUE_1"
                        | "GIT_CONFIG_VALUE_2"
                        | "GIT_CONFIG_VALUE_3"
                        | "GIT_TERMINAL_PROMPT"
                        | "GIT_ALLOW_PROTOCOL"
                ));
            }
        }
        git(root, &["init", "--template=", "-b", "main"]);
        run(root);
        return;
    }
    let hooks = root.join("empty-hooks");
    fs::create_dir(&hooks).unwrap();
    let mut cmd = Command::new(env::current_exe().unwrap());
    cmd.env_clear().current_dir(root);
    for key in [
        "PATH",
        "SystemRoot",
        "DYLD_FALLBACK_LIBRARY_PATH",
        "LD_LIBRARY_PATH",
    ] {
        if let Some(value) = env::var_os(key) {
            cmd.env(key, value);
        }
    }
    for key in [
        "HOME",
        "USERPROFILE",
        "XDG_CONFIG_HOME",
        "TMPDIR",
        "TMP",
        "TEMP",
    ] {
        cmd.env(key, root);
    }
    for key in ["GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME"] {
        cmd.env(key, "Ana");
    }
    for key in ["GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"] {
        cmd.env(key, "ana@example.invalid");
    }
    cmd.env("GIT_CONFIG_GLOBAL", root.join("no-config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_COUNT", "4")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", hooks)
        .env("GIT_CONFIG_KEY_1", "commit.gpgSign")
        .env("GIT_CONFIG_VALUE_1", "false")
        .env("GIT_CONFIG_KEY_2", "tag.gpgSign")
        .env("GIT_CONFIG_VALUE_2", "false")
        .env("GIT_CONFIG_KEY_3", "core.fsmonitor")
        .env("GIT_CONFIG_VALUE_3", "false")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("RK_SCM_CASE", name)
        .args([
            "--exact",
            &format!("graph::{name}"),
            "--include-ignored",
            "--nocapture",
            "--test-threads=1",
        ]);
    let output = cmd.output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("running 1 test"), "{stdout}\n{stderr}");
    if !output.status.success() {
        if let Some(line) = stderr.lines().find(|line| line.starts_with("[RK-6")) {
            panic!("{line}");
        }
        panic!("{stdout}\n{stderr}");
    }
}
fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
fn commit(root: &Path, msg: &str, files: &[&str]) {
    for file in files {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "initial\n").unwrap();
    }
    git(root, &["add", "--all"]);
    git(root, &["commit", "-m", msg]);
}
fn app(root: &Path) -> Desktop {
    let mut h = desktop(WorkbenchApp::with_options(
        vec![root.to_owned()],
        Platform::MacOs,
        None,
        None,
        false,
    ));
    wait_for(&mut h, |a| a.scm_view().snapshot().is_some());
    h
}
fn geom(h: &mut Desktop) -> ScmGraphGeom {
    begin_scm_graph_geom_capture();
    h.frame();
    take_scm_graph_geom_capture()
}
fn graph(root: &Path) -> (Desktop, ScmGraphGeom) {
    commit(root, "$(github) Merge pull request", &["a.ts"]);
    git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(root, &["tag", "v0.21.0"]);
    let mut h = app(root);
    open(&mut h);
    wait_for(&mut h, |a| {
        a.scm_view()
            .history()
            .is_some_and(|x| !x.commits.is_empty())
    });
    let body = geom(&mut h);
    assert_eq!(body.commit_rows.len(), 1);
    (h, body)
}
#[test]
fn the_scm_container_lays_out_changes_and_graph_as_panes() {
    isolated(
        "the_scm_container_lays_out_changes_and_graph_as_panes",
        |root| {
            let (mut h, body) = graph(root);
            let p = center(body.chevron_rect.unwrap());
            assert!(body.header_rect.unwrap().y > by_name(&h, "Commit").1);
            h.click_at(p);
            h.settle();
            let closed = geom(&mut h);
            assert!(closed.commit_rows.is_empty());
            by_name(&h, "Commit");
            h.click_at(center(closed.chevron_rect.unwrap()));
            h.settle();
            assert_eq!(geom(&mut h).commit_rows.len(), 1);
        },
    );
}
#[test]
#[ignore = "explicit difference suite"]
fn a_subject_draws_its_icons() {
    isolated("a_subject_draws_its_icons", |root| {
        let (h, body) = graph(root);
        let row = body.commit_rows[0];
        let glyph = icon("github");
        assert!(
            h.all(Role::Label)
                .iter()
                .any(|e| row.contains(e.center().0, e.center().1) && e.name() == Some(&glyph)),
            "[RK-614] Graph does not render the github Codicon in the commit subject"
        );
    });
}
#[test]
fn the_picker_label_names_the_filter() {
    isolated("the_picker_label_names_the_filter", |root| {
        let (h, body) = graph(root);
        support::label(&h, body.auto_rect.unwrap(), "Auto");
    });
}
#[test]
fn a_history_item_menu_offers_each_ref_action_per_ref() {
    isolated(
        "a_history_item_menu_offers_each_ref_action_per_ref",
        |root| {
            let (mut h, body) = graph(root);
            h.secondary_click_at(center(body.commit_rows[0]));
            h.settle();
            let entries = menu();
            assert!(entries.iter().any(|s| s == "Copy Commit Hash"));
            assert!(
                entries.iter().any(|s| s == "Checkout >")
                    && entries.iter().any(|s| s == "Delete Branch >")
            );
            let labels = |name| {
                super::rows::children(name)
                    .into_iter()
                    .filter_map(|e| {
                        if let super::VscMenuEntry::Item { label, .. } = e {
                            Some(label)
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            };
            let checkout = labels("Checkout");
            let delete = labels("Delete Branch");
            assert!(
                checkout.iter().any(|s| s == "main") && checkout.iter().any(|s| s == "v0.21.0")
            );
            assert!(delete.iter().any(|s| s == "main") && !delete.iter().any(|s| s == "v0.21.0"));
        },
    );
}
#[test]
fn a_history_item_hover_shows_the_references_before_the_commands() {
    isolated(
        "a_history_item_hover_shows_the_references_before_the_commands",
        |root| {
            let (mut h, body) = graph(root);
            let row = body.commit_rows[0];
            hover(&mut h, center(row));
            let card = h
                .all(Role::Label)
                .into_iter()
                .filter(|e| e.rect().x > row.right())
                .filter_map(|e| Some((e.name()?.to_owned(), e.rect().y)))
                .collect::<Vec<_>>();
            let y = |name| card.iter().find(|(n, _)| n == name).unwrap().1;
            for name in ["main", "origin/main", "v0.21.0"] {
                assert!(y("Ana") < y(name));
            }
        },
    );
}
fn changed(root: &Path) -> Desktop {
    commit(root, "C", &["a.ts"]);
    fs::write(root.join("a.ts"), "changed\n").unwrap();
    let mut h = app(root);
    open(&mut h);
    wait_for(&mut h, |a| {
        a.scm_view()
            .snapshot()
            .is_some_and(|s| s.working_tree.len() == 1)
    });
    h
}
#[test]
#[ignore = "explicit difference suite"]
fn a_changes_row_opens_on_double_click_in_double_click_open_mode() {
    isolated(
        "a_changes_row_opens_on_double_click_in_double_click_open_mode",
        |root| {
            let mut h = changed(root);
            configure(&mut h, r#"{"workbench.list.openMode":"doubleClick"}"#);
            let p = by_name(&h, "a.ts");
            h.click_at(p);
            h.settle();
            for _ in 0..200 {
                if h.app.active_diff_tab().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
                h.frame();
            }
            assert!(
                h.app.active_diff_tab().is_none(),
                "[RK-615] single click opens a Git diff even with workbench.list.openMode=doubleClick"
            );
            h.double_click(Role::Label, "a.ts");
            h.settle();
            wait_for(&mut h, |a| a.active_diff_tab().is_some());
            assert_eq!(h.app.active_diff_tab().unwrap().rel_path, Path::new("a.ts"));
        },
    );
}
#[test]
fn a_hovered_row_shows_its_inline_actions() {
    isolated("a_hovered_row_shows_its_inline_actions", |root| {
        let mut h = changed(root);
        let p = by_name(&h, "a.ts");
        let glyph = icon("add");
        assert!(!names(&h).contains(&glyph));
        hover(&mut h, p);
        let button = by_name(&h, &glyph);
        assert!((button.1 - p.1).abs() < 2.);
        h.click_at(button);
        h.settle();
        wait_for(&mut h, |a| {
            a.scm_view().snapshot().is_some_and(|s| s.staged.len() == 1)
        });
        assert_eq!(
            h.app.scm_view().snapshot().unwrap().staged[0].rel_path,
            Path::new("a.ts")
        );
        assert!(h.app.active_diff_tab().is_none());
        h.key(Key::Escape);
    });
}
#[test]
fn the_action_buttons_chevron_runs_a_secondary_command() {
    isolated(
        "the_action_buttons_chevron_runs_a_secondary_command",
        |root| {
            commit(root, "C", &["a.ts", "b.ts"]);
            fs::write(root.join("a.ts"), "staged\n").unwrap();
            fs::write(root.join("b.ts"), "unstaged\n").unwrap();
            git(root, &["add", "a.ts"]);
            let mut h = app(root);
            open(&mut h);
            wait_for(&mut h, |a| {
                a.scm_view()
                    .snapshot()
                    .is_some_and(|s| s.staged.len() == 1 && s.working_tree.len() == 1)
            });
            super::focus(&mut h);
            h.type_text("commit staged");
            h.settle();
            let (x, y) = (super::field(&h).right() - 12., by_name(&h, "Commit").1);
            h.click_at((x, y));
            h.settle();
            assert_eq!(menu()[..3], ["Commit", "Commit Staged", "Commit All"]);
            let target = support::label(&h, super::active_menu_rect().unwrap(), "Commit Staged");
            h.click_at(center(target));
            h.settle();
            wait_for(&mut h, |a| {
                a.scm_view().snapshot().is_some_and(|s| s.staged.is_empty())
            });
            let history = read_git_history(root, 2).unwrap();
            assert_eq!(history.commits[0].subject, "commit staged");
            assert_eq!(
                h.app.scm_view().snapshot().unwrap().working_tree[0].rel_path,
                Path::new("b.ts")
            );
        },
    );
}
