//! Cross-platform desktop packaging, verification, and checksum library for `rscode`.
//!
//! Implements `M6` (`DRS-308`) and `ADR-0003`:
//! - Single-source `VERSION` parsing and numeric WiX version stripping
//! - macOS `.app`/`.dmg` staging, `Info.plist`, and `--pagesize=4096` ad-hoc signing
//! - Windows dual-mode `bin/rscode.cmd` (CRLF) / `bin/rscode` (LF) shims, WiX `.wxs`, and NSIS `.nsi`
//! - Linux `rscode.desktop`, `hicolor` icons, and pure-Rust ELF `GLIBC_2.28` floor checking
//! - Pure-Rust `sha2` `SHA256SUMS` generation and verification

#![forbid(unsafe_code)]

pub mod archive;
pub mod checksum;
pub mod dist;
pub mod glibc;
pub mod linux;
pub mod macos;
pub mod model;
pub mod windows;

pub use checksum::{
    ChecksumError, build_release_asset, format_sha256sums, sha256_bytes, sha256_file,
    verify_sha256sums,
};
pub use dist::{DistOptions, DistOutcome, DistPlan, plan_dist, run_dist, workspace_root_from_env};
pub use glibc::{GlibcError, GlibcReport, check_glibc_floor, verify_elf_bytes_glibc_floor};
pub use model::{
    APP_DISPLAY_NAME, APP_IDENTIFIER, DistFormat, LINUX_GLIBC_FLOOR, MACOS_MIN_SYSTEM_VERSION,
    ModelError, SignedReleaseAsset, TargetPlatform, Version, WIX_UPGRADE_CODE,
    default_host_target, parse_formats_csv, parse_version, read_workspace_version,
    strip_prerelease_numeric,
};
