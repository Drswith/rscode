//! Cross-platform desktop packaging, verification, signing, and update library for `rscode`.
//!
//! Implements `M6` (`DRS-308`), `M9` (`DRS-309`, `M9-AC5`), and `ADR-0003`:
//! - Single-source `VERSION` parsing and SemVer 2.0.0 precedence ordering
//! - macOS `.app`/`.dmg` staging, `Info.plist`, and `--pagesize=4096` signing
//! - Windows dual-mode `bin/rscode.cmd` (CRLF) / `bin/rscode` (LF) shims, WiX `.wxs`, and NSIS `.nsi`
//! - Linux `rscode.desktop`, `hicolor` icons, and pure-Rust ELF `GLIBC_2.28` floor checking
//! - Pure-Rust static `musl` ELF64 verifier (`PT_INTERP` / `DT_NEEDED` rejection, `<= 6 MB` gate)
//! - Pure-Rust `sha2` `SHA256SUMS` generation and verification
//! - Detached Ed25519 manifest signing, verification, and atomic same-partition binary updates
//! - Homebrew Cask, Scoop, and WinGet package manager manifest generators and validators

#![forbid(unsafe_code)]

pub mod archive;
pub mod checksum;
pub mod cua_pair;
pub mod dist;
pub mod dom_spec;
pub mod elf;
pub mod glibc;
pub mod ledger_check;
pub mod linux;
pub mod macos;
pub mod model;
pub mod nls_audit;
pub mod parity;
pub mod pkg_managers;
pub mod signing;
pub mod updater;
pub mod visual_audit;
pub mod vscode_src_check;
pub mod windows;

pub use checksum::{
    ChecksumError, build_release_asset, format_sha256sums, sha256_bytes, sha256_file,
    verify_sha256sums,
};
pub use cua_pair::{CuaPairOptions, CuaPairOutcome, run_cua_pair};
pub use dist::{DistOptions, DistOutcome, DistPlan, plan_dist, run_dist, workspace_root_from_env};
pub use dom_spec::{
    CropRect, DEFAULT_DOM_SPEC_REL_PATH, DomRect, ExtractDomSpecOptions, ExtractDomSpecOutcome,
    LiveDomSpec, LiveModeSpec, LiveRegionSpec, REQUIRED_CAPTURE_ENGINE, REQUIRED_MODES,
    REQUIRED_REGIONS, REQUIRED_VSCODE_VERSION, ViewportSpec, load_live_dom_spec,
    run_extract_dom_spec, validate_spec_metadata, verify_live_crops,
};
pub use elf::{
    REMOTE_SERVER_MAX_BYTES, StaticElfError, check_linux_static_musl_elf, check_size_ceiling,
    verify_linux_static_musl_elf,
};
pub use glibc::{GlibcError, GlibcReport, check_glibc_floor, verify_elf_bytes_glibc_floor};
pub use ledger_check::{
    DEFAULT_LEDGER_REL_PATH, LedgerCheckOptions, LedgerCheckOutcome, LedgerState, LedgerUnit,
    MIN_LEDGER_UNITS, collect_real_test_functions, parse_ledger_toml, run_ledger_check,
};
pub use model::{
    APP_DISPLAY_NAME, APP_IDENTIFIER, DistFormat, LINUX_GLIBC_FLOOR, MACOS_MIN_SYSTEM_VERSION,
    ModelError, SignedReleaseAsset, TargetPlatform, Version, WIX_UPGRADE_CODE,
    default_host_target, parse_formats_csv, parse_version, read_workspace_version,
    strip_prerelease_numeric,
};
pub use nls_audit::{
    DEFAULT_MIN_NLS_COVERAGE, NlsAuditOptions, NlsAuditOutcome, NlsBindingSite, run_nls_audit,
};
pub use pkg_managers::{
    GeneratedPkgManifests, PkgHashes, WingetManifests, generate_all_pkg_manifests,
    render_homebrew_cask, render_scoop_manifest, render_winget_manifests, validate_homebrew_cask,
    validate_scoop_manifest, validate_winget_manifests, write_pkg_manifests,
};
pub use signing::{
    ReleaseManifest, SigningError, canonical_asset_bytes, canonical_manifest_bytes, decode_key_32,
    sign_asset, sign_bytes, sign_manifest_file, sign_release_manifest, verify_asset_signature,
    verify_bytes, verify_manifest_file, verify_release_manifest, verifying_key_from_seed,
};
pub use updater::{
    UpdateError, apply_verified_binary_update, apply_verified_manifest_update,
    verify_update_payload,
};
pub use visual_audit::{
    ALLOWED_STEP_ACTIONS, AuditSummary, CellAuditResult, DiffBbox, DualAuditMetrics,
    FRAMES_PER_MODE, FULL_WINDOW_HEIGHT, FULL_WINDOW_PIXELS, FULL_WINDOW_WIDTH, GlyphBox,
    GlyphBoxKind, MAX_CENTROID_DELTA_PX, MAX_FG_PEAK_DELTA, MAX_STRUCTURAL_CHANNEL_DELTA,
    MAX_STRUCTURAL_DIFF_RATIO, TOTAL_UI_PAIR_CELLS, UiStepAction, UiStepFrame, UiStepSuite,
    VisualAuditOptions, VisualAuditOutcome, clear_triptychs_dir, compute_top_diff_bboxes,
    has_all_126_crops, has_all_144_crops, load_ui_step_suite, parse_glyph_boxes,
    pixel_check_full_window, render_diagnostic_triptych, render_diff_heatmap, run_visual_audit,
    should_emit_triptych, validate_ui_step_suite,
};
pub use vscode_src_check::{
    DEFAULT_OUT_REL_PATH, DEFAULT_REF_DOM_REL_PATH, LedgerPathReport, SubsystemReport,
    VscodeSrcCheckOptions, VscodeSrcCheckReport, resolve_vscode_src_dir, run_vscode_src_check,
};
