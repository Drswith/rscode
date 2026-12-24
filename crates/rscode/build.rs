//! Build script for `rscode`: exposes root `VERSION` and embeds Windows icon + `PerMonitorV2` manifest.

use std::env;
use std::fs;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=assets/rscode.rc");
    println!("cargo:rerun-if-changed=assets/rscode.ico");
    println!("cargo:rerun-if-changed=assets/rscode.exe.manifest");
    println!("cargo:rerun-if-changed=../../VERSION");

    if let Ok(raw) = fs::read_to_string(Path::new("../../VERSION")) {
        let ver = raw.trim();
        if !ver.is_empty() {
            println!("cargo:rustc-env=RSCODE_VERSION={ver}");
        }
    }

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_resources();
    }
}

#[cfg(windows)]
fn embed_windows_resources() {
    embed_resource::compile("assets/rscode.rc", embed_resource::NONE)
        .manifest_required()
        .expect("failed to compile Windows icon and PerMonitorV2 manifest resources");
}

#[cfg(not(windows))]
fn embed_windows_resources() {
    // Cross-compiling to Windows from a non-Windows host skips rc.exe invocation here.
}
