//! Deterministic Homebrew Cask, Scoop, and WinGet manifest generators and validators (`M9-AC5`).

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::model::{APP_DISPLAY_NAME, DistFormat, Version, WIX_UPGRADE_CODE, parse_version};
use crate::signing::ReleaseManifest;

const RELEASE_BASE_URL: &str = "https://github.com/Drswith/rscode/releases/download";
const HOMEPAGE_URL: &str = "https://github.com/Drswith/rscode";

/// SHA-256 digests extracted from a release manifest for package-manager emission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PkgHashes {
    /// macOS `aarch64-apple-darwin` `.dmg` SHA-256 (lowercase hex).
    pub mac_arm64_sha256: String,
    /// macOS `x86_64-apple-darwin` `.dmg` SHA-256 (lowercase hex).
    pub mac_x64_sha256: String,
    /// Windows `x86_64-pc-windows-msvc` portable `.zip` SHA-256 (lowercase hex).
    pub win_x64_zip_sha256: String,
    /// Windows `aarch64-pc-windows-msvc` portable `.zip` SHA-256 (lowercase hex).
    pub win_arm64_zip_sha256: String,
    /// Windows `x86_64-pc-windows-msvc` WiX `.msi` SHA-256 (lowercase hex).
    pub win_x64_msi_sha256: String,
    /// Windows `aarch64-pc-windows-msvc` WiX `.msi` SHA-256 (lowercase hex).
    pub win_arm64_msi_sha256: String,
}

impl PkgHashes {
    /// Extracts all required target hashes from a combined [`ReleaseManifest`].
    pub fn from_manifest(manifest: &ReleaseManifest) -> Result<Self> {
        let find = |target: &str, format: DistFormat| -> Result<String> {
            manifest
                .assets
                .iter()
                .find(|a| a.target_triple == target && a.format == format)
                .map(|a| a.sha256_hex.to_ascii_lowercase())
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "release manifest missing required asset for ({target}, {format})"
                    )
                })
        };

        Ok(Self {
            mac_arm64_sha256: find("aarch64-apple-darwin", DistFormat::MacDmg)?,
            mac_x64_sha256: find("x86_64-apple-darwin", DistFormat::MacDmg)?,
            win_x64_zip_sha256: find("x86_64-pc-windows-msvc", DistFormat::WinPortableZip)?,
            win_arm64_zip_sha256: find("aarch64-pc-windows-msvc", DistFormat::WinPortableZip)?,
            win_x64_msi_sha256: find("x86_64-pc-windows-msvc", DistFormat::WinMsi)?,
            win_arm64_msi_sha256: find("aarch64-pc-windows-msvc", DistFormat::WinMsi)?,
        })
    }
}

/// Collection of the three WinGet 1.6.0 YAML manifest files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WingetManifests {
    /// `Drswith.RSCode.yaml`
    pub version_yaml: String,
    /// `Drswith.RSCode.installer.yaml`
    pub installer_yaml: String,
    /// `Drswith.RSCode.locale.en-US.yaml`
    pub locale_yaml: String,
}

/// Complete set of generated package-manager manifests for a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedPkgManifests {
    /// `Casks/rscode.rb`
    pub homebrew_cask: String,
    /// `bucket/rscode.json`
    pub scoop_json: String,
    /// `winget/Drswith.RSCode*.yaml`
    pub winget: WingetManifests,
}

/// Generates a deterministic Homebrew Tap Cask (`Casks/rscode.rb`).
#[must_use]
pub fn render_homebrew_cask(version: &Version, hashes: &PkgHashes) -> String {
    let arm_dmg = DistFormat::MacDmg.artifact_filename(version, "aarch64-apple-darwin");
    let x64_dmg = DistFormat::MacDmg.artifact_filename(version, "x86_64-apple-darwin");
    format!(
        r##"cask "rscode" do
  version "{version}"

  on_arm do
    sha256 "{arm_sha}"
    url "{RELEASE_BASE_URL}/v{version}/{arm_dmg}"
  end
  on_intel do
    sha256 "{x64_sha}"
    url "{RELEASE_BASE_URL}/v{version}/{x64_dmg}"
  end

  name "{APP_DISPLAY_NAME}"
  desc "Lightweight pure-CPU software-rendered code editor"
  homepage "{HOMEPAGE_URL}"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :ventura"

  app "RSCode.app"
  binary "#{{appdir}}/RSCode.app/Contents/Resources/app/bin/rscode"

  zap trash: [
    "~/Library/Application Support/io.github.drswith.rscode",
    "~/Library/Caches/io.github.drswith.rscode",
    "~/Library/Preferences/io.github.drswith.rscode.plist",
  ]
end
"##,
        arm_sha = hashes.mac_arm64_sha256.to_ascii_lowercase(),
        x64_sha = hashes.mac_x64_sha256.to_ascii_lowercase(),
    )
}

/// Validates structural invariants of a generated Homebrew Cask file.
pub fn validate_homebrew_cask(cask: &str) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    for needle in [
        "cask \"rscode\" do",
        "version \"",
        "on_arm do",
        "on_intel do",
        "app \"RSCode.app\"",
        "binary \"#{appdir}/RSCode.app/Contents/Resources/app/bin/rscode\"",
    ] {
        if !cask.contains(needle) {
            errors.push(format!("Homebrew cask missing `{needle}`"));
        }
    }
    let sha_count = cask
        .lines()
        .filter_map(|line| line.trim().strip_prefix("sha256 \""))
        .filter_map(|rest| rest.strip_suffix('"'))
        .filter(|hex| is_sha256_hex(hex))
        .count();
    if sha_count < 2 {
        errors.push(format!(
            "Homebrew cask must contain valid 64-hex arm64 and intel sha256 entries (found {sha_count})"
        ));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Generates a deterministic Scoop bucket manifest (`bucket/rscode.json`).
#[must_use]
pub fn render_scoop_manifest(version: &Version, hashes: &PkgHashes) -> String {
    let x64_zip = DistFormat::WinPortableZip.artifact_filename(version, "x86_64-pc-windows-msvc");
    let arm_zip = DistFormat::WinPortableZip.artifact_filename(version, "aarch64-pc-windows-msvc");
    let doc = json!({
        "version": version.to_string(),
        "description": "Lightweight pure-CPU software-rendered code editor",
        "homepage": HOMEPAGE_URL,
        "license": "Apache-2.0",
        "architecture": {
            "64bit": {
                "url": format!("{RELEASE_BASE_URL}/v{version}/{x64_zip}"),
                "hash": hashes.win_x64_zip_sha256.to_ascii_lowercase(),
            },
            "arm64": {
                "url": format!("{RELEASE_BASE_URL}/v{version}/{arm_zip}"),
                "hash": hashes.win_arm64_zip_sha256.to_ascii_lowercase(),
            }
        },
        "bin": [
            ["bin\\rscode.cmd", "rscode"]
        ],
        "shortcuts": [
            ["rscode.exe", APP_DISPLAY_NAME]
        ],
        "checkver": "github",
        "autoupdate": {
            "architecture": {
                "64bit": {
                    "url": format!("{RELEASE_BASE_URL}/v$version/rscode-$version-x86_64-pc-windows-msvc-portable.zip")
                },
                "arm64": {
                    "url": format!("{RELEASE_BASE_URL}/v$version/rscode-$version-aarch64-pc-windows-msvc-portable.zip")
                }
            }
        }
    });
    let mut text = serde_json::to_string_pretty(&doc).expect("scoop JSON serialization cannot fail");
    text.push('\n');
    text
}

/// Validates structural invariants of a generated Scoop manifest JSON string.
pub fn validate_scoop_manifest(raw_json: &str) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let doc: Value = match serde_json::from_str(raw_json) {
        Ok(v) => v,
        Err(err) => return Err(vec![format!("invalid Scoop JSON: {err}")]),
    };

    if doc.get("version").and_then(Value::as_str).unwrap_or("").is_empty() {
        errors.push("Scoop manifest missing non-empty `version`".to_owned());
    }
    for arch in ["64bit", "arm64"] {
        let entry = doc.pointer(&format!("/architecture/{arch}"));
        let url_ok = entry
            .and_then(|e| e.get("url"))
            .and_then(Value::as_str)
            .is_some_and(|u| u.starts_with("https://"));
        let hash_ok = entry
            .and_then(|e| e.get("hash"))
            .and_then(Value::as_str)
            .is_some_and(is_sha256_hex);
        if !url_ok {
            errors.push(format!("Scoop manifest missing valid HTTPS url for `{arch}`"));
        }
        if !hash_ok {
            errors.push(format!("Scoop manifest missing valid SHA-256 hash for `{arch}`"));
        }
    }
    let has_bin = doc
        .get("bin")
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter().any(|item| {
                item.as_array().is_some_and(|pair| {
                    pair.first().and_then(Value::as_str) == Some("bin\\rscode.cmd")
                        && pair.get(1).and_then(Value::as_str) == Some("rscode")
                })
            })
        });
    if !has_bin {
        errors.push("Scoop manifest missing `bin` entry [\"bin\\\\rscode.cmd\", \"rscode\"]".to_owned());
    }
    let has_shortcuts = doc
        .get("shortcuts")
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    if !has_shortcuts {
        errors.push("Scoop manifest missing `shortcuts` entry".to_owned());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Generates the three WinGet 1.6.0 YAML manifests referencing the locked `WIX_UPGRADE_CODE`.
#[must_use]
pub fn render_winget_manifests(version: &Version, hashes: &PkgHashes) -> WingetManifests {
    let x64_msi = DistFormat::WinMsi.artifact_filename(version, "x86_64-pc-windows-msvc");
    let arm_msi = DistFormat::WinMsi.artifact_filename(version, "aarch64-pc-windows-msvc");
    let product_version = version.numeric_triple();
    let x64_sha = hashes.win_x64_msi_sha256.to_ascii_uppercase();
    let arm_sha = hashes.win_arm64_msi_sha256.to_ascii_uppercase();

    let version_yaml = format!(
        "PackageIdentifier: Drswith.RSCode\n\
PackageVersion: {version}\n\
DefaultLocale: en-US\n\
ManifestType: version\n\
ManifestVersion: 1.6.0\n"
    );

    let installer_yaml = format!(
        "PackageIdentifier: Drswith.RSCode\n\
PackageVersion: {version}\n\
InstallerType: wix\n\
Scope: machine\n\
UpgradeBehavior: install\n\
Installers:\n\
  - Architecture: x64\n\
    InstallerUrl: {RELEASE_BASE_URL}/v{version}/{x64_msi}\n\
    InstallerSha256: {x64_sha}\n\
    ProductCode: '{{{WIX_UPGRADE_CODE}}}'\n\
    AppsAndFeaturesEntries:\n\
      - DisplayName: {APP_DISPLAY_NAME}\n\
        DisplayVersion: {product_version}\n\
        ProductCode: '{{{WIX_UPGRADE_CODE}}}'\n\
        UpgradeCode: '{{{WIX_UPGRADE_CODE}}}'\n\
  - Architecture: arm64\n\
    InstallerUrl: {RELEASE_BASE_URL}/v{version}/{arm_msi}\n\
    InstallerSha256: {arm_sha}\n\
    ProductCode: '{{{WIX_UPGRADE_CODE}}}'\n\
    AppsAndFeaturesEntries:\n\
      - DisplayName: {APP_DISPLAY_NAME}\n\
        DisplayVersion: {product_version}\n\
        ProductCode: '{{{WIX_UPGRADE_CODE}}}'\n\
        UpgradeCode: '{{{WIX_UPGRADE_CODE}}}'\n\
ManifestType: installer\n\
ManifestVersion: 1.6.0\n"
    );

    let locale_yaml = format!(
        "PackageIdentifier: Drswith.RSCode\n\
PackageVersion: {version}\n\
PackageLocale: en-US\n\
Publisher: Drswith\n\
PublisherUrl: https://github.com/Drswith\n\
PackageName: {APP_DISPLAY_NAME}\n\
PackageUrl: {HOMEPAGE_URL}\n\
License: Apache-2.0\n\
LicenseUrl: {HOMEPAGE_URL}/blob/main/LICENSE\n\
ShortDescription: Lightweight pure-CPU software-rendered code editor\n\
ManifestType: defaultLocale\n\
ManifestVersion: 1.6.0\n"
    );

    WingetManifests {
        version_yaml,
        installer_yaml,
        locale_yaml,
    }
}

/// Validates structural invariants of all three generated WinGet YAML manifests.
pub fn validate_winget_manifests(winget: &WingetManifests) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    for (name, content, expected_type) in [
        ("Drswith.RSCode.yaml", winget.version_yaml.as_str(), "ManifestType: version"),
        (
            "Drswith.RSCode.installer.yaml",
            winget.installer_yaml.as_str(),
            "ManifestType: installer",
        ),
        (
            "Drswith.RSCode.locale.en-US.yaml",
            winget.locale_yaml.as_str(),
            "ManifestType: defaultLocale",
        ),
    ] {
        for needle in [
            "PackageIdentifier: Drswith.RSCode",
            "PackageVersion:",
            expected_type,
            "ManifestVersion: 1.6.0",
        ] {
            if !content.contains(needle) {
                errors.push(format!("{name} missing `{needle}`"));
            }
        }
    }

    let upgrade_line = format!("UpgradeCode: '{{{WIX_UPGRADE_CODE}}}'");
    if !winget.installer_yaml.contains(&upgrade_line) {
        errors.push(format!(
            "Drswith.RSCode.installer.yaml missing locked `{upgrade_line}`"
        ));
    }
    let sha_count = winget
        .installer_yaml
        .lines()
        .filter_map(|l| l.trim().strip_prefix("InstallerSha256: "))
        .filter(|hex| is_sha256_hex(hex))
        .count();
    if sha_count < 2 {
        errors.push(format!(
            "Drswith.RSCode.installer.yaml must contain valid x64 and arm64 InstallerSha256 entries (found {sha_count})"
        ));
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Generates and validates all package-manager manifests from a [`ReleaseManifest`].
pub fn generate_all_pkg_manifests(manifest: &ReleaseManifest) -> Result<GeneratedPkgManifests> {
    let version = parse_version(&manifest.version)?;
    let hashes = PkgHashes::from_manifest(manifest)?;
    let generated = GeneratedPkgManifests {
        homebrew_cask: render_homebrew_cask(&version, &hashes),
        scoop_json: render_scoop_manifest(&version, &hashes),
        winget: render_winget_manifests(&version, &hashes),
    };

    if let Err(errs) = validate_homebrew_cask(&generated.homebrew_cask) {
        bail!("invalid Homebrew cask: {}", errs.join("; "));
    }
    if let Err(errs) = validate_scoop_manifest(&generated.scoop_json) {
        bail!("invalid Scoop manifest: {}", errs.join("; "));
    }
    if let Err(errs) = validate_winget_manifests(&generated.winget) {
        bail!("invalid WinGet manifests: {}", errs.join("; "));
    }
    Ok(generated)
}

/// Generates, validates, and writes all package-manager manifests under `out_dir`.
pub fn write_pkg_manifests(manifest: &ReleaseManifest, out_dir: &Path) -> Result<GeneratedPkgManifests> {
    let generated = generate_all_pkg_manifests(manifest)?;
    let casks_dir = out_dir.join("Casks");
    let bucket_dir = out_dir.join("bucket");
    let winget_dir = out_dir.join("winget");
    fs::create_dir_all(&casks_dir)?;
    fs::create_dir_all(&bucket_dir)?;
    fs::create_dir_all(&winget_dir)?;

    fs::write(casks_dir.join("rscode.rb"), &generated.homebrew_cask)
        .context("failed to write Casks/rscode.rb")?;
    fs::write(bucket_dir.join("rscode.json"), &generated.scoop_json)
        .context("failed to write bucket/rscode.json")?;
    fs::write(winget_dir.join("Drswith.RSCode.yaml"), &generated.winget.version_yaml)
        .context("failed to write Drswith.RSCode.yaml")?;
    fs::write(
        winget_dir.join("Drswith.RSCode.installer.yaml"),
        &generated.winget.installer_yaml,
    )
    .context("failed to write Drswith.RSCode.installer.yaml")?;
    fs::write(
        winget_dir.join("Drswith.RSCode.locale.en-US.yaml"),
        &generated.winget.locale_yaml,
    )
    .context("failed to write Drswith.RSCode.locale.en-US.yaml")?;

    Ok(generated)
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
