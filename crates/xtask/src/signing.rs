//! Detached Ed25519 signing and strict verification for release assets and manifests.
//!
//! Implements `M9` (`DRS-309`, `M9-AC5`, `ADR-0003`) using pure-Rust `ed25519-dalek` (`BSD-3-Clause`)
//! and `base64` (`MIT OR Apache-2.0`) with zero RNG/C-FFI dependencies.

use std::fs;
use std::io;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::SignedReleaseAsset;

const ASSET_DOMAIN: &[u8] = b"rscode-release-asset-v1\0";
const MANIFEST_DOMAIN: &[u8] = b"rscode-release-manifest-v1\0";

/// Errors emitted while decoding Ed25519 keys, signing, or verifying release metadata.
#[derive(Debug, Error)]
pub enum SigningError {
    /// Provided key string was neither valid 64-char hex nor valid base64.
    #[error("invalid Ed25519 key encoding: {reason}")]
    InvalidKeyEncoding {
        /// Human-readable cause.
        reason: &'static str,
    },
    /// Decoded key material did not have the required 32-byte length.
    #[error("invalid Ed25519 key length: expected {expected} bytes, got {actual}")]
    InvalidKeyLength {
        /// Required byte length (`32`).
        expected: usize,
        /// Observed byte length.
        actual: usize,
    },
    /// Public key bytes failed curve point validation.
    #[error("invalid Ed25519 verifying key: {0}")]
    InvalidVerifyingKey(String),
    /// Base64 signature could not be decoded.
    #[error("invalid base64 signature for `{subject}`: {reason}")]
    InvalidSignatureEncoding {
        /// Asset or manifest identifier.
        subject: String,
        /// Decode error description.
        reason: String,
    },
    /// Decoded signature did not have the required 64-byte length.
    #[error("invalid Ed25519 signature length for `{subject}`: expected 64 bytes, got {actual}")]
    InvalidSignatureLength {
        /// Asset or manifest identifier.
        subject: String,
        /// Observed byte length.
        actual: usize,
    },
    /// Signature field was absent when verification required one.
    #[error("missing Ed25519 signature for `{subject}`")]
    MissingSignature {
        /// Asset or manifest identifier.
        subject: String,
    },
    /// Strict Ed25519 signature check failed (tampered payload or forged signature).
    #[error("Ed25519 signature verification failed for `{subject}`")]
    VerificationFailed {
        /// Asset or manifest identifier.
        subject: String,
    },
    /// Filesystem I/O error reading or writing a manifest file.
    #[error("manifest I/O failed for `{path}`: {source}")]
    Io {
        /// File path being accessed.
        path: String,
        /// Underlying I/O error.
        source: io::Error,
    },
    /// JSON serialization or deserialization error.
    #[error("manifest JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Signed release manifest written to `release-manifest.json` (`M9-AC5`, `DRS-309`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseManifest {
    /// Semantic version matching the root `VERSION` file.
    pub version: String,
    /// Release artifacts included in this release.
    pub assets: Vec<SignedReleaseAsset>,
    /// Detached base64-encoded Ed25519 signature covering the canonical manifest payload.
    pub manifest_signature_b64: Option<String>,
}

impl ReleaseManifest {
    /// Creates an unsigned manifest for the given release version and asset list.
    #[must_use]
    pub fn unsigned(version: impl Into<String>, assets: Vec<SignedReleaseAsset>) -> Self {
        Self {
            version: version.into(),
            assets,
            manifest_signature_b64: None,
        }
    }
}

/// Derives the 32-byte Ed25519 verifying (public) key corresponding to `seed`.
#[must_use]
pub fn verifying_key_from_seed(seed: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(seed).verifying_key().to_bytes()
}

/// Decodes a 32-byte Ed25519 seed or public key from either 64-character hex or standard base64.
pub fn decode_key_32(raw: &str) -> Result<[u8; 32], SigningError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(SigningError::InvalidKeyEncoding {
            reason: "key string must not be empty",
        });
    }
    let bytes = if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        decode_hex(trimmed)?
    } else {
        BASE64_STANDARD
            .decode(trimmed)
            .map_err(|_| SigningError::InvalidKeyEncoding {
                reason: "expected 64 hex chars or standard base64 encoding 32 bytes",
            })?
    };
    let actual = bytes.len();
    bytes
        .try_into()
        .map_err(|_| SigningError::InvalidKeyLength {
            expected: 32,
            actual,
        })
}

/// Encodes raw bytes as lowercase hexadecimal.
#[must_use]
pub fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Signs arbitrary canonical bytes with a 32-byte Ed25519 seed, returning standard base64.
#[must_use]
pub fn sign_bytes(seed: &[u8; 32], payload: &[u8]) -> String {
    let signing_key = SigningKey::from_bytes(seed);
    let sig: Signature = signing_key.sign(payload);
    BASE64_STANDARD.encode(sig.to_bytes())
}

/// Verifies a standard-base64 detached Ed25519 signature using `verify_strict`.
pub fn verify_bytes(
    public_key: &[u8; 32],
    payload: &[u8],
    signature_b64: &str,
    subject: &str,
) -> Result<(), SigningError> {
    let verifying_key = VerifyingKey::from_bytes(public_key)
        .map_err(|err| SigningError::InvalidVerifyingKey(err.to_string()))?;
    let sig_bytes = BASE64_STANDARD
        .decode(signature_b64.trim())
        .map_err(|err| SigningError::InvalidSignatureEncoding {
            subject: subject.to_owned(),
            reason: err.to_string(),
        })?;
    let actual = sig_bytes.len();
    let arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| SigningError::InvalidSignatureLength {
            subject: subject.to_owned(),
            actual,
        })?;
    let signature = Signature::from_bytes(&arr);
    verifying_key
        .verify_strict(payload, &signature)
        .map_err(|_| SigningError::VerificationFailed {
            subject: subject.to_owned(),
        })
}

/// Builds the canonical domain-separated byte representation for a single release asset.
#[must_use]
pub fn canonical_asset_bytes(version: &str, asset: &SignedReleaseAsset) -> Vec<u8> {
    let tuple = (
        version.trim(),
        asset.filename.as_str(),
        asset.target_triple.as_str(),
        asset.format.as_str(),
        asset.size_bytes,
        asset.sha256_hex.to_ascii_lowercase(),
    );
    let mut out = Vec::from(ASSET_DOMAIN);
    out.extend_from_slice(&serde_json::to_vec(&tuple).expect("tuple serialization cannot fail"));
    out
}

/// Builds the canonical domain-separated byte representation for a [`ReleaseManifest`].
///
/// Assets are sorted deterministically by `(filename, target_triple, format)` so signing and
/// verification are invariant to artifact merge order across CI runners.
#[must_use]
pub fn canonical_manifest_bytes(manifest: &ReleaseManifest) -> Vec<u8> {
    let mut entries: Vec<_> = manifest
        .assets
        .iter()
        .map(|a| {
            (
                a.filename.as_str(),
                a.target_triple.as_str(),
                a.format.as_str(),
                a.size_bytes,
                a.sha256_hex.to_ascii_lowercase(),
                a.ed25519_signature_b64.as_deref(),
            )
        })
        .collect();
    entries.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)));

    let mut out = Vec::from(MANIFEST_DOMAIN);
    let payload = (manifest.version.trim(), entries);
    out.extend_from_slice(&serde_json::to_vec(&payload).expect("manifest tuple serialization cannot fail"));
    out
}

/// Signs a single [`SignedReleaseAsset`] record in place.
pub fn sign_asset(seed: &[u8; 32], version: &str, asset: &mut SignedReleaseAsset) {
    let payload = canonical_asset_bytes(version, asset);
    asset.ed25519_signature_b64 = Some(sign_bytes(seed, &payload));
}

/// Verifies a single [`SignedReleaseAsset`] record's detached Ed25519 signature.
pub fn verify_asset_signature(
    public_key: &[u8; 32],
    version: &str,
    asset: &SignedReleaseAsset,
) -> Result<(), SigningError> {
    let sig = asset
        .ed25519_signature_b64
        .as_deref()
        .ok_or_else(|| SigningError::MissingSignature {
            subject: asset.filename.clone(),
        })?;
    let payload = canonical_asset_bytes(version, asset);
    verify_bytes(public_key, &payload, sig, &asset.filename)
}

/// Signs every asset inside `manifest` and then signs the outer manifest envelope.
pub fn sign_release_manifest(seed: &[u8; 32], manifest: &mut ReleaseManifest) {
    let version = manifest.version.clone();
    for asset in &mut manifest.assets {
        sign_asset(seed, &version, asset);
    }
    let payload = canonical_manifest_bytes(manifest);
    manifest.manifest_signature_b64 = Some(sign_bytes(seed, &payload));
}

/// Verifies the outer manifest signature and every asset signature inside `manifest`.
pub fn verify_release_manifest(
    public_key: &[u8; 32],
    manifest: &ReleaseManifest,
) -> Result<(), SigningError> {
    let manifest_sig =
        manifest
            .manifest_signature_b64
            .as_deref()
            .ok_or_else(|| SigningError::MissingSignature {
                subject: "release-manifest".to_owned(),
            })?;
    for asset in &manifest.assets {
        verify_asset_signature(public_key, &manifest.version, asset)?;
    }
    let payload = canonical_manifest_bytes(manifest);
    verify_bytes(public_key, &payload, manifest_sig, "release-manifest")
}

/// Reads a JSON [`ReleaseManifest`], signs it with `seed`, and writes it to `output_path`.
pub fn sign_manifest_file(
    seed: &[u8; 32],
    input_path: &Path,
    output_path: &Path,
) -> Result<ReleaseManifest, SigningError> {
    let raw = fs::read_to_string(input_path).map_err(|source| SigningError::Io {
        path: input_path.display().to_string(),
        source,
    })?;
    let mut manifest: ReleaseManifest = serde_json::from_str(&raw)?;
    sign_release_manifest(seed, &mut manifest);
    let encoded = serde_json::to_string_pretty(&manifest)?;
    fs::write(output_path, format!("{encoded}\n")).map_err(|source| SigningError::Io {
        path: output_path.display().to_string(),
        source,
    })?;
    Ok(manifest)
}

/// Reads and strictly verifies a signed JSON [`ReleaseManifest`] file.
pub fn verify_manifest_file(
    public_key: &[u8; 32],
    manifest_path: &Path,
) -> Result<ReleaseManifest, SigningError> {
    let raw = fs::read_to_string(manifest_path).map_err(|source| SigningError::Io {
        path: manifest_path.display().to_string(),
        source,
    })?;
    let manifest: ReleaseManifest = serde_json::from_str(&raw)?;
    verify_release_manifest(public_key, &manifest)?;
    Ok(manifest)
}

fn decode_hex(hex: &str) -> Result<Vec<u8>, SigningError> {
    if !hex.len().is_multiple_of(2) {
        return Err(SigningError::InvalidKeyEncoding {
            reason: "hex string must have even length",
        });
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for &[hi_b, lo_b] in bytes.as_chunks::<2>().0 {
        let hi = hex_nibble(hi_b)?;
        let lo = hex_nibble(lo_b)?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, SigningError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(SigningError::InvalidKeyEncoding {
            reason: "non-hex character in key",
        }),
    }
}
