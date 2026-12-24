//! Static architecture DAG & `#![forbid(unsafe_code)]` enforcement test (M0-AC1).

use std::fs;
use std::path::PathBuf;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root must exist")
        .to_path_buf()
}

#[test]
fn enforces_seven_crate_dag_and_forbid_unsafe_boundaries() {
    let root = workspace_root();
    let expected_crates = [
        ("rscode-core", true, false),
        ("rscode-syntax", true, false),
        ("rscode-theme", true, false),
        ("rscode-workspace", true, false),
        ("rscode-terminal", false, false), // sole crate permitted controlled OS PTY unsafe in M3
        ("rscode-workbench", true, true),  // sole UI library crate permitted cpui* dependencies
        ("rscode", true, true),            // binary entrypoint permitted cpui/cpui-desktop
    ];

    for (crate_name, must_forbid_unsafe, may_depend_on_cpui) in expected_crates {
        let crate_dir = root.join("crates").join(crate_name);
        let manifest_path = crate_dir.join("Cargo.toml");
        assert!(
            manifest_path.is_file(),
            "missing expected workspace crate manifest: {}",
            manifest_path.display()
        );
        let manifest = fs::read_to_string(&manifest_path).unwrap();

        if !may_depend_on_cpui {
            for forbidden_ui_dep in ["cpui", "cpui-render", "cpui-desktop", "cpui-icons"] {
                assert!(
                    !manifest.contains(forbidden_ui_dep),
                    "headless crate `{crate_name}` must not depend on `{forbidden_ui_dep}`"
                );
            }
        }

        let entry_rs = if crate_dir.join("src/lib.rs").is_file() {
            crate_dir.join("src/lib.rs")
        } else {
            crate_dir.join("src/main.rs")
        };
        let src = fs::read_to_string(&entry_rs).unwrap();
        if must_forbid_unsafe {
            assert!(
                src.contains("#![forbid(unsafe_code)]"),
                "crate `{crate_name}` must declare `#![forbid(unsafe_code)]` in {}",
                entry_rs.display()
            );
        }
    }

    // Verify compliance artifacts exist at repository root.
    for required_file in [
        "LICENSE",
        "NOTICE",
        "deny.toml",
        "docs/ARCHITECTURE.md",
        "docs/ADR-0001-pure-cpu-and-clean-room-baselines.md",
    ] {
        assert!(
            root.join(required_file).is_file(),
            "missing required M0 artifact: {required_file}"
        );
    }
}
