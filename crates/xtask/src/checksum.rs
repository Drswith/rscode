//! Pure-Rust SHA-256 digest calculation and `SHA256SUMS` formatting/verification.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::model::{DistFormat, SignedReleaseAsset};

/// Errors emitted when verifying `SHA256SUMS` manifests.
#[derive(Debug, Error)]
pub enum ChecksumError {
    /// I/O error reading an artifact or checksum file.
    #[error("failed to read `{path}`: {source}")]
    Io {
        /// File path being accessed.
        path: String,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// Malformed line inside `SHA256SUMS`.
    #[error("malformed SHA256SUMS line {line_number}: `{line}`")]
    MalformedLine {
        /// 1-based line number.
        line_number: usize,
        /// Raw line contents.
        line: String,
    },
    /// Observed digest differed from the expected value.
    #[error("SHA-256 mismatch for `{filename}`: expected {expected}, got {actual}")]
    Mismatch {
        /// Artifact filename.
        filename: String,
        /// Expected hex digest.
        expected: String,
        /// Observed hex digest.
        actual: String,
    },
}

/// Computes the lowercase hex SHA-256 digest of an in-memory byte slice.
#[must_use]
pub fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    encode_hex_lower(&hasher.finalize())
}

/// Computes the lowercase hex SHA-256 digest and exact byte length of a file on disk.
pub fn sha256_file(path: &Path) -> Result<(u64, String), ChecksumError> {
    let mut file = File::open(path).map_err(|source| ChecksumError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut buf = [0_u8; 16 * 1024];
    let mut total = 0_u64;
    loop {
        let read = file.read(&mut buf).map_err(|source| ChecksumError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
        total += read as u64;
    }
    Ok((total, encode_hex_lower(&hasher.finalize())))
}

/// Builds a [`SignedReleaseAsset`] record by hashing `path`.
pub fn build_release_asset(
    path: &Path,
    filename: impl Into<String>,
    target_triple: impl Into<String>,
    format: DistFormat,
) -> Result<SignedReleaseAsset, ChecksumError> {
    let (size_bytes, sha256_hex) = sha256_file(path)?;
    Ok(SignedReleaseAsset {
        filename: filename.into(),
        target_triple: target_triple.into(),
        format,
        size_bytes,
        sha256_hex,
        ed25519_signature_b64: None,
    })
}

/// Formats a list of [`SignedReleaseAsset`] values into standard GNU `SHA256SUMS` syntax.
#[must_use]
pub fn format_sha256sums(assets: &[SignedReleaseAsset]) -> String {
    let mut out = String::new();
    for asset in assets {
        let _ = writeln!(out, "{}  {}", asset.sha256_hex, asset.filename);
    }
    out
}

/// Verifies every entry in `sha256sums_text` against files located inside `base_dir`.
pub fn verify_sha256sums(base_dir: &Path, sha256sums_text: &str) -> Result<usize, ChecksumError> {
    let mut verified = 0_usize;
    for (idx, raw_line) in sha256sums_text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((expected, filename)) = line.split_once("  ") else {
            return Err(ChecksumError::MalformedLine {
                line_number: idx + 1,
                line: raw_line.to_owned(),
            });
        };
        if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ChecksumError::MalformedLine {
                line_number: idx + 1,
                line: raw_line.to_owned(),
            });
        }
        let target = base_dir.join(filename);
        let (_, actual) = sha256_file(&target)?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(ChecksumError::Mismatch {
                filename: filename.to_owned(),
                expected: expected.to_ascii_lowercase(),
                actual,
            });
        }
        verified += 1;
    }
    Ok(verified)
}

fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}
