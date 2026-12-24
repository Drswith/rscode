//! Orchestration for `cargo xtask dist` across macOS, Windows, and Linux targets.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::archive::{create_stored_zip, create_tar_gz};
use crate::checksum::{build_release_asset, format_sha256sums};
use crate::elf::{REMOTE_SERVER_MAX_BYTES, check_linux_static_musl_elf, check_size_ceiling};
use crate::glibc::check_glibc_floor;
use crate::linux::{stage_linux_bundle, stage_remote_server_bundle};
use crate::macos::{MACOS_QUARANTINE_NOTE, create_dmg, stage_app_bundle};
use crate::model::{
    DistFormat, LINUX_GLIBC_FLOOR, SignedReleaseAsset, TargetPlatform, Version,
    default_host_target, parse_formats_csv, read_workspace_version,
};
use crate::signing::ReleaseManifest;
use crate::windows::stage_windows_bundle;

/// Input options for a `dist` invocation.
#[derive(Clone, Debug)]
pub struct DistOptions {
    /// Workspace root containing `VERSION` and `Cargo.toml`.
    pub workspace_root: PathBuf,
    /// Target triple to package.
    pub target_triple: String,
    /// Optional comma-separated format filter.
    pub formats_csv: Option<String>,
    /// Output directory for staged bundles, manifests, and `SHA256SUMS`.
    pub out_dir: PathBuf,
    /// Optional explicit path to a prebuilt binary.
    pub binary_path: Option<PathBuf>,
    /// Skip invoking `cargo build --release` (useful for tests/CI staging).
    pub skip_build: bool,
    /// Print planned outputs and commands without writing files or running builds.
    pub dry_run: bool,
}

/// Resolved execution plan produced before mutating disk or invoking external tools.
#[derive(Clone, Debug, Serialize)]
pub struct DistPlan {
    /// Single-source semantic version read from `VERSION`.
    pub version: String,
    /// Target triple.
    pub target_triple: String,
    /// Platform classification.
    pub platform: TargetPlatform,
    /// Selected artifact formats.
    pub formats: Vec<DistFormat>,
    /// Planned artifact filenames.
    pub artifacts: Vec<String>,
    /// Destination directory.
    pub out_dir: PathBuf,
    /// Planned external command lines.
    pub commands: Vec<String>,
    /// Whether this invocation is dry-run only.
    pub dry_run: bool,
    /// Whether `cargo build --release` is skipped.
    pub skip_build: bool,
}

/// Final outcome returned by [`run_dist`].
#[derive(Clone, Debug)]
pub struct DistOutcome {
    /// Executed or previewed plan.
    pub plan: DistPlan,
    /// Release asset metadata records written into `release-manifest.json`.
    pub assets: Vec<SignedReleaseAsset>,
    /// Formatted `SHA256SUMS` file content (empty on `--dry-run`).
    pub sha256sums: String,
}

/// Resolves and validates a [`DistPlan`] without touching the filesystem.
pub fn plan_dist(opts: &DistOptions) -> Result<(Version, DistPlan)> {
    let version = read_workspace_version(&opts.workspace_root)?;
    let platform = TargetPlatform::from_triple(&opts.target_triple)?;
    let formats = match &opts.formats_csv {
        Some(csv) => parse_formats_csv(csv, &opts.target_triple, platform)?,
        None => platform.default_formats().to_vec(),
    };
    let artifacts = formats
        .iter()
        .map(|f| f.artifact_filename(&version, &opts.target_triple))
        .collect();

    let pkg_name = match platform {
        TargetPlatform::LinuxMusl => "rscode-server",
        _ => "rscode",
    };
    let mut commands = Vec::new();
    if !opts.skip_build {
        commands.push(format!(
            "cargo build --release --package {pkg_name} --target {}",
            opts.target_triple
        ));
    }
    match platform {
        TargetPlatform::MacOs => {
            commands.push("codesign --force --deep --pagesize=4096 -s - RSCode.app".to_owned());
            if formats.contains(&DistFormat::MacDmg) && !opts.skip_build {
                commands.push(format!(
                    "hdiutil create -volname RSCode -srcfolder .dmg-stage -ov -format UDZO {}",
                    DistFormat::MacDmg.artifact_filename(&version, &opts.target_triple)
                ));
            }
        }
        TargetPlatform::Windows => {
            commands.push("stage portable/ + bin/rscode.cmd (CRLF) + bin/rscode (LF)".to_owned());
            commands.push("render rscode.wxs (locked UpgradeCode, 3-part ProductVersion)".to_owned());
            commands.push("render rscode.nsi".to_owned());
        }
        TargetPlatform::LinuxGnu => {
            commands.push(format!(
                "check_glibc_floor <= {}.{} (reject static musl)",
                LINUX_GLIBC_FLOOR.0, LINUX_GLIBC_FLOOR.1
            ));
            commands.push("stage rscode.desktop + hicolor icons + linux-packagers.json".to_owned());
        }
        TargetPlatform::LinuxMusl => {
            commands.push("verify_linux_static_musl_elf (no PT_INTERP, no DT_NEEDED, <= 6 MB)".to_owned());
            commands.push("stage headless static musl rscode-server".to_owned());
        }
    }

    Ok((
        version.clone(),
        DistPlan {
            version: version.to_string(),
            target_triple: opts.target_triple.clone(),
            platform,
            formats,
            artifacts,
            out_dir: opts.out_dir.clone(),
            commands,
            dry_run: opts.dry_run,
            skip_build: opts.skip_build,
        },
    ))
}

/// Runs `cargo xtask dist` end-to-end (or returns the validated plan in `--dry-run` mode).
pub fn run_dist(opts: &DistOptions) -> Result<DistOutcome> {
    let (version, plan) = plan_dist(opts)?;
    if opts.dry_run {
        return Ok(DistOutcome {
            plan,
            assets: Vec::new(),
            sha256sums: String::new(),
        });
    }

    fs::create_dir_all(&opts.out_dir).with_context(|| {
        format!("failed to create output directory `{}`", opts.out_dir.display())
    })?;

    let (binary_src, is_real_binary) = resolve_or_build_binary(opts, plan.platform)?;

    if plan.platform == TargetPlatform::LinuxGnu
        && is_real_binary
        && let Some(bin) = binary_src.as_deref()
    {
        check_glibc_floor(bin, LINUX_GLIBC_FLOOR).with_context(|| {
            format!(
                "GLIBC floor check failed for desktop Linux binary `{}`",
                bin.display()
            )
        })?;
    }

    if plan.platform == TargetPlatform::LinuxMusl
        && is_real_binary
        && let Some(bin) = binary_src.as_deref()
    {
        check_linux_static_musl_elf(bin).with_context(|| {
            format!(
                "static musl ELF64 check failed for remote server binary `{}`",
                bin.display()
            )
        })?;
    }

    let mut assets = Vec::new();
    match plan.platform {
        TargetPlatform::MacOs => {
            let app_dir = stage_app_bundle(
                &opts.workspace_root,
                &opts.out_dir,
                &version,
                binary_src.as_deref(),
                is_real_binary,
            )?;
            if plan.formats.contains(&DistFormat::MacAppBundle) {
                let filename =
                    DistFormat::MacAppBundle.artifact_filename(&version, &opts.target_triple);
                let archive_path = opts.out_dir.join(&filename);
                create_tar_gz(&opts.out_dir, "RSCode.app", &archive_path)?;
                assets.push(build_release_asset(
                    &archive_path,
                    filename,
                    &opts.target_triple,
                    DistFormat::MacAppBundle,
                )?);
            }
            if plan.formats.contains(&DistFormat::MacDmg) {
                let dmg_name = DistFormat::MacDmg.artifact_filename(&version, &opts.target_triple);
                let dmg_path = opts.out_dir.join(&dmg_name);
                if cfg!(target_os = "macos") && !opts.skip_build && is_real_binary {
                    create_dmg(&app_dir, &dmg_path)?;
                } else {
                    fs::write(
                        &dmg_path,
                        format!(
                            "rscode dmg staging marker ({dmg_name})\n{MACOS_QUARANTINE_NOTE}"
                        ),
                    )?;
                }
                assets.push(build_release_asset(
                    &dmg_path,
                    dmg_name,
                    &opts.target_triple,
                    DistFormat::MacDmg,
                )?);
            }
        }
        TargetPlatform::Windows => {
            let portable_dir = stage_windows_bundle(
                &opts.workspace_root,
                &opts.out_dir,
                &version,
                &opts.target_triple,
                binary_src.as_deref(),
            )?;
            for &format in &plan.formats {
                let filename = format.artifact_filename(&version, &opts.target_triple);
                let artifact_path = opts.out_dir.join(&filename);
                match format {
                    DistFormat::WinPortableZip => {
                        create_stored_zip(&portable_dir, &artifact_path)?;
                    }
                    DistFormat::WinMsi => {
                        let wxs = fs::read_to_string(opts.out_dir.join("rscode.wxs"))?;
                        fs::write(
                            &artifact_path,
                            format!("rscode WiX MSI staging manifest ({filename})\n{wxs}"),
                        )?;
                    }
                    DistFormat::WinNsisSetup => {
                        let nsi = fs::read_to_string(opts.out_dir.join("rscode.nsi"))?;
                        fs::write(
                            &artifact_path,
                            format!("rscode NSIS staging manifest ({filename})\n{nsi}"),
                        )?;
                    }
                    _ => continue,
                }
                assets.push(build_release_asset(
                    &artifact_path,
                    filename,
                    &opts.target_triple,
                    format,
                )?);
            }
        }
        TargetPlatform::LinuxGnu => {
            let stage_root = stage_linux_bundle(
                &opts.workspace_root,
                &opts.out_dir,
                &version,
                &opts.target_triple,
                binary_src.as_deref(),
            )?;
            let bundle_dir_name = stage_root
                .file_name()
                .and_then(|n| n.to_str())
                .context("linux stage dir name missing")?
                .to_owned();
            let linux_stage_parent = opts.out_dir.join("linux-stage");
            for &format in &plan.formats {
                let filename = format.artifact_filename(&version, &opts.target_triple);
                let artifact_path = opts.out_dir.join(&filename);
                match format {
                    DistFormat::LinuxTarGz => {
                        create_tar_gz(&linux_stage_parent, &bundle_dir_name, &artifact_path)?;
                    }
                    DistFormat::LinuxDeb | DistFormat::LinuxRpm | DistFormat::LinuxAppImage => {
                        let meta = fs::read_to_string(opts.out_dir.join("linux-packagers.json"))?;
                        fs::write(
                            &artifact_path,
                            format!("rscode linux staging manifest ({filename})\n{meta}"),
                        )?;
                    }
                    _ => continue,
                }
                assets.push(build_release_asset(
                    &artifact_path,
                    filename,
                    &opts.target_triple,
                    format,
                )?);
            }
        }
        TargetPlatform::LinuxMusl => {
            let server_dir = stage_remote_server_bundle(
                &opts.out_dir,
                &version,
                &opts.target_triple,
                binary_src.as_deref(),
            )?;
            let server_dir_name = server_dir
                .file_name()
                .and_then(|n| n.to_str())
                .context("remote server dir name missing")?
                .to_owned();
            let filename =
                DistFormat::RemoteServerMusl.artifact_filename(&version, &opts.target_triple);
            let archive_path = opts.out_dir.join(&filename);
            create_tar_gz(&opts.out_dir, &server_dir_name, &archive_path)?;
            check_size_ceiling(&archive_path, REMOTE_SERVER_MAX_BYTES).with_context(|| {
                format!(
                    "remote server archive `{}` exceeds 6 MB ceiling",
                    archive_path.display()
                )
            })?;
            assets.push(build_release_asset(
                &archive_path,
                filename,
                &opts.target_triple,
                DistFormat::RemoteServerMusl,
            )?);
        }
    }

    let sha256sums = format_sha256sums(&assets);
    fs::write(opts.out_dir.join("SHA256SUMS"), &sha256sums)
        .context("failed to write SHA256SUMS")?;
    let manifest = ReleaseManifest::unsigned(version.to_string(), assets.clone());
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(
        opts.out_dir.join("release-manifest.json"),
        format!("{manifest_json}\n"),
    )
    .context("failed to write release-manifest.json")?;

    Ok(DistOutcome {
        plan,
        assets,
        sha256sums,
    })
}

fn resolve_or_build_binary(
    opts: &DistOptions,
    platform: TargetPlatform,
) -> Result<(Option<PathBuf>, bool)> {
    if let Some(explicit) = &opts.binary_path {
        if !explicit.is_file() {
            bail!("--binary path `{}` does not exist", explicit.display());
        }
        return Ok((Some(explicit.clone()), true));
    }

    let bin_name = platform.binary_name();
    let target_bin = opts
        .workspace_root
        .join("target")
        .join(&opts.target_triple)
        .join("release")
        .join(bin_name);
    if target_bin.is_file() {
        return Ok((Some(target_bin), true));
    }

    if opts.skip_build {
        if opts.target_triple == default_host_target() {
            let host_release = opts.workspace_root.join("target").join("release").join(bin_name);
            if host_release.is_file() {
                return Ok((Some(host_release), true));
            }
        }
        return Ok((None, false));
    }

    let pkg_name = match platform {
        TargetPlatform::LinuxMusl => "rscode-server",
        _ => "rscode",
    };
    let status = Command::new("cargo")
        .current_dir(&opts.workspace_root)
        .args([
            "build",
            "--release",
            "--package",
            pkg_name,
            "--target",
            &opts.target_triple,
        ])
        .status()
        .context("failed to invoke cargo build --release")?;
    if !status.success() {
        bail!("cargo build --release failed with status {status}");
    }
    if !target_bin.is_file() {
        bail!("expected built binary at `{}`", target_bin.display());
    }
    Ok((Some(target_bin), true))
}

/// Resolves the workspace root directory from `CARGO_MANIFEST_DIR`.
#[must_use]
pub fn workspace_root_from_env() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}
