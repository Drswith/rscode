//! Pure-Rust ELF `GLIBC_*` symbol version-floor and dynamic interpreter checker.
//!
//! Enforces `ADR-0003`: desktop Linux binaries must dynamically link glibc `<= 2.28`
//! (never static `musl`, because `cpui`/`winit` load Wayland/X11/Fontconfig via `dlopen`).

use std::fs;
use std::path::Path;

use thiserror::Error;

const ELF_MAGIC: &[u8; 4] = b"\x7fELF";
const ELFCLASS32: u8 = 1;
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const ELFDATA2MSB: u8 = 2;

const PT_INTERP: u32 = 3;
const SHT_GNU_VERNEED: u32 = 0x6fff_fffe;

/// Errors returned when inspecting an ELF binary against the `GLIBC` baseline.
#[derive(Debug, Error)]
pub enum GlibcError {
    /// Failed to read the ELF file from disk.
    #[error("failed to read ELF binary `{path}`: {source}")]
    Io {
        /// Path that failed to load.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Input bytes were not a valid ELF32/ELF64 image.
    #[error("invalid ELF binary: {0}")]
    InvalidElf(&'static str),
    /// Desktop binary lacked a dynamic linker (`PT_INTERP`), indicating static linking (e.g. musl).
    #[error("desktop Linux binary is statically linked (missing PT_INTERP); static musl is forbidden for GUI builds")]
    StaticLinked,
    /// Desktop binary linked against a `musl` dynamic loader.
    #[error("desktop Linux binary uses musl interpreter `{interpreter}`; glibc <= {}.{} is required", .max_allowed.0, .max_allowed.1)]
    MuslInterpreter {
        /// Observed dynamic loader path.
        interpreter: String,
        /// Maximum allowed `(major, minor)` glibc version.
        max_allowed: (u32, u32),
    },
    /// One or more required `GLIBC_*` symbol versions exceeded the allowed floor.
    #[error("binary requires GLIBC_{}.{}, exceeding allowed floor GLIBC_{}.{} (found: {found})", .actual.0, .actual.1, .max_allowed.0, .max_allowed.1)]
    FloorExceeded {
        /// Highest required `(major, minor)` glibc version discovered.
        actual: (u32, u32),
        /// Maximum allowed `(major, minor)` glibc version.
        max_allowed: (u32, u32),
        /// Comma-separated list of offending version tags.
        found: String,
    },
}

/// Summary of an ELF binary's dynamic loader and `GLIBC_*` symbol version requirements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlibcReport {
    /// Path of the `PT_INTERP` dynamic linker.
    pub interpreter: String,
    /// Highest `(major, minor)` glibc requirement observed, if any `GLIBC_*` entries exist.
    pub max_glibc: Option<(u32, u32)>,
    /// Sorted deduplicated list of all `GLIBC_*` requirement tags discovered.
    pub required_versions: Vec<String>,
}

/// Verifies an ELF file on disk against `(max_major, max_minor)` (typically `(2, 28)`).
pub fn check_glibc_floor(path: &Path, max_allowed: (u32, u32)) -> Result<GlibcReport, GlibcError> {
    let bytes = fs::read(path).map_err(|source| GlibcError::Io {
        path: path.display().to_string(),
        source,
    })?;
    verify_elf_bytes_glibc_floor(&bytes, max_allowed)
}

/// Verifies raw ELF32/ELF64 bytes against `(max_major, max_minor)` and rejects static/musl links.
pub fn verify_elf_bytes_glibc_floor(
    bytes: &[u8],
    max_allowed: (u32, u32),
) -> Result<GlibcReport, GlibcError> {
    if bytes.len() < 52 || &bytes[0..4] != ELF_MAGIC {
        return Err(GlibcError::InvalidElf("missing ELF magic header"));
    }
    let class = bytes[4];
    let endian = match bytes[5] {
        ELFDATA2LSB => Endian::Little,
        ELFDATA2MSB => Endian::Big,
        _ => return Err(GlibcError::InvalidElf("unsupported ELF endianness")),
    };

    let header = parse_elf_header(bytes, class, endian)?;
    let interpreter = find_interp(bytes, &header, endian)?.ok_or(GlibcError::StaticLinked)?;
    if interpreter.contains("musl") {
        return Err(GlibcError::MuslInterpreter {
            interpreter,
            max_allowed,
        });
    }

    let mut required_versions = collect_glibc_verneed(bytes, &header, endian)?;
    required_versions.sort();
    required_versions.dedup();

    let mut max_glibc: Option<(u32, u32)> = None;
    let mut offending = Vec::new();
    for tag in &required_versions {
        if let Some(ver) = parse_glibc_tag(tag) {
            max_glibc = Some(match max_glibc {
                Some(cur) if cur >= ver => cur,
                _ => ver,
            });
            if ver > max_allowed {
                offending.push(tag.clone());
            }
        }
    }

    if let Some(actual) = max_glibc
        && actual > max_allowed
    {
        return Err(GlibcError::FloorExceeded {
            actual,
            max_allowed,
            found: offending.join(", "),
        });
    }

    Ok(GlibcReport {
        interpreter,
        max_glibc,
        required_versions,
    })
}

/// Parses a `GLIBC_X.Y[.Z]` version tag into `(major, minor)`.
#[must_use]
pub fn parse_glibc_tag(tag: &str) -> Option<(u32, u32)> {
    let rest = tag.strip_prefix("GLIBC_")?;
    let mut parts = rest.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    Some((major, minor))
}

#[derive(Clone, Copy)]
enum Endian {
    Little,
    Big,
}

impl Endian {
    fn u16(self, bytes: &[u8], off: usize) -> Result<u16, GlibcError> {
        let slice = bytes
            .get(off..off + 2)
            .ok_or(GlibcError::InvalidElf("truncated u16"))?;
        let arr = [slice[0], slice[1]];
        Ok(match self {
            Self::Little => u16::from_le_bytes(arr),
            Self::Big => u16::from_be_bytes(arr),
        })
    }

    fn u32(self, bytes: &[u8], off: usize) -> Result<u32, GlibcError> {
        let slice = bytes
            .get(off..off + 4)
            .ok_or(GlibcError::InvalidElf("truncated u32"))?;
        let arr = [slice[0], slice[1], slice[2], slice[3]];
        Ok(match self {
            Self::Little => u32::from_le_bytes(arr),
            Self::Big => u32::from_be_bytes(arr),
        })
    }

    fn u64(self, bytes: &[u8], off: usize) -> Result<u64, GlibcError> {
        let slice = bytes
            .get(off..off + 8)
            .ok_or(GlibcError::InvalidElf("truncated u64"))?;
        let arr = [
            slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
        ];
        Ok(match self {
            Self::Little => u64::from_le_bytes(arr),
            Self::Big => u64::from_be_bytes(arr),
        })
    }
}

struct ElfHeader {
    is_64: bool,
    e_phoff: usize,
    e_shoff: usize,
    e_phentsize: usize,
    e_phnum: usize,
    e_shentsize: usize,
    e_shnum: usize,
}

fn parse_elf_header(bytes: &[u8], class: u8, e: Endian) -> Result<ElfHeader, GlibcError> {
    match class {
        ELFCLASS64 => {
            if bytes.len() < 64 {
                return Err(GlibcError::InvalidElf("truncated ELF64 header"));
            }
            Ok(ElfHeader {
                is_64: true,
                e_phoff: e.u64(bytes, 32)? as usize,
                e_shoff: e.u64(bytes, 40)? as usize,
                e_phentsize: e.u16(bytes, 54)? as usize,
                e_phnum: e.u16(bytes, 56)? as usize,
                e_shentsize: e.u16(bytes, 58)? as usize,
                e_shnum: e.u16(bytes, 60)? as usize,
            })
        }
        ELFCLASS32 => Ok(ElfHeader {
            is_64: false,
            e_phoff: e.u32(bytes, 28)? as usize,
            e_shoff: e.u32(bytes, 32)? as usize,
            e_phentsize: e.u16(bytes, 42)? as usize,
            e_phnum: e.u16(bytes, 44)? as usize,
            e_shentsize: e.u16(bytes, 46)? as usize,
            e_shnum: e.u16(bytes, 48)? as usize,
        }),
        _ => Err(GlibcError::InvalidElf("unsupported ELF class")),
    }
}

fn find_interp(bytes: &[u8], hdr: &ElfHeader, e: Endian) -> Result<Option<String>, GlibcError> {
    for i in 0..hdr.e_phnum {
        let base = hdr
            .e_phoff
            .checked_add(i.saturating_mul(hdr.e_phentsize))
            .ok_or(GlibcError::InvalidElf("program header overflow"))?;
        let p_type = e.u32(bytes, base)?;
        if p_type != PT_INTERP {
            continue;
        }
        let (offset, size) = if hdr.is_64 {
            (e.u64(bytes, base + 8)? as usize, e.u64(bytes, base + 32)? as usize)
        } else {
            (e.u32(bytes, base + 4)? as usize, e.u32(bytes, base + 16)? as usize)
        };
        let end = offset
            .checked_add(size)
            .ok_or(GlibcError::InvalidElf("PT_INTERP range overflow"))?;
        let raw = bytes
            .get(offset..end)
            .ok_or(GlibcError::InvalidElf("truncated PT_INTERP segment"))?;
        let nul_trimmed = raw.split(|&b| b == 0).next().unwrap_or(raw);
        let interp = String::from_utf8_lossy(nul_trimmed).into_owned();
        return Ok(Some(interp));
    }
    Ok(None)
}

#[derive(Clone, Copy)]
struct SectionHeader {
    sh_type: u32,
    sh_offset: usize,
    sh_size: usize,
    sh_link: usize,
}

fn read_section(bytes: &[u8], hdr: &ElfHeader, idx: usize, e: Endian) -> Result<SectionHeader, GlibcError> {
    let base = hdr
        .e_shoff
        .checked_add(idx.saturating_mul(hdr.e_shentsize))
        .ok_or(GlibcError::InvalidElf("section header overflow"))?;
    if hdr.is_64 {
        Ok(SectionHeader {
            sh_type: e.u32(bytes, base + 4)?,
            sh_offset: e.u64(bytes, base + 24)? as usize,
            sh_size: e.u64(bytes, base + 32)? as usize,
            sh_link: e.u32(bytes, base + 40)? as usize,
        })
    } else {
        Ok(SectionHeader {
            sh_type: e.u32(bytes, base + 4)?,
            sh_offset: e.u32(bytes, base + 16)? as usize,
            sh_size: e.u32(bytes, base + 20)? as usize,
            sh_link: e.u32(bytes, base + 24)? as usize,
        })
    }
}

fn collect_glibc_verneed(
    bytes: &[u8],
    hdr: &ElfHeader,
    e: Endian,
) -> Result<Vec<String>, GlibcError> {
    let mut tags = Vec::new();
    for i in 0..hdr.e_shnum {
        let sh = read_section(bytes, hdr, i, e)?;
        if sh.sh_type != SHT_GNU_VERNEED {
            continue;
        }
        if sh.sh_link >= hdr.e_shnum {
            return Err(GlibcError::InvalidElf("SHT_GNU_VERNEED link out of bounds"));
        }
        let strtab_sh = read_section(bytes, hdr, sh.sh_link, e)?;
        let str_end = strtab_sh
            .sh_offset
            .checked_add(strtab_sh.sh_size)
            .ok_or(GlibcError::InvalidElf("strtab range overflow"))?;
        let strtab = bytes
            .get(strtab_sh.sh_offset..str_end)
            .ok_or(GlibcError::InvalidElf("truncated verneed strtab"))?;

        let section_end = sh
            .sh_offset
            .checked_add(sh.sh_size)
            .ok_or(GlibcError::InvalidElf("verneed range overflow"))?;
        let mut cur = sh.sh_offset;
        while cur + 16 <= section_end {
            let vn_cnt = e.u16(bytes, cur + 2)? as usize;
            let vn_aux = e.u32(bytes, cur + 8)? as usize;
            let vn_next = e.u32(bytes, cur + 12)? as usize;

            let mut aux = cur
                .checked_add(vn_aux)
                .ok_or(GlibcError::InvalidElf("vernaux offset overflow"))?;
            for _ in 0..vn_cnt {
                if aux + 16 > section_end {
                    return Err(GlibcError::InvalidElf("truncated Elf_Vernaux entry"));
                }
                let vna_name = e.u32(bytes, aux + 8)? as usize;
                let vna_next = e.u32(bytes, aux + 12)? as usize;
                if let Some(name) = read_cstr(strtab, vna_name)
                    && name.starts_with("GLIBC_")
                {
                    tags.push(name);
                }
                if vna_next == 0 {
                    break;
                }
                aux = aux
                    .checked_add(vna_next)
                    .ok_or(GlibcError::InvalidElf("vernaux next overflow"))?;
            }

            if vn_next == 0 {
                break;
            }
            cur = cur
                .checked_add(vn_next)
                .ok_or(GlibcError::InvalidElf("verneed next overflow"))?;
        }
    }
    Ok(tags)
}

fn read_cstr(strtab: &[u8], offset: usize) -> Option<String> {
    let tail = strtab.get(offset..)?;
    let nul = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
    Some(String::from_utf8_lossy(&tail[..nul]).into_owned())
}
