//! macOS `.app` bundle layout, `Info.plist`, codesign (`--pagesize=4096`), and `.dmg` helpers.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::model::{APP_DISPLAY_NAME, APP_IDENTIFIER, MACOS_MIN_SYSTEM_VERSION, Version};

/// Quarantine removal and shell integration guidance emitted with macOS Nightly/ad-hoc builds.
pub const MACOS_QUARANTINE_NOTE: &str = "\
macOS ad-hoc build note:
  If Gatekeeper blocks first launch, remove the quarantine attribute after moving RSCode.app to /Applications:
    xattr -dr com.apple.quarantine /Applications/RSCode.app

  To expose `rscode` in your shell PATH:
    sudo ln -sf /Applications/RSCode.app/Contents/Resources/app/bin/rscode /usr/local/bin/rscode

  To enable continuous key repeat (e.g. Vim/navigation keys):
    defaults write io.github.drswith.rscode ApplePressAndHoldEnabled -bool false
";

/// Generates the macOS `Contents/Info.plist` XML manifest for `RSCode.app`.
#[must_use]
pub fn render_info_plist(version: &Version) -> String {
    let short_version = version.numeric_triple();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>{APP_DISPLAY_NAME}</string>
    <key>CFBundleDisplayName</key>
    <string>{APP_DISPLAY_NAME}</string>
    <key>CFBundleIdentifier</key>
    <string>{APP_IDENTIFIER}</string>
    <key>CFBundleExecutable</key>
    <string>rscode</string>
    <key>CFBundleIconFile</key>
    <string>rscode.icns</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>{short_version}</string>
    <key>CFBundleVersion</key>
    <string>{version}</string>
    <key>LSMinimumSystemVersion</key>
    <string>{MACOS_MIN_SYSTEM_VERSION}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.developer-tools</string>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Source Code Document</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.source-code</string>
                <string>public.plain-text</string>
                <string>public.data</string>
            </array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Folder</string>
            <key>CFBundleTypeRole</key>
            <string>Viewer</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.folder</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
"#
    )
}

/// Generates the POSIX launcher wrapper placed at `Contents/Resources/app/bin/rscode`.
#[must_use]
pub fn render_macos_cli_shim() -> String {
    "#!/bin/sh\n\
set -eu\n\
SCRIPT_PATH=\"$0\"\n\
while [ -L \"$SCRIPT_PATH\" ]; do\n\
    LINK_TARGET=\"$(readlink \"$SCRIPT_PATH\")\"\n\
    case \"$LINK_TARGET\" in\n\
        /*) SCRIPT_PATH=\"$LINK_TARGET\" ;;\n\
        *) SCRIPT_PATH=\"$(dirname \"$SCRIPT_PATH\")/$LINK_TARGET\" ;;\n\
    esac\n\
done\n\
BIN_DIR=\"$(CDPATH= cd -- \"$(dirname -- \"$SCRIPT_PATH\")\" && pwd)\"\n\
exec \"$BIN_DIR/../../../MacOS/rscode\" \"$@\"\n"
        .to_owned()
}

/// Builds the exact `codesign` argument list enforcing `--pagesize=4096` (`ADR-0003`).
#[must_use]
pub fn codesign_args(app_bundle: &Path) -> Vec<String> {
    vec![
        "--force".to_owned(),
        "--deep".to_owned(),
        "--pagesize=4096".to_owned(),
        "-s".to_owned(),
        "-".to_owned(),
        app_bundle.display().to_string(),
    ]
}

/// Builds the `hdiutil create` argument list to package `app_bundle` into `dmg_path`.
#[must_use]
pub fn hdiutil_args(staging_dir: &Path, dmg_path: &Path) -> Vec<String> {
    vec![
        "create".to_owned(),
        "-volname".to_owned(),
        APP_DISPLAY_NAME.to_owned(),
        "-srcfolder".to_owned(),
        staging_dir.display().to_string(),
        "-ov".to_owned(),
        "-format".to_owned(),
        "UDZO".to_owned(),
        dmg_path.display().to_string(),
    ]
}

/// Stages `RSCode.app/Contents/{Info.plist,MacOS/rscode,Resources/rscode.icns,Resources/app/bin/rscode}`.
pub fn stage_app_bundle(
    workspace_root: &Path,
    out_dir: &Path,
    version: &Version,
    binary_src: Option<&Path>,
    is_real_binary: bool,
) -> Result<PathBuf> {
    let app_dir = out_dir.join("RSCode.app");
    let contents = app_dir.join("Contents");
    let macos_dir = contents.join("MacOS");
    let resources_dir = contents.join("Resources");
    let cli_bin_dir = resources_dir.join("app").join("bin");

    fs::create_dir_all(&macos_dir)?;
    fs::create_dir_all(&cli_bin_dir)?;

    fs::write(contents.join("Info.plist"), render_info_plist(version))
        .context("failed to write Info.plist")?;

    let bin_dest = macos_dir.join("rscode");
    if let Some(src) = binary_src {
        fs::copy(src, &bin_dest).with_context(|| {
            format!("failed to copy binary `{}` to `{}`", src.display(), bin_dest.display())
        })?;
    } else {
        fs::write(&bin_dest, "#!/bin/sh\necho 'rscode placeholder (--skip-build)'\n")?;
    }
    set_executable(&bin_dest)?;

    let shim_dest = cli_bin_dir.join("rscode");
    fs::write(&shim_dest, render_macos_cli_shim()).context("failed to write macOS CLI shim")?;
    set_executable(&shim_dest)?;

    let icns_src = workspace_root
        .join("crates")
        .join("rscode")
        .join("assets")
        .join("rscode.icns");
    let icns_dest = resources_dir.join("rscode.icns");
    if icns_src.is_file() {
        fs::copy(&icns_src, &icns_dest).context("failed to copy rscode.icns")?;
    } else {
        fs::write(&icns_dest, b"icns\0\0\0\x08")?;
    }

    fs::write(out_dir.join("MACOS-QUARANTINE-NOTE.txt"), MACOS_QUARANTINE_NOTE)?;

    if cfg!(target_os = "macos") && is_real_binary {
        run_codesign(&app_dir)?;
    }

    Ok(app_dir)
}

/// Invokes macOS `codesign --force --deep --pagesize=4096 -s -` on `app_bundle`.
pub fn run_codesign(app_bundle: &Path) -> Result<()> {
    let args = codesign_args(app_bundle);
    let status = Command::new("codesign")
        .args(&args)
        .status()
        .context("failed to invoke codesign")?;
    if !status.success() {
        bail!("codesign failed with status {status}");
    }
    Ok(())
}

/// Packages `app_bundle` into a compressed `.dmg` image via `hdiutil` (macOS only).
pub fn create_dmg(app_bundle: &Path, dmg_path: &Path) -> Result<()> {
    let dmg_stage = dmg_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(".dmg-stage");
    if dmg_stage.exists() {
        fs::remove_dir_all(&dmg_stage)?;
    }
    fs::create_dir_all(&dmg_stage)?;
    let staged_app = dmg_stage.join("RSCode.app");
    copy_dir_recursive(app_bundle, &staged_app)?;

    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink("/Applications", dmg_stage.join("Applications"));
    }

    let args = hdiutil_args(&dmg_stage, dmg_path);
    let status = Command::new("hdiutil")
        .args(&args)
        .status()
        .context("failed to invoke hdiutil")?;
    let _ = fs::remove_dir_all(&dmg_stage);
    if !status.success() {
        bail!("hdiutil failed with status {status}");
    }
    Ok(())
}

fn set_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(path)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms)?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}
