//! Integration tests for `M9` (`DRS-309`, `M9-AC5`): Ed25519 manifest signing, atomic updates,
//! static `musl` ELF64 verification, package manager manifests, and CLI subcommands.

use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use xtask::checksum::sha256_bytes;
use xtask::elf::{
    REMOTE_SERVER_MAX_BYTES, StaticElfError, check_size_ceiling, verify_linux_static_musl_elf,
};
use xtask::model::{DistFormat, SignedReleaseAsset, WIX_UPGRADE_CODE, parse_version};
use xtask::pkg_managers::{
    generate_all_pkg_manifests, validate_homebrew_cask, validate_scoop_manifest,
    validate_winget_manifests,
};
use xtask::signing::{
    ReleaseManifest, SigningError, canonical_manifest_bytes, decode_key_32, sign_asset,
    sign_release_manifest, verify_asset_signature, verify_release_manifest,
    verifying_key_from_seed,
};
use xtask::updater::{
    UpdateError, apply_verified_binary_update, apply_verified_manifest_update,
    verify_update_payload,
};
use xtask::{DistOptions, run_dist, workspace_root_from_env};

const TEST_SEED_HEX: &str = "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";
const ALT_SEED_HEX: &str = "a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebfc0";

fn make_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock must be after epoch")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rscode-xtask-m9-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn sample_asset(filename: &str, target: &str, format: DistFormat, payload: &[u8]) -> SignedReleaseAsset {
    SignedReleaseAsset {
        filename: filename.to_owned(),
        target_triple: target.to_owned(),
        format,
        size_bytes: payload.len() as u64,
        sha256_hex: sha256_bytes(payload),
        ed25519_signature_b64: None,
    }
}

/// Builds a synthetic ELF64 LE binary with optional `PT_INTERP` and optional `PT_DYNAMIC` entries.
fn build_elf64_for_static_check(interp: Option<&str>, dyn_tags: &[(u64, u64)]) -> Vec<u8> {
    let mut buf = vec![0_u8; 64];
    buf[0..4].copy_from_slice(b"\x7fELF");
    buf[4] = 2; // ELFCLASS64
    buf[5] = 1; // ELFDATA2LSB
    buf[6] = 1; // EV_CURRENT
    buf[16..18].copy_from_slice(&2_u16.to_le_bytes()); // ET_EXEC
    buf[18..20].copy_from_slice(&0x3e_u16.to_le_bytes()); // EM_X86_64
    buf[20..24].copy_from_slice(&1_u32.to_le_bytes());
    buf[52..54].copy_from_slice(&64_u16.to_le_bytes());
    buf[54..56].copy_from_slice(&56_u16.to_le_bytes());

    let mut ph_count = 0_u16;
    if interp.is_some() {
        ph_count += 1;
    }
    if !dyn_tags.is_empty() {
        ph_count += 1;
    }

    let ph_off = 64_usize;
    let ph_table_end = ph_off + (ph_count as usize) * 56;
    buf.resize(ph_table_end, 0);

    let mut cur_ph = ph_off;
    if let Some(loader) = interp {
        let seg_off = buf.len() as u64;
        buf.extend_from_slice(loader.as_bytes());
        buf.push(0);
        let seg_len = (loader.len() + 1) as u64;
        buf[cur_ph..cur_ph + 4].copy_from_slice(&3_u32.to_le_bytes()); // PT_INTERP
        buf[cur_ph + 8..cur_ph + 16].copy_from_slice(&seg_off.to_le_bytes());
        buf[cur_ph + 32..cur_ph + 40].copy_from_slice(&seg_len.to_le_bytes());
        buf[cur_ph + 40..cur_ph + 48].copy_from_slice(&seg_len.to_le_bytes());
        cur_ph += 56;
    }

    if !dyn_tags.is_empty() {
        let seg_off = buf.len() as u64;
        for &(tag, val) in dyn_tags {
            buf.extend_from_slice(&tag.to_le_bytes());
            buf.extend_from_slice(&val.to_le_bytes());
        }
        let seg_len = (dyn_tags.len() * 16) as u64;
        buf[cur_ph..cur_ph + 4].copy_from_slice(&2_u32.to_le_bytes()); // PT_DYNAMIC
        buf[cur_ph + 8..cur_ph + 16].copy_from_slice(&seg_off.to_le_bytes());
        buf[cur_ph + 32..cur_ph + 40].copy_from_slice(&seg_len.to_le_bytes());
        buf[cur_ph + 40..cur_ph + 48].copy_from_slice(&seg_len.to_le_bytes());
    }

    if ph_count > 0 {
        buf[32..40].copy_from_slice(&(ph_off as u64).to_le_bytes());
        buf[56..58].copy_from_slice(&ph_count.to_le_bytes());
    }
    buf
}

fn full_multi_arch_manifest(version: &str) -> ReleaseManifest {
    let ver = parse_version(version).unwrap();
    let assets = vec![
        sample_asset(
            &DistFormat::MacDmg.artifact_filename(&ver, "aarch64-apple-darwin"),
            "aarch64-apple-darwin",
            DistFormat::MacDmg,
            b"mac-arm64-dmg",
        ),
        sample_asset(
            &DistFormat::MacDmg.artifact_filename(&ver, "x86_64-apple-darwin"),
            "x86_64-apple-darwin",
            DistFormat::MacDmg,
            b"mac-x64-dmg",
        ),
        sample_asset(
            &DistFormat::WinPortableZip.artifact_filename(&ver, "x86_64-pc-windows-msvc"),
            "x86_64-pc-windows-msvc",
            DistFormat::WinPortableZip,
            b"win-x64-zip",
        ),
        sample_asset(
            &DistFormat::WinPortableZip.artifact_filename(&ver, "aarch64-pc-windows-msvc"),
            "aarch64-pc-windows-msvc",
            DistFormat::WinPortableZip,
            b"win-arm64-zip",
        ),
        sample_asset(
            &DistFormat::WinMsi.artifact_filename(&ver, "x86_64-pc-windows-msvc"),
            "x86_64-pc-windows-msvc",
            DistFormat::WinMsi,
            b"win-x64-msi",
        ),
        sample_asset(
            &DistFormat::WinMsi.artifact_filename(&ver, "aarch64-pc-windows-msvc"),
            "aarch64-pc-windows-msvc",
            DistFormat::WinMsi,
            b"win-arm64-msi",
        ),
    ];
    ReleaseManifest::unsigned(version, assets)
}

#[test]
fn ed25519_manifest_signing_verification_and_order_invariance() {
    let seed = decode_key_32(TEST_SEED_HEX).unwrap();
    let pub_key = verifying_key_from_seed(&seed);
    let wrong_pub = verifying_key_from_seed(&decode_key_32(ALT_SEED_HEX).unwrap());

    let mut manifest = full_multi_arch_manifest("0.2.0");
    assert!(matches!(
        verify_release_manifest(&pub_key, &manifest),
        Err(SigningError::MissingSignature { .. })
    ));

    sign_release_manifest(&seed, &mut manifest);
    verify_release_manifest(&pub_key, &manifest).expect("valid signed manifest verifies");

    // Reordering assets keeps canonical payload identical and valid.
    let mut reordered = manifest.clone();
    reordered.assets.reverse();
    assert_eq!(
        canonical_manifest_bytes(&manifest),
        canonical_manifest_bytes(&reordered)
    );
    verify_release_manifest(&pub_key, &reordered).expect("reordered manifest still verifies");

    // Wrong verifying key fails.
    assert!(matches!(
        verify_release_manifest(&wrong_pub, &manifest),
        Err(SigningError::VerificationFailed { .. })
    ));

    // Tampering SHA-256 fails asset verification.
    let mut tampered = manifest.clone();
    tampered.assets[0].sha256_hex = sha256_bytes(b"evil-payload");
    assert!(matches!(
        verify_asset_signature(&pub_key, &tampered.version, &tampered.assets[0]),
        Err(SigningError::VerificationFailed { .. })
    ));
    assert!(matches!(
        verify_release_manifest(&pub_key, &tampered),
        Err(SigningError::VerificationFailed { .. })
    ));

    // Forged signature fails.
    let mut forged = manifest.clone();
    forged.manifest_signature_b64 = Some(
        base64_forged_sig(),
    );
    assert!(matches!(
        verify_release_manifest(&pub_key, &forged),
        Err(SigningError::VerificationFailed { .. })
    ));
}

fn base64_forged_sig() -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode([0x42_u8; 64])
}

#[test]
fn updater_rejects_tamper_forged_sig_and_downgrade_and_replaces_atomically() {
    let seed = decode_key_32(TEST_SEED_HEX).unwrap();
    let pub_key = verifying_key_from_seed(&seed);
    let wrong_pub = verifying_key_from_seed(&decode_key_32(ALT_SEED_HEX).unwrap());

    let new_bytes = b"#!/bin/sh\necho rscode-v0.2.1\n";
    let mut asset = sample_asset(
        "rscode-0.2.1-aarch64-apple-darwin",
        "aarch64-apple-darwin",
        DistFormat::MacAppBundle,
        new_bytes,
    );
    sign_asset(&seed, "0.2.1", &mut asset);

    // Rejects tampered payload bytes.
    assert!(matches!(
        verify_update_payload("0.2.0", "0.2.1", &asset, b"tampered-bytes-of-diff-len", &pub_key),
        Err(UpdateError::SizeMismatch { .. })
    ));
    let same_len_tampered = vec![b'X'; new_bytes.len()];
    assert!(matches!(
        verify_update_payload("0.2.0", "0.2.1", &asset, &same_len_tampered, &pub_key),
        Err(UpdateError::Sha256Mismatch { .. })
    ));

    // Rejects invalid/wrong signing key.
    assert!(matches!(
        verify_update_payload("0.2.0", "0.2.1", &asset, new_bytes, &wrong_pub),
        Err(UpdateError::Signature(SigningError::VerificationFailed { .. }))
    ));

    // Rejects downgrade and equal-version replay.
    assert!(matches!(
        verify_update_payload("0.2.1", "0.2.1", &asset, new_bytes, &pub_key),
        Err(UpdateError::DowngradeOrReplay { .. })
    ));
    assert!(matches!(
        verify_update_payload("0.3.0", "0.2.1", &asset, new_bytes, &pub_key),
        Err(UpdateError::DowngradeOrReplay { .. })
    ));
    // SemVer prerelease ordering: 0.2.1-rc.1 < 0.2.1.
    assert!(parse_version("0.2.1-rc.1").unwrap() < parse_version("0.2.1").unwrap());
    assert!(parse_version("0.2.1-alpha.2").unwrap() < parse_version("0.2.1-alpha.10").unwrap());
    verify_update_payload("0.2.1-rc.1", "0.2.1", &asset, new_bytes, &pub_key)
        .expect("upgrade from rc to stable passes");

    // Atomic same-partition rename test (old fd keeps old inode & bytes; path points to new inode).
    let dir = make_temp_dir("atomic-update");
    let target = dir.join("rscode");
    let old_bytes = b"#!/bin/sh\necho rscode-v0.2.0\n";
    fs::write(&target, old_bytes).unwrap();

    let mut old_handle = File::open(&target).unwrap();
    #[cfg(unix)]
    let old_ino = {
        use std::os::unix::fs::MetadataExt;
        old_handle.metadata().unwrap().ino()
    };

    // Failed update must NOT touch target file.
    assert!(
        apply_verified_binary_update(&target, "0.2.0", "0.2.1", &asset, &same_len_tampered, &pub_key)
            .is_err()
    );
    assert_eq!(fs::read(&target).unwrap(), old_bytes);

    // Valid manifest update replaces atomically.
    let mut manifest = ReleaseManifest::unsigned("0.2.1", vec![asset.clone()]);
    sign_release_manifest(&seed, &mut manifest);
    apply_verified_manifest_update(
        &target,
        "0.2.0",
        &manifest,
        &asset.filename,
        new_bytes,
        &pub_key,
    )
    .expect("atomic update succeeds");

    // Old open fd still reads old bytes from the original inode.
    let mut read_old = Vec::new();
    old_handle.read_to_end(&mut read_old).unwrap();
    assert_eq!(read_old, old_bytes);

    // Target path now contains new bytes at a distinct inode with +x mode on Unix.
    assert_eq!(fs::read(&target).unwrap(), new_bytes);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let meta = fs::metadata(&target).unwrap();
        assert_ne!(
            meta.ino(),
            old_ino,
            "atomic rename must allocate a new inode rather than overwriting in place"
        );
        assert_ne!(meta.permissions().mode() & 0o111, 0, "updated binary must be executable");
    }

    // No orphan temp files remain in target parent directory.
    let entries: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["rscode".to_owned()]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn elf64_static_musl_verifier_and_size_ceiling() {
    // Valid static ELF64 (no PT_INTERP, no PT_DYNAMIC)
    let static_plain = build_elf64_for_static_check(None, &[]);
    verify_linux_static_musl_elf(&static_plain).expect("pure static ELF64 passes");

    // Valid static-PIE ELF64 (PT_DYNAMIC present, zero DT_NEEDED, terminated by DT_NULL)
    let static_pie = build_elf64_for_static_check(None, &[(15, 0), (0, 0)]); // DT_RPATH, DT_NULL
    verify_linux_static_musl_elf(&static_pie).expect("static-PIE without DT_NEEDED passes");

    // Reject PT_INTERP
    let with_interp = build_elf64_for_static_check(Some("/lib/ld-musl-x86_64.so.1"), &[]);
    assert!(matches!(
        verify_linux_static_musl_elf(&with_interp),
        Err(StaticElfError::HasInterpreter { .. })
    ));

    // Reject DT_NEEDED inside PT_DYNAMIC
    let with_needed = build_elf64_for_static_check(None, &[(1, 10), (1, 20), (0, 0)]);
    assert!(matches!(
        verify_linux_static_musl_elf(&with_needed),
        Err(StaticElfError::HasDynamicNeeded { count: 2 })
    ));

    // Size ceiling gate (<= 6 MB passes, > 6 MB fails)
    let dir = make_temp_dir("elf-size");
    let ok_file = dir.join("ok.bin");
    fs::write(&ok_file, vec![0_u8; 1024]).unwrap();
    assert_eq!(check_size_ceiling(&ok_file, REMOTE_SERVER_MAX_BYTES).unwrap(), 1024);

    let big_file = dir.join("too-big.bin");
    let f = File::create(&big_file).unwrap();
    f.set_len(REMOTE_SERVER_MAX_BYTES + 1).unwrap();
    assert!(matches!(
        check_size_ceiling(&big_file, REMOTE_SERVER_MAX_BYTES),
        Err(StaticElfError::ExceedsSizeCeiling { .. })
    ));

    // run_dist rejects a dynamic ELF64 passed as a real LinuxMusl binary.
    let bad_bin = dir.join("rscode-server-dyn");
    fs::write(&bad_bin, &with_needed).unwrap();
    let err = run_dist(&DistOptions {
        workspace_root: workspace_root_from_env(),
        target_triple: "x86_64-unknown-linux-musl".to_owned(),
        formats_csv: Some("remote_server_musl".to_owned()),
        out_dir: dir.join("out-bad"),
        binary_path: Some(bad_bin),
        skip_build: true,
        dry_run: false,
    })
    .expect_err("dynamic binary must be rejected for LinuxMusl");
    assert!(err.to_string().contains("static musl ELF64 check failed"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn package_manager_manifests_are_deterministic_and_validated() {
    let manifest = full_multi_arch_manifest("0.2.0");
    let first = generate_all_pkg_manifests(&manifest).expect("generate manifests");
    let second = generate_all_pkg_manifests(&manifest).expect("deterministic re-run");
    assert_eq!(first, second);

    validate_homebrew_cask(&first.homebrew_cask).expect("valid Homebrew cask");
    assert!(first.homebrew_cask.contains("version \"0.2.0\""));
    assert!(first.homebrew_cask.contains("app \"RSCode.app\""));
    assert!(first
        .homebrew_cask
        .contains("binary \"#{appdir}/RSCode.app/Contents/Resources/app/bin/rscode\""));
    assert!(validate_homebrew_cask("cask \"broken\" do\nend\n").is_err());

    validate_scoop_manifest(&first.scoop_json).expect("valid Scoop manifest");
    assert!(first.scoop_json.contains("\"version\": \"0.2.0\""));
    assert!(validate_scoop_manifest("{}").is_err());

    validate_winget_manifests(&first.winget).expect("valid WinGet manifests");
    assert!(first.winget.installer_yaml.contains(WIX_UPGRADE_CODE));
    assert!(first.winget.version_yaml.contains("PackageVersion: 0.2.0"));
}

#[test]
fn xtask_cli_subcommands_end_to_end() {
    let bin = env!("CARGO_BIN_EXE_xtask");
    let dir = make_temp_dir("cli-e2e");
    let seed = decode_key_32(TEST_SEED_HEX).unwrap();
    let pub_hex = hex_lower(&verifying_key_from_seed(&seed));

    let manifest_path = dir.join("release-manifest.json");
    let unsigned = full_multi_arch_manifest("0.2.0");
    fs::write(&manifest_path, serde_json::to_string_pretty(&unsigned).unwrap()).unwrap();

    // sign-manifest
    let status = Command::new(bin)
        .args(["sign-manifest", "--manifest"])
        .arg(&manifest_path)
        .args(["--key-env", "TEST_XTASK_SEED"])
        .env("TEST_XTASK_SEED", TEST_SEED_HEX)
        .status()
        .unwrap();
    assert!(status.success(), "sign-manifest CLI failed");

    // verify-manifest
    let status = Command::new(bin)
        .args(["verify-manifest", "--manifest"])
        .arg(&manifest_path)
        .args(["--public-key", &pub_hex])
        .status()
        .unwrap();
    assert!(status.success(), "verify-manifest CLI failed");

    // verify-static-elf (pass static, fail dynamic)
    let static_elf = dir.join("static-server");
    fs::write(&static_elf, build_elf64_for_static_check(None, &[])).unwrap();
    assert!(
        Command::new(bin)
            .args(["verify-static-elf", "--binary"])
            .arg(&static_elf)
            .status()
            .unwrap()
            .success()
    );
    let dyn_elf = dir.join("dyn-server");
    fs::write(
        &dyn_elf,
        build_elf64_for_static_check(Some("/lib64/ld-linux-x86-64.so.2"), &[]),
    )
    .unwrap();
    assert!(
        !Command::new(bin)
            .args(["verify-static-elf", "--binary"])
            .arg(&dyn_elf)
            .status()
            .unwrap()
            .success()
    );

    // generate-pkg-manifests
    let pkg_dir = dir.join("pkg");
    assert!(
        Command::new(bin)
            .args(["generate-pkg-manifests", "--manifest"])
            .arg(&manifest_path)
            .args(["--out-dir"])
            .arg(&pkg_dir)
            .status()
            .unwrap()
            .success()
    );
    assert!(pkg_dir.join("Casks/rscode.rb").is_file());
    assert!(pkg_dir.join("bucket/rscode.json").is_file());
    assert!(pkg_dir.join("winget/Drswith.RSCode.yaml").is_file());
    assert!(pkg_dir.join("winget/Drswith.RSCode.installer.yaml").is_file());
    assert!(pkg_dir.join("winget/Drswith.RSCode.locale.en-US.yaml").is_file());

    let _ = fs::remove_dir_all(&dir);
}
