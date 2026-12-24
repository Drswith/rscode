//! Pure-Rust ELF64 static-linking verifier for headless `rscode-server` (`musl`) binaries.
//!
//! Enforces `ADR-0003` and `M9-AC5`: `rscode-server` must be 100% statically linked
//! (zero `PT_INTERP` dynamic linker, zero `DT_NEEDED` shared library entries) and stay
//! within the `6 MB` (`6 * 1024 * 1024` bytes) size ceiling.

use std::fs;
use std::path::Path;

use thiserror::Error;

/// Hard maximum size (6 MiB) for a `rscode-server` static `musl` binary or release tarball.
pub const REMOTE_SERVER_MAX_BYTES: u64 = 6 * 1024 * 1024;

const ELF_MAGIC: &[u8; 4] = b"\x7fELF";
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const ELFDATA2MSB: u8 = 2;

const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;

const DT_NULL: u64 = 0;
const DT_NEEDED: u64 = 1;

/// Errors emitted when verifying a static `musl` `rscode-server` ELF64 binary or size ceiling.
#[derive(Debug, Error)]
pub enum StaticElfError {
    /// Failed to read the binary or archive from disk.
    #[error("failed to read `{path}`: {source}")]
    Io {
        /// File path being checked.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Input bytes were not a valid ELF64 binary.
    #[error("invalid ELF64 binary: {0}")]
    InvalidElf(&'static str),
    /// Binary contained a `PT_INTERP` program header (dynamic loader).
    #[error("ELF64 binary is not static: found PT_INTERP `{interpreter}`")]
    HasInterpreter {
        /// Dynamic interpreter path recorded in `PT_INTERP`.
        interpreter: String,
    },
    /// Binary contained one or more `DT_NEEDED` entries inside `PT_DYNAMIC`.
    #[error("ELF64 binary is not static: found {count} DT_NEEDED shared library entr(ies)")]
    HasDynamicNeeded {
        /// Count of `DT_NEEDED` entries discovered.
        count: usize,
    },
    /// Artifact exceeded the `6 MB` static remote-server ceiling.
    #[error(
        "remote server artifact is {actual_bytes} bytes, exceeding hard ceiling of {max_bytes} bytes (6 MB)"
    )]
    ExceedsSizeCeiling {
        /// Observed size in bytes.
        actual_bytes: u64,
        /// Allowed maximum in bytes.
        max_bytes: u64,
    },
}

/// Checks that `path` does not exceed `max_bytes` (typically [`REMOTE_SERVER_MAX_BYTES`]).
pub fn check_size_ceiling(path: &Path, max_bytes: u64) -> Result<u64, StaticElfError> {
    let meta = fs::metadata(path).map_err(|source| StaticElfError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let actual_bytes = meta.len();
    if actual_bytes > max_bytes {
        return Err(StaticElfError::ExceedsSizeCeiling {
            actual_bytes,
            max_bytes,
        });
    }
    Ok(actual_bytes)
}

/// Reads `path`, enforces [`REMOTE_SERVER_MAX_BYTES`], and verifies static ELF64 linking.
pub fn check_linux_static_musl_elf(path: &Path) -> Result<u64, StaticElfError> {
    let size = check_size_ceiling(path, REMOTE_SERVER_MAX_BYTES)?;
    let bytes = fs::read(path).map_err(|source| StaticElfError::Io {
        path: path.display().to_string(),
        source,
    })?;
    verify_linux_static_musl_elf(&bytes)?;
    Ok(size)
}

/// Verifies that raw ELF64 bytes are strictly statically linked:
/// rejects any `PT_INTERP` (`3`) program header and any `DT_NEEDED` (`1`) entry in `PT_DYNAMIC` (`2`).
pub fn verify_linux_static_musl_elf(bytes: &[u8]) -> Result<(), StaticElfError> {
    if bytes.len() < 64 || &bytes[0..4] != ELF_MAGIC {
        return Err(StaticElfError::InvalidElf("missing ELF magic header"));
    }
    if bytes[4] != ELFCLASS64 {
        return Err(StaticElfError::InvalidElf("expected ELFCLASS64 binary"));
    }
    let endian = match bytes[5] {
        ELFDATA2LSB => Endian::Little,
        ELFDATA2MSB => Endian::Big,
        _ => return Err(StaticElfError::InvalidElf("unsupported ELF endianness")),
    };

    let e_phoff = endian.u64(bytes, 32)? as usize;
    let e_phentsize = endian.u16(bytes, 54)? as usize;
    let e_phnum = endian.u16(bytes, 56)? as usize;

    if e_phnum > 0 && e_phentsize < 56 {
        return Err(StaticElfError::InvalidElf(
            "ELF64 e_phentsize smaller than 56 bytes",
        ));
    }

    let mut needed_count = 0_usize;
    for idx in 0..e_phnum {
        let base = e_phoff
            .checked_add(idx.saturating_mul(e_phentsize))
            .ok_or(StaticElfError::InvalidElf("program header offset overflow"))?;
        let p_type = endian.u32(bytes, base)?;
        let p_offset = endian.u64(bytes, base + 8)? as usize;
        let p_filesz = endian.u64(bytes, base + 32)? as usize;

        match p_type {
            PT_INTERP => {
                let end = p_offset
                    .checked_add(p_filesz)
                    .ok_or(StaticElfError::InvalidElf("PT_INTERP range overflow"))?;
                let raw = bytes
                    .get(p_offset..end)
                    .ok_or(StaticElfError::InvalidElf("truncated PT_INTERP segment"))?;
                let nul_trimmed = raw.split(|&b| b == 0).next().unwrap_or(raw);
                let interpreter = String::from_utf8_lossy(nul_trimmed).into_owned();
                return Err(StaticElfError::HasInterpreter { interpreter });
            }
            PT_DYNAMIC => {
                let end = p_offset
                    .checked_add(p_filesz)
                    .ok_or(StaticElfError::InvalidElf("PT_DYNAMIC range overflow"))?;
                let dyn_bytes = bytes
                    .get(p_offset..end)
                    .ok_or(StaticElfError::InvalidElf("truncated PT_DYNAMIC segment"))?;
                if dyn_bytes.len() < 16 {
                    return Err(StaticElfError::InvalidElf("PT_DYNAMIC segment too small"));
                }
                let mut cur = 0_usize;
                while cur + 16 <= dyn_bytes.len() {
                    let d_tag = endian.u64(dyn_bytes, cur)?;
                    if d_tag == DT_NULL {
                        break;
                    }
                    if d_tag == DT_NEEDED {
                        needed_count += 1;
                    }
                    cur += 16;
                }
            }
            _ => {}
        }
    }

    if needed_count > 0 {
        return Err(StaticElfError::HasDynamicNeeded {
            count: needed_count,
        });
    }

    Ok(())
}

#[derive(Clone, Copy)]
enum Endian {
    Little,
    Big,
}

impl Endian {
    fn u16(self, bytes: &[u8], off: usize) -> Result<u16, StaticElfError> {
        let slice = bytes
            .get(off..off + 2)
            .ok_or(StaticElfError::InvalidElf("truncated u16"))?;
        let arr = [slice[0], slice[1]];
        Ok(match self {
            Self::Little => u16::from_le_bytes(arr),
            Self::Big => u16::from_be_bytes(arr),
        })
    }

    fn u32(self, bytes: &[u8], off: usize) -> Result<u32, StaticElfError> {
        let slice = bytes
            .get(off..off + 4)
            .ok_or(StaticElfError::InvalidElf("truncated u32"))?;
        let arr = [slice[0], slice[1], slice[2], slice[3]];
        Ok(match self {
            Self::Little => u32::from_le_bytes(arr),
            Self::Big => u32::from_be_bytes(arr),
        })
    }

    fn u64(self, bytes: &[u8], off: usize) -> Result<u64, StaticElfError> {
        let slice = bytes
            .get(off..off + 8)
            .ok_or(StaticElfError::InvalidElf("truncated u64"))?;
        let arr = [
            slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
        ];
        Ok(match self {
            Self::Little => u64::from_le_bytes(arr),
            Self::Big => u64::from_be_bytes(arr),
        })
    }
}
