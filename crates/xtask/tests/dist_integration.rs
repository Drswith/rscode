//! Integration tests for `cargo xtask dist` (`M6-AC5`, `DRS-308`, `ADR-0003`).

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use xtask::checksum::{format_sha256sums, sha256_bytes, verify_sha256sums};
use xtask::glibc::{GlibcError, verify_elf_bytes_glibc_floor};
use xtask::linux::{render_desktop_entry, validate_desktop_entry};
use xtask::macos::{codesign_args, render_info_plist};
use xtask::model::{
    DistFormat, LINUX_GLIBC_FLOOR, SignedReleaseAsset, TargetPlatform, WIX_UPGRADE_CODE,
    default_host_target, parse_formats_csv, parse_version, read_workspace_version,
    strip_prerelease_numeric,
};
use xtask::windows::{
    render_nsis_script, render_windows_cmd_shim, render_windows_wsl_shim, render_wix_manifest,
};
use xtask::{DistOptions, run_dist, workspace_root_from_env};

fn make_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock must be after epoch")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "rscode-xtask-test-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Builds a minimal synthetic ELF64 little-endian binary with optional `PT_INTERP`
/// and optional `SHT_GNU_VERNEED` containing `ver_tags` (e.g. `["GLIBC_2.17", "GLIBC_2.28"]`).
fn build_synthetic_elf64(interpreter: Option<&str>, ver_tags: &[&str]) -> Vec<u8> {
    let mut buf = vec![0_u8; 64];
    // ELF header
    buf[0..4].copy_from_slice(b"\x7fELF");
    buf[4] = 2; // ELFCLASS64
    buf[5] = 1; // ELFDATA2LSB
    buf[6] = 1; // EV_CURRENT
    buf[16..18].copy_from_slice(&3_u16.to_le_bytes()); // ET_DYN
    buf[18..20].copy_from_slice(&0x3e_u16.to_le_bytes()); // EM_X86_64
    buf[20..24].copy_from_slice(&1_u32.to_le_bytes()); // EV_CURRENT
    buf[52..54].copy_from_slice(&64_u16.to_le_bytes()); // e_ehsize
    buf[54..56].copy_from_slice(&56_u16.to_le_bytes()); // e_phentsize
    buf[58..60].copy_from_slice(&64_u16.to_le_bytes()); // e_shentsize

    let ph_off = buf.len();
    let mut ph_count = 0_u16;
    if let Some(interp) = interpreter {
        let interp_bytes_off = ph_off + 56;
        let mut phdr = [0_u8; 56];
        phdr[0..4].copy_from_slice(&3_u32.to_le_bytes()); // PT_INTERP
        phdr[8..16].copy_from_slice(&(interp_bytes_off as u64).to_le_bytes());
        let len = (interp.len() + 1) as u64;
        phdr[32..40].copy_from_slice(&len.to_le_bytes());
        phdr[40..48].copy_from_slice(&len.to_le_bytes());
        buf.extend_from_slice(&phdr);
        buf.extend_from_slice(interp.as_bytes());
        buf.push(0);
        ph_count += 1;
    }

    let sh_off;
    let sh_count: u16;
    if ver_tags.is_empty() {
        sh_off = 0;
        sh_count = 0;
    } else {
        // String table: index 0 is "", then "libc.so.6\0", then each GLIBC tag.
        let mut strtab = vec![0_u8];
        let file_name_off = strtab.len() as u32;
        strtab.extend_from_slice(b"libc.so.6\0");
        let mut tag_offsets = Vec::new();
        for tag in ver_tags {
            tag_offsets.push(strtab.len() as u32);
            strtab.extend_from_slice(tag.as_bytes());
            strtab.push(0);
        }

        // Build SHT_GNU_VERNEED payload: 1 Elf64_Verneed (16 bytes) + N Elf64_Vernaux (16 bytes each).
        let mut verneed = Vec::new();
        verneed.extend_from_slice(&1_u16.to_le_bytes()); // vn_version
        verneed.extend_from_slice(&(ver_tags.len() as u16).to_le_bytes()); // vn_cnt
        verneed.extend_from_slice(&file_name_off.to_le_bytes()); // vn_file
        verneed.extend_from_slice(&16_u32.to_le_bytes()); // vn_aux
        verneed.extend_from_slice(&0_u32.to_le_bytes()); // vn_next
        for (idx, &name_off) in tag_offsets.iter().enumerate() {
            verneed.extend_from_slice(&0_u32.to_le_bytes()); // vna_hash
            verneed.extend_from_slice(&0_u16.to_le_bytes()); // vna_flags
            verneed.extend_from_slice(&((idx + 2) as u16).to_le_bytes()); // vna_other
            verneed.extend_from_slice(&name_off.to_le_bytes()); // vna_name
            let next = if idx + 1 == tag_offsets.len() {
                0_u32
            } else {
                16_u32
            };
            verneed.extend_from_slice(&next.to_le_bytes()); // vna_next
        }

        let strtab_off = buf.len() as u64;
        buf.extend_from_slice(&strtab);
        let verneed_off = buf.len() as u64;
        buf.extend_from_slice(&verneed);

        sh_off = buf.len();
        sh_count = 3;
        // Section 0: SHT_NULL
        buf.extend_from_slice(&[0_u8; 64]);
        // Section 1: SHT_STRTAB
        let mut sh_str = [0_u8; 64];
        sh_str[4..8].copy_from_slice(&3_u32.to_le_bytes());
        sh_str[24..32].copy_from_slice(&strtab_off.to_le_bytes());
        sh_str[32..40].copy_from_slice(&(strtab.len() as u64).to_le_bytes());
        buf.extend_from_slice(&sh_str);
        // Section 2: SHT_GNU_VERNEED (link -> section 1)
        let mut sh_ver = [0_u8; 64];
        sh_ver[4..8].copy_from_slice(&0x6fff_fffe_u32.to_le_bytes());
        sh_ver[24..32].copy_from_slice(&verneed_off.to_le_bytes());
        sh_ver[32..40].copy_from_slice(&(verneed.len() as u64).to_le_bytes());
        sh_ver[40..44].copy_from_slice(&1_u32.to_le_bytes()); // sh_link = 1
        buf.extend_from_slice(&sh_ver);
    }

    if ph_count > 0 {
        buf[32..40].copy_from_slice(&(ph_off as u64).to_le_bytes());
        buf[56..58].copy_from_slice(&ph_count.to_le_bytes());
    }
    if sh_count > 0 {
        buf[40..48].copy_from_slice(&(sh_off as u64).to_le_bytes());
        buf[60..62].copy_from_slice(&sh_count.to_le_bytes());
    }
    buf
}

#[test]
fn parses_workspace_version_and_rejects_invalid_semver() {
    let root = workspace_root_from_env();
    let v = read_workspace_version(&root).expect("root VERSION must be valid");
    assert_eq!(v.to_string(), "0.3.0");
    assert_eq!(v.numeric_triple(), "0.3.0");

    assert_eq!(
        strip_prerelease_numeric("0.2.0-nightly.20261224+abc").unwrap(),
        "0.2.0"
    );
    assert_eq!(parse_version("v1.2.3\n").unwrap().numeric_triple(), "1.2.3");

    for bad in ["", "   \n", "0.1", "0.1.2.3", "01.2.3", "0.1.3-", "0.1.3+"] {
        assert!(
            parse_version(bad).is_err(),
            "expected invalid version `{bad}` to fail"
        );
    }
}

#[test]
fn dist_format_and_signed_release_asset_round_trip() {
    let version = parse_version("0.1.3-rc.1").unwrap();
    let mac_formats = parse_formats_csv("app,dmg", "aarch64-apple-darwin", TargetPlatform::MacOs)
        .expect("mac formats valid");
    assert_eq!(mac_formats, vec![DistFormat::MacAppBundle, DistFormat::MacDmg]);
    assert!(
        parse_formats_csv("msi", "aarch64-apple-darwin", TargetPlatform::MacOs).is_err(),
        "win_msi must be rejected on macOS target"
    );

    let asset = SignedReleaseAsset {
        filename: DistFormat::MacDmg.artifact_filename(&version, "aarch64-apple-darwin"),
        target_triple: "aarch64-apple-darwin".to_owned(),
        format: DistFormat::MacDmg,
        size_bytes: 12345,
        sha256_hex: sha256_bytes(b"abc"),
        ed25519_signature_b64: None,
    };
    let json = serde_json::to_string(&asset).unwrap();
    let decoded: SignedReleaseAsset = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, asset);
    assert_eq!(
        decoded.sha256_hex,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn renders_valid_macos_info_plist_and_codesign_pagesize() {
    let version = parse_version("0.1.3-nightly.1").unwrap();
    let plist = render_info_plist(&version);
    for required in [
        "<key>CFBundleIdentifier</key>",
        "<string>io.github.drswith.rscode</string>",
        "<key>CFBundleShortVersionString</key>",
        "<string>0.1.3</string>",
        "<key>NSHighResolutionCapable</key>",
        "<true/>",
        "<key>NSSupportsAutomaticGraphicsSwitching</key>",
        "<key>LSMinimumSystemVersion</key>",
        "<string>13.0</string>",
        "<key>CFBundleDocumentTypes</key>",
        "<string>public.source-code</string>",
        "<string>public.folder</string>",
    ] {
        assert!(plist.contains(required), "Info.plist missing `{required}`");
    }

    let args = codesign_args(&PathBuf::from("RSCode.app"));
    assert!(args.contains(&"--pagesize=4096".to_owned()));
    assert!(args.contains(&"--force".to_owned()));
    assert!(args.contains(&"--deep".to_owned()));
}

#[test]
fn renders_windows_dual_mode_shims_wix_and_nsis() {
    let cmd = render_windows_cmd_shim();
    assert!(cmd.contains("\r\n"), "rscode.cmd must use CRLF line endings");
    assert!(cmd.contains("..\\rscode.exe"));
    assert!(cmd.contains("exit /b %ERRORLEVEL%"));

    let wsl = render_windows_wsl_shim();
    assert!(!wsl.contains('\r'), "WSL shim must use LF line endings");
    assert!(wsl.contains("exec \"$EXE\" \"$@\""));

    let pre_version = parse_version("0.1.3-alpha.4").unwrap();
    let wxs = render_wix_manifest(&pre_version, "x86_64-pc-windows-msvc");
    assert!(wxs.contains(&format!("UpgradeCode=\"{WIX_UPGRADE_CODE}\"")));
    assert!(
        wxs.contains("Version=\"0.1.3\""),
        "WiX ProductVersion must strip pre-release suffix"
    );
    assert!(!wxs.contains("Version=\"0.1.3-alpha.4\""));
    assert!(wxs.contains("Value=\"[BINFOLDER]\""));
    assert!(!wxs.contains("Value=\"[INSTALLFOLDER]\""));

    let nsi = render_nsis_script(&pre_version, "x86_64-pc-windows-msvc");
    assert!(nsi.contains("!define APP_VERSION \"0.1.3\""));
    assert!(nsi.contains("RequestExecutionLevel user"));
    assert!(nsi.contains("ReadRegStr $0 HKCU \"Environment\" \"Path\""));
    assert!(nsi.contains("WriteRegExpandStr HKCU \"Environment\" \"Path\" \"$0;$INSTDIR\\bin\""));
    assert!(!nsi.contains("RSCODE_BIN"));
}

#[test]
fn validates_linux_desktop_entry_and_glibc_floor() {
    let desktop = render_desktop_entry();
    assert!(validate_desktop_entry(&desktop).is_ok());
    assert!(validate_desktop_entry("[Desktop Entry]\nType=Application\n").is_err());

    let ok_elf = build_synthetic_elf64(
        Some("/lib64/ld-linux-x86-64.so.2"),
        &["GLIBC_2.17", "GLIBC_2.28"],
    );
    let report = verify_elf_bytes_glibc_floor(&ok_elf, LINUX_GLIBC_FLOOR).expect("2.28 passes");
    assert_eq!(report.max_glibc, Some((2, 28)));
    assert_eq!(report.interpreter, "/lib64/ld-linux-x86-64.so.2");

    let too_new_elf = build_synthetic_elf64(
        Some("/lib64/ld-linux-x86-64.so.2"),
        &["GLIBC_2.28", "GLIBC_2.34"],
    );
    let err = verify_elf_bytes_glibc_floor(&too_new_elf, LINUX_GLIBC_FLOOR)
        .expect_err("2.34 must fail");
    assert!(matches!(
        err,
        GlibcError::FloorExceeded {
            actual: (2, 34),
            ..
        }
    ));

    let static_elf = build_synthetic_elf64(None, &[]);
    assert!(matches!(
        verify_elf_bytes_glibc_floor(&static_elf, LINUX_GLIBC_FLOOR),
        Err(GlibcError::StaticLinked)
    ));

    let musl_elf = build_synthetic_elf64(Some("/lib/ld-musl-x86_64.so.1"), &[]);
    assert!(matches!(
        verify_elf_bytes_glibc_floor(&musl_elf, LINUX_GLIBC_FLOOR),
        Err(GlibcError::MuslInterpreter { .. })
    ));
}

#[test]
fn stages_all_three_platforms_skip_build_and_verifies_sha256sums() {
    let root = workspace_root_from_env();
    let base = make_temp_dir("all-platforms");

    // 1. macOS
    let mac_out = base.join("mac");
    let mac = run_dist(&DistOptions {
        workspace_root: root.clone(),
        target_triple: "aarch64-apple-darwin".to_owned(),
        formats_csv: None,
        out_dir: mac_out.clone(),
        binary_path: None,
        skip_build: true,
        dry_run: false,
    })
    .expect("macOS skip-build staging succeeds");
    assert!(mac_out.join("RSCode.app/Contents/Info.plist").is_file());
    assert!(mac_out.join("RSCode.app/Contents/MacOS/rscode").is_file());
    assert!(mac_out.join("RSCode.app/Contents/Resources/rscode.icns").is_file());
    assert!(mac_out.join("RSCode.app/Contents/Resources/app/bin/rscode").is_file());
    assert!(mac_out.join("MACOS-QUARANTINE-NOTE.txt").is_file());
    assert!(mac_out.join("SHA256SUMS").is_file());
    assert_eq!(mac.assets.len(), 2);
    for asset in &mac.assets {
        assert!(
            mac_out.join(&asset.filename).is_file(),
            "missing macOS asset file `{}`",
            asset.filename
        );
    }
    assert_eq!(verify_sha256sums(&mac_out, &mac.sha256sums).unwrap(), 2);

    // 2. Windows
    let win_out = base.join("win");
    let win = run_dist(&DistOptions {
        workspace_root: root.clone(),
        target_triple: "x86_64-pc-windows-msvc".to_owned(),
        formats_csv: None,
        out_dir: win_out.clone(),
        binary_path: None,
        skip_build: true,
        dry_run: false,
    })
    .expect("Windows skip-build staging succeeds");
    assert!(win_out.join("portable/rscode.exe").is_file());
    assert!(win_out.join("portable/bin/rscode.cmd").is_file());
    assert!(win_out.join("portable/bin/rscode").is_file());
    assert!(win_out.join("rscode.wxs").is_file());
    assert!(win_out.join("rscode.nsi").is_file());
    assert_eq!(win.assets.len(), 3);
    let zip_bytes =
        fs::read(win_out.join("rscode-0.3.0-x86_64-pc-windows-msvc-portable.zip")).unwrap();
    assert!(zip_bytes.starts_with(b"PK\x03\x04"), "portable.zip must be a valid ZIP");
    for asset in &win.assets {
        assert!(
            win_out.join(&asset.filename).is_file(),
            "missing Windows asset file `{}`",
            asset.filename
        );
    }
    assert_eq!(verify_sha256sums(&win_out, &win.sha256sums).unwrap(), 3);

    // 3. Linux GNU
    let linux_out = base.join("linux");
    let linux = run_dist(&DistOptions {
        workspace_root: root.clone(),
        target_triple: "x86_64-unknown-linux-gnu".to_owned(),
        formats_csv: None,
        out_dir: linux_out.clone(),
        binary_path: None,
        skip_build: true,
        dry_run: false,
    })
    .expect("Linux skip-build staging succeeds");
    assert!(
        linux_out
            .join("linux-stage/rscode-0.3.0-x86_64-unknown-linux-gnu/share/applications/rscode.desktop")
            .is_file()
    );
    assert!(linux_out.join("linux-packagers.json").is_file());
    assert_eq!(linux.assets.len(), 4);
    for asset in &linux.assets {
        assert!(
            linux_out.join(&asset.filename).is_file(),
            "missing Linux asset file `{}`",
            asset.filename
        );
    }
    assert_eq!(verify_sha256sums(&linux_out, &linux.sha256sums).unwrap(), 4);

    // 3b. Linux static musl remote server
    let musl_out = base.join("musl");
    let musl = run_dist(&DistOptions {
        workspace_root: root.clone(),
        target_triple: "x86_64-unknown-linux-musl".to_owned(),
        formats_csv: None,
        out_dir: musl_out.clone(),
        binary_path: None,
        skip_build: true,
        dry_run: false,
    })
    .expect("musl remote server skip-build staging succeeds");
    assert_eq!(musl.assets.len(), 1);
    assert_eq!(
        musl.assets[0].filename,
        "rscode-server-v0.3.0-x86_64-unknown-linux-musl.tar.gz"
    );
    assert!(
        musl_out
            .join("rscode-server-v0.3.0-x86_64-unknown-linux-musl.tar.gz")
            .is_file()
    );
    assert_eq!(verify_sha256sums(&musl_out, &musl.sha256sums).unwrap(), 1);

    // 4. Dry-run on host target creates no output dir
    let dry_out = base.join("dry-host");
    let dry = run_dist(&DistOptions {
        workspace_root: root,
        target_triple: default_host_target().to_owned(),
        formats_csv: None,
        out_dir: dry_out.clone(),
        binary_path: None,
        skip_build: true,
        dry_run: true,
    })
    .expect("host dry-run succeeds");
    assert!(dry.assets.is_empty());
    assert!(!dry_out.exists());

    // 5. SHA256SUMS verification + tamper detection
    let sum_dir = base.join("sums");
    fs::create_dir_all(&sum_dir).unwrap();
    let sample_file = sum_dir.join("artifact.bin");
    fs::write(&sample_file, b"rscode-release-bytes").unwrap();
    let asset = xtask::build_release_asset(
        &sample_file,
        "artifact.bin",
        "aarch64-apple-darwin",
        DistFormat::MacDmg,
    )
    .unwrap();
    let sums = format_sha256sums(&[asset]);
    assert_eq!(verify_sha256sums(&sum_dir, &sums).unwrap(), 1);
    fs::write(&sample_file, b"tampered").unwrap();
    assert!(verify_sha256sums(&sum_dir, &sums).is_err());

    let _ = fs::remove_dir_all(&base);
}
