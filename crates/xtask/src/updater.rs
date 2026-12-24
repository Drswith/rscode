//! Verified update checker and atomic same-partition binary replacement (`M9-AC5`, `ADR-0003`).
//!
//! Strictly enforces:
//! 1. SemVer upgrade check (`candidate_version > current_version`, blocking downgrade/replay).
//! 2. Exact byte length and SHA-256 verification before writing anything to disk.
//! 3. Strict detached Ed25519 signature verification against the pinned verifying key.
//! 4. Same-directory tempfile write + `0o755` (Unix) + `sync_all()` + atomic `rename()` (`mv -f`),
//!    never overwriting a running macOS Mach-O inode in place (prevents AMFI `SIGKILL` / `exit 137`).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::checksum::sha256_bytes;
use crate::model::{ModelError, SignedReleaseAsset, parse_version};
use crate::signing::{
    ReleaseManifest, SigningError, verify_asset_signature, verify_release_manifest,
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Errors emitted during update verification or atomic binary replacement.
#[derive(Debug, Error)]
pub enum UpdateError {
    /// Current installed version string was invalid SemVer.
    #[error("invalid current version: {0}")]
    InvalidCurrentVersion(ModelError),
    /// Candidate release version string was invalid SemVer.
    #[error("invalid candidate version: {0}")]
    InvalidCandidateVersion(ModelError),
    /// Candidate version was equal to or older than the current version.
    #[error("rejected downgrade or replay update: candidate `{candidate}` <= current `{current}`")]
    DowngradeOrReplay {
        /// Installed version.
        current: String,
        /// Proposed update version.
        candidate: String,
    },
    /// Payload size did not match signed asset metadata.
    #[error("size mismatch for `{filename}`: expected {expected} bytes, got {actual}")]
    SizeMismatch {
        /// Asset filename.
        filename: String,
        /// Expected byte length.
        expected: u64,
        /// Actual byte length.
        actual: u64,
    },
    /// Payload SHA-256 digest did not match signed asset metadata.
    #[error("SHA-256 mismatch for `{filename}`: expected {expected}, got {actual}")]
    Sha256Mismatch {
        /// Asset filename.
        filename: String,
        /// Expected lowercase hex digest.
        expected: String,
        /// Observed lowercase hex digest.
        actual: String,
    },
    /// Ed25519 signature verification failed.
    #[error(transparent)]
    Signature(#[from] SigningError),
    /// Requested asset filename was absent from the signed manifest.
    #[error("asset `{0}` not found in release manifest")]
    AssetNotFound(String),
    /// Target binary path lacked a parent directory required for same-partition staging.
    #[error("target binary path `{0}` has no parent directory")]
    MissingParentDir(String),
    /// Filesystem I/O failure while staging or renaming the updated binary.
    #[error("update I/O failed for `{path}`: {source}")]
    Io {
        /// File path involved.
        path: String,
        /// Underlying I/O error.
        source: io::Error,
    },
}

/// Verifies SemVer upgrade monotonicity, payload size, SHA-256 digest, and Ed25519 signature.
pub fn verify_update_payload(
    current_version: &str,
    candidate_version: &str,
    asset: &SignedReleaseAsset,
    payload: &[u8],
    public_key: &[u8; 32],
) -> Result<(), UpdateError> {
    let current = parse_version(current_version).map_err(UpdateError::InvalidCurrentVersion)?;
    let candidate =
        parse_version(candidate_version).map_err(UpdateError::InvalidCandidateVersion)?;
    if candidate <= current {
        return Err(UpdateError::DowngradeOrReplay {
            current: current.to_string(),
            candidate: candidate.to_string(),
        });
    }

    verify_asset_signature(public_key, candidate_version, asset)?;

    let actual_size = payload.len() as u64;
    if actual_size != asset.size_bytes {
        return Err(UpdateError::SizeMismatch {
            filename: asset.filename.clone(),
            expected: asset.size_bytes,
            actual: actual_size,
        });
    }

    let actual_sha = sha256_bytes(payload);
    if !actual_sha.eq_ignore_ascii_case(&asset.sha256_hex) {
        return Err(UpdateError::Sha256Mismatch {
            filename: asset.filename.clone(),
            expected: asset.sha256_hex.to_ascii_lowercase(),
            actual: actual_sha,
        });
    }

    Ok(())
}

/// Verifies an update payload and atomically swaps `target_path` via a same-directory tempfile
/// and `std::fs::rename` (`mv -f` semantics, never mutating the existing inode in place).
pub fn apply_verified_binary_update(
    target_path: &Path,
    current_version: &str,
    candidate_version: &str,
    asset: &SignedReleaseAsset,
    payload: &[u8],
    public_key: &[u8; 32],
) -> Result<(), UpdateError> {
    verify_update_payload(current_version, candidate_version, asset, payload, public_key)?;
    atomic_replace_binary(target_path, payload)
}

/// Verifies a full signed [`ReleaseManifest`] plus the selected asset payload, then atomically
/// replaces `target_path`.
pub fn apply_verified_manifest_update(
    target_path: &Path,
    current_version: &str,
    manifest: &ReleaseManifest,
    asset_filename: &str,
    payload: &[u8],
    public_key: &[u8; 32],
) -> Result<(), UpdateError> {
    verify_release_manifest(public_key, manifest)?;
    let asset = manifest
        .assets
        .iter()
        .find(|a| a.filename == asset_filename)
        .ok_or_else(|| UpdateError::AssetNotFound(asset_filename.to_owned()))?;
    apply_verified_binary_update(
        target_path,
        current_version,
        &manifest.version,
        asset,
        payload,
        public_key,
    )
}

fn atomic_replace_binary(target_path: &Path, payload: &[u8]) -> Result<(), UpdateError> {
    let parent = match target_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        Some(_) => Path::new("."),
        None => return Err(UpdateError::MissingParentDir(target_path.display().to_string())),
    };
    let file_name = target_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("rscode");

    let (temp_path, mut temp_file) = create_unique_temp(parent, file_name)?;

    let write_res = (|| -> Result<(), UpdateError> {
        temp_file.write_all(payload).map_err(|source| UpdateError::Io {
            path: temp_path.display().to_string(),
            source,
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = fs::Permissions::from_mode(0o755);
            temp_file.set_permissions(perms).map_err(|source| UpdateError::Io {
                path: temp_path.display().to_string(),
                source,
            })?;
        }
        temp_file.sync_all().map_err(|source| UpdateError::Io {
            path: temp_path.display().to_string(),
            source,
        })?;
        Ok(())
    })();

    drop(temp_file);

    if let Err(err) = write_res {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }

    if let Err(source) = fs::rename(&temp_path, target_path) {
        let _ = fs::remove_file(&temp_path);
        return Err(UpdateError::Io {
            path: target_path.display().to_string(),
            source,
        });
    }

    #[cfg(unix)]
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }

    Ok(())
}

fn create_unique_temp(parent: &Path, stem: &str) -> Result<(PathBuf, File), UpdateError> {
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    for _ in 0..64 {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{stem}.update-{pid}-{nanos}-{seq}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(UpdateError::Io {
                    path: candidate.display().to_string(),
                    source,
                });
            }
        }
    }
    Err(UpdateError::Io {
        path: parent.display().to_string(),
        source: io::Error::new(
            io::ErrorKind::AlreadyExists,
            "failed to allocate unique tempfile inside target directory",
        ),
    })
}
