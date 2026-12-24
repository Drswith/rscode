//! Build script for `rscode-server`: exposes root `VERSION` as `RSCODE_VERSION`.

use std::fs;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=../../VERSION");

    if let Ok(raw) = fs::read_to_string(Path::new("../../VERSION")) {
        let ver = raw.trim();
        if !ver.is_empty() {
            println!("cargo:rustc-env=RSCODE_VERSION={ver}");
        }
    }
}
