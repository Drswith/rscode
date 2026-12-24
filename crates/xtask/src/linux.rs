//! Linux desktop integration (`rscode.desktop`, `hicolor` icons) and package metadata helpers.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;

use crate::model::{APP_DISPLAY_NAME, DistFormat, Version};

/// Generates the XDG `rscode.desktop` entry aligned with Wayland `app_id` and X11 `WM_CLASS`.
#[must_use]
pub fn render_desktop_entry() -> String {
    format!(
        "[Desktop Entry]\n\
Type=Application\n\
Name={APP_DISPLAY_NAME}\n\
Comment=Lightweight pure-CPU code editor\n\
Exec=rscode %F\n\
Icon=rscode\n\
Terminal=false\n\
Categories=Development;TextEditor;IDE;\n\
MimeType=text/plain;inode/directory;\n\
StartupWMClass=rscode\n\
StartupNotify=true\n"
    )
}

/// Performs deterministic validation of an XDG `.desktop` entry.
pub fn validate_desktop_entry(contents: &str) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let trimmed = contents.trim_start();
    if !trimmed.starts_with("[Desktop Entry]") {
        errors.push("missing `[Desktop Entry]` header".to_owned());
    }
    for required in [
        "Type=Application",
        "Exec=rscode %F",
        "StartupWMClass=rscode",
        "MimeType=text/plain;inode/directory;",
        "Icon=rscode",
    ] {
        if !contents.lines().any(|line| line.trim() == required) {
            errors.push(format!("missing required key `{required}`"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Packager invocation metadata emitted alongside Linux staging artifacts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LinuxPackageCommand {
    /// Target format.
    pub format: DistFormat,
    /// Human-readable command template to invoke in CI (`manylinux_2_28`).
    pub command: String,
    /// Short note explaining build constraints.
    pub note: String,
}

/// Returns recommended Linux packager commands matching `ADR-0003`.
#[must_use]
pub fn linux_package_commands(version: &Version, target_triple: &str) -> Vec<LinuxPackageCommand> {
    vec![
        LinuxPackageCommand {
            format: DistFormat::LinuxTarGz,
            command: format!(
                "tar -C linux-stage -czf rscode-{version}-{target_triple}.tar.gz rscode-{version}-{target_triple}"
            ),
            note: "Desktop archive requiring glibc <= 2.28 (never static musl).".to_owned(),
        },
        LinuxPackageCommand {
            format: DistFormat::LinuxDeb,
            command: format!("cargo deb --package rscode --target {target_triple} --no-build"),
            note: "Generated via MIT-licensed cargo-deb.".to_owned(),
        },
        LinuxPackageCommand {
            format: DistFormat::LinuxRpm,
            command: format!(
                "cargo generate-rpm --package rscode --target {target_triple}"
            ),
            note: "Generated via MIT-licensed cargo-generate-rpm (strip enabled in release profile).".to_owned(),
        },
        LinuxPackageCommand {
            format: DistFormat::LinuxAppImage,
            command: format!(
                "appimagetool AppDir rscode-{version}-{target_triple}.AppImage"
            ),
            note: "Uses modern static AppImage runtime (no libfuse2 dependency).".to_owned(),
        },
    ]
}

/// Stages Linux desktop directory structure (`bin/rscode`, `share/applications/rscode.desktop`,
/// `share/icons/hicolor/256x256/apps/rscode.png`, and packager metadata JSON).
pub fn stage_linux_bundle(
    workspace_root: &Path,
    out_dir: &Path,
    version: &Version,
    target_triple: &str,
    binary_src: Option<&Path>,
) -> Result<PathBuf> {
    let bundle_name = format!("rscode-{version}-{target_triple}");
    let stage_root = out_dir.join("linux-stage").join(&bundle_name);
    let bin_dir = stage_root.join("bin");
    let apps_dir = stage_root.join("share").join("applications");
    let icon_dir = stage_root
        .join("share")
        .join("icons")
        .join("hicolor")
        .join("256x256")
        .join("apps");
    let scalable_dir = stage_root
        .join("share")
        .join("icons")
        .join("hicolor")
        .join("scalable")
        .join("apps");

    fs::create_dir_all(&bin_dir)?;
    fs::create_dir_all(&apps_dir)?;
    fs::create_dir_all(&icon_dir)?;
    fs::create_dir_all(&scalable_dir)?;

    let bin_dest = bin_dir.join("rscode");
    if let Some(src) = binary_src {
        fs::copy(src, &bin_dest).with_context(|| {
            format!("failed to copy `{}` to `{}`", src.display(), bin_dest.display())
        })?;
    } else {
        fs::write(&bin_dest, "#!/bin/sh\necho 'rscode placeholder (--skip-build)'\n")?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&bin_dest)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&bin_dest, perms)?;
    }

    fs::write(apps_dir.join("rscode.desktop"), render_desktop_entry())?;

    let assets_dir = workspace_root.join("crates").join("rscode").join("assets");
    let png_src = assets_dir.join("rscode.png");
    if png_src.is_file() {
        fs::copy(&png_src, icon_dir.join("rscode.png"))?;
    }
    let svg_src = assets_dir.join("rscode.svg");
    if svg_src.is_file() {
        fs::copy(&svg_src, scalable_dir.join("rscode.svg"))?;
    }

    let commands_json =
        serde_json::to_string_pretty(&linux_package_commands(version, target_triple))?;
    fs::write(out_dir.join("linux-packagers.json"), commands_json)?;

    Ok(stage_root)
}

/// Stages the headless static `musl` remote server layout (`M9` `rscode-server`).
pub fn stage_remote_server_bundle(
    out_dir: &Path,
    version: &Version,
    target_triple: &str,
    binary_src: Option<&Path>,
) -> Result<PathBuf> {
    let dir = out_dir.join(format!("rscode-server-v{version}-{target_triple}"));
    fs::create_dir_all(&dir)?;
    let bin_dest = dir.join("rscode-server");
    if let Some(src) = binary_src {
        fs::copy(src, &bin_dest)?;
    } else {
        fs::write(&bin_dest, b"rscode-server static musl placeholder\n")?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&bin_dest)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&bin_dest, perms)?;
    }
    fs::write(
        dir.join("README.txt"),
        "Headless static musl rscode-server staging layout (ADR-0003 / M9).\n",
    )?;
    Ok(dir)
}
