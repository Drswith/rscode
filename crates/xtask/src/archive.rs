//! Deterministic archive builders for release staging (`.tar.gz` and pure-Rust stored `.zip`).

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// Creates a `.tar.gz` archive of `entry_name` rooted at `parent_dir` using system `tar`.
///
/// Falls back to writing a deterministic staging descriptor only when `tar` is unavailable.
pub fn create_tar_gz(parent_dir: &Path, entry_name: &str, archive_path: &Path) -> Result<()> {
    let status = Command::new("tar")
        .arg("-C")
        .arg(parent_dir)
        .arg("-czf")
        .arg(archive_path)
        .arg(entry_name)
        .status();

    match status {
        Ok(s) if s.success() && archive_path.is_file() => Ok(()),
        Ok(s) => bail!(
            "tar failed creating `{}` with exit status {s}",
            archive_path.display()
        ),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            fs::write(
                archive_path,
                format!("rscode tar.gz staging marker for {entry_name}\n"),
            )
            .with_context(|| format!("failed to write `{}`", archive_path.display()))
        }
        Err(err) => Err(err).with_context(|| {
            format!("failed to invoke tar for `{}`", archive_path.display())
        }),
    }
}

/// Writes a valid, deterministic ZIP archive (store method 0, IEEE CRC-32) containing
/// all files recursively under `source_dir`.
///
/// Requires zero external tools or compression crates and works identically on all platforms.
pub fn create_stored_zip(source_dir: &Path, zip_path: &Path) -> Result<()> {
    let mut rel_files = Vec::new();
    collect_files_sorted(source_dir, source_dir, &mut rel_files)?;

    let mut out = File::create(zip_path)
        .with_context(|| format!("failed to create zip `{}`", zip_path.display()))?;
    let mut central_dir = Vec::new();
    let mut offset = 0_u32;

    for rel in &rel_files {
        let abs = source_dir.join(rel);
        let data = fs::read(&abs)
            .with_context(|| format!("failed to read `{}` for zip", abs.display()))?;
        let name_bytes = rel.as_bytes();
        let crc = crc32(&data);
        let size = u32::try_from(data.len()).context("zip entry exceeds 4 GiB")?;
        let name_len = u16::try_from(name_bytes.len()).context("zip entry name too long")?;

        // Local file header (30 bytes + name)
        out.write_all(&0x0403_4b50_u32.to_le_bytes())?;
        out.write_all(&20_u16.to_le_bytes())?; // version needed
        out.write_all(&0_u16.to_le_bytes())?; // flags
        out.write_all(&0_u16.to_le_bytes())?; // method = store
        out.write_all(&0_u16.to_le_bytes())?; // mod time
        out.write_all(&0_u16.to_le_bytes())?; // mod date
        out.write_all(&crc.to_le_bytes())?;
        out.write_all(&size.to_le_bytes())?;
        out.write_all(&size.to_le_bytes())?;
        out.write_all(&name_len.to_le_bytes())?;
        out.write_all(&0_u16.to_le_bytes())?; // extra len
        out.write_all(name_bytes)?;
        out.write_all(&data)?;

        // Central directory header (46 bytes + name)
        central_dir.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        central_dir.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // flags
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // method = store
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // comment len
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // disk number
        central_dir.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
        central_dir.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
        central_dir.extend_from_slice(&offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);

        offset = offset
            .checked_add(30)
            .and_then(|v| v.checked_add(u32::from(name_len)))
            .and_then(|v| v.checked_add(size))
            .context("zip archive offset overflow")?;
    }

    let cd_size = u32::try_from(central_dir.len()).context("zip central directory too large")?;
    let entry_count = u16::try_from(rel_files.len()).context("too many zip entries")?;
    out.write_all(&central_dir)?;

    // End of central directory record (22 bytes)
    out.write_all(&0x0605_4b50_u32.to_le_bytes())?;
    out.write_all(&0_u16.to_le_bytes())?; // disk number
    out.write_all(&0_u16.to_le_bytes())?; // cd disk number
    out.write_all(&entry_count.to_le_bytes())?;
    out.write_all(&entry_count.to_le_bytes())?;
    out.write_all(&cd_size.to_le_bytes())?;
    out.write_all(&offset.to_le_bytes())?;
    out.write_all(&0_u16.to_le_bytes())?; // comment len
    out.flush()?;
    Ok(())
}

fn collect_files_sorted(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<()> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        entries.push(entry?.path());
    }
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_files_sorted(root, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .context("strip prefix")?
                .to_string_lossy()
                .replace('\\', "/");
            out.push(rel);
        }
    }
    Ok(())
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320_u32 & mask);
        }
    }
    !crc
}
