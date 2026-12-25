//! `cargo xtask` CLI entrypoint for cross-platform `rscode` packaging and release signing (`ADR-0003`).

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use xtask::{
    DistOptions, ExtractDomSpecOptions, REMOTE_SERVER_MAX_BYTES, ReleaseManifest,
    check_size_ceiling, decode_key_32, default_host_target,
    parity::{ParityReportOptions, run_parity_report},
    run_dist, run_extract_dom_spec, sign_manifest_file, verify_linux_static_musl_elf,
    verify_manifest_file, workspace_root_from_env, write_pkg_manifests,
};

const USAGE: &str = "\
cargo xtask — Cross-platform desktop packaging, signing & verification CLI for rscode

USAGE:
  cargo xtask dist [OPTIONS]
  cargo xtask sign-manifest --manifest <PATH> [--out <PATH>] [--key-env <VAR> | --key-hex <KEY>]
  cargo xtask verify-manifest --manifest <PATH> [--public-key <KEY> | --public-key-env <VAR>]
  cargo xtask verify-static-elf --binary <PATH> [--max-bytes <N>]
  cargo xtask generate-pkg-manifests --manifest <PATH> --out-dir <DIR>
  cargo xtask parity-report [--rscode-only | --with-vscode] [--out-dir <DIR>] [--rscode-dir <DIR>] [--vscode-dir <DIR>]
  cargo xtask extract-dom-spec [--verify] [--css <PATH>] [--out <PATH>]

DIST OPTIONS:
  --target <TRIPLE>     Target triple (default: host triple)
  --formats <CSV>       Comma-separated DistFormat overrides
  --out-dir <DIR>       Output directory (default: target/dist/<TRIPLE>)
  --binary <PATH>       Use an existing compiled binary instead of searching target/
  --skip-build          Do not run `cargo build --release`
  --dry-run             Print resolved plan and commands without writing files
  -h, --help            Print this help message
";

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print!("{USAGE}");
        return Ok(());
    }

    match args[0].as_str() {
        "dist" => cmd_dist(&args[1..]),
        "sign-manifest" => cmd_sign_manifest(&args[1..]),
        "verify-manifest" => cmd_verify_manifest(&args[1..]),
        "verify-static-elf" => cmd_verify_static_elf(&args[1..]),
        "generate-pkg-manifests" => cmd_generate_pkg_manifests(&args[1..]),
        "parity-report" => cmd_parity_report(&args[1..]),
        "extract-dom-spec" => cmd_extract_dom_spec(&args[1..]),
        other => bail!("unknown xtask subcommand `{other}`\n\n{USAGE}"),
    }
}

fn cmd_dist(args: &[String]) -> Result<()> {
    let opts = parse_dist_args(args)?;
    let outcome = run_dist(&opts)?;

    if opts.dry_run {
        println!("{}", serde_json::to_string_pretty(&outcome.plan)?);
    } else {
        println!(
            "xtask dist complete: {} v{} ({}) -> {} ({} asset(s))",
            xtask::APP_DISPLAY_NAME,
            outcome.plan.version,
            outcome.plan.target_triple,
            outcome.plan.out_dir.display(),
            outcome.assets.len()
        );
    }
    Ok(())
}

fn cmd_sign_manifest(args: &[String]) -> Result<()> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut key_env = "RSCODE_RELEASE_SIGNING_KEY".to_owned();
    let mut key_literal: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--manifest" => manifest_path = Some(PathBuf::from(next_val(args, &mut i, "--manifest")?)),
            "--out" => out_path = Some(PathBuf::from(next_val(args, &mut i, "--out")?)),
            "--key-env" => key_env = next_val(args, &mut i, "--key-env")?,
            "--key-hex" | "--key" => key_literal = Some(next_val(args, &mut i, "--key-hex")?),
            other => bail!("unknown flag `{other}` for sign-manifest\n\n{USAGE}"),
        }
        i += 1;
    }

    let manifest_path =
        manifest_path.ok_or_else(|| anyhow::anyhow!("missing required --manifest <PATH>"))?;
    let out_path = out_path.unwrap_or_else(|| manifest_path.clone());
    let raw_key = match key_literal {
        Some(k) => k,
        None => env::var(&key_env)
            .with_context(|| format!("signing key environment variable `{key_env}` is not set"))?,
    };
    let seed = decode_key_32(&raw_key)?;
    let signed = sign_manifest_file(&seed, &manifest_path, &out_path)?;
    println!(
        "xtask sign-manifest complete: v{} ({} asset(s)) -> {}",
        signed.version,
        signed.assets.len(),
        out_path.display()
    );
    Ok(())
}

fn cmd_verify_manifest(args: &[String]) -> Result<()> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut pub_env = "RSCODE_RELEASE_PUBLIC_KEY".to_owned();
    let mut pub_literal: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--manifest" => manifest_path = Some(PathBuf::from(next_val(args, &mut i, "--manifest")?)),
            "--public-key" => pub_literal = Some(next_val(args, &mut i, "--public-key")?),
            "--public-key-env" => pub_env = next_val(args, &mut i, "--public-key-env")?,
            other => bail!("unknown flag `{other}` for verify-manifest\n\n{USAGE}"),
        }
        i += 1;
    }

    let manifest_path =
        manifest_path.ok_or_else(|| anyhow::anyhow!("missing required --manifest <PATH>"))?;
    let raw_pub = match pub_literal {
        Some(k) => k,
        None => env::var(&pub_env)
            .with_context(|| format!("public key environment variable `{pub_env}` is not set"))?,
    };
    let public_key = decode_key_32(&raw_pub)?;
    let manifest = verify_manifest_file(&public_key, &manifest_path)?;
    println!(
        "xtask verify-manifest OK: v{} ({} verified asset(s))",
        manifest.version,
        manifest.assets.len()
    );
    Ok(())
}

fn cmd_verify_static_elf(args: &[String]) -> Result<()> {
    let mut binary_path: Option<PathBuf> = None;
    let mut max_bytes = REMOTE_SERVER_MAX_BYTES;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--binary" => binary_path = Some(PathBuf::from(next_val(args, &mut i, "--binary")?)),
            "--max-bytes" => {
                let raw = next_val(args, &mut i, "--max-bytes")?;
                max_bytes = raw
                    .parse::<u64>()
                    .with_context(|| format!("invalid --max-bytes value `{raw}`"))?;
            }
            other => bail!("unknown flag `{other}` for verify-static-elf\n\n{USAGE}"),
        }
        i += 1;
    }

    let binary_path =
        binary_path.ok_or_else(|| anyhow::anyhow!("missing required --binary <PATH>"))?;
    let size = check_size_ceiling(&binary_path, max_bytes)?;
    let bytes = fs::read(&binary_path)
        .with_context(|| format!("failed to read `{}`", binary_path.display()))?;
    verify_linux_static_musl_elf(&bytes)?;
    println!(
        "xtask verify-static-elf OK: {} ({} bytes <= {} bytes, zero PT_INTERP/DT_NEEDED)",
        binary_path.display(),
        size,
        max_bytes
    );
    Ok(())
}

fn cmd_generate_pkg_manifests(args: &[String]) -> Result<()> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--manifest" => manifest_path = Some(PathBuf::from(next_val(args, &mut i, "--manifest")?)),
            "--out-dir" => out_dir = Some(PathBuf::from(next_val(args, &mut i, "--out-dir")?)),
            other => bail!("unknown flag `{other}` for generate-pkg-manifests\n\n{USAGE}"),
        }
        i += 1;
    }

    let manifest_path =
        manifest_path.ok_or_else(|| anyhow::anyhow!("missing required --manifest <PATH>"))?;
    let out_dir = out_dir.ok_or_else(|| anyhow::anyhow!("missing required --out-dir <DIR>"))?;

    let raw = fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed to read `{}`", manifest_path.display()))?;
    let manifest: ReleaseManifest = serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse `{}` as ReleaseManifest", manifest_path.display()))?;
    write_pkg_manifests(&manifest, &out_dir)?;
    println!(
        "xtask generate-pkg-manifests OK: v{} -> {} (Homebrew Cask, Scoop, WinGet)",
        manifest.version,
        out_dir.display()
    );
    Ok(())
}

fn cmd_parity_report(args: &[String]) -> Result<()> {
    let workspace_root = workspace_root_from_env();
    let mut out_dir = workspace_root.join("target").join("parity-report");
    let mut rscode_dir = None;
    let mut vscode_dir = None;
    let mut with_vscode = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--rscode-only" => with_vscode = false,
            "--with-vscode" => with_vscode = true,
            "--out-dir" => out_dir = PathBuf::from(next_val(args, &mut i, "--out-dir")?),
            "--rscode-dir" => rscode_dir = Some(PathBuf::from(next_val(args, &mut i, "--rscode-dir")?)),
            "--vscode-dir" => vscode_dir = Some(PathBuf::from(next_val(args, &mut i, "--vscode-dir")?)),
            other => bail!("unknown flag `{other}` for parity-report\n\n{USAGE}"),
        }
        i += 1;
    }

    let outcome = run_parity_report(&ParityReportOptions {
        workspace_root,
        out_dir,
        rscode_dir,
        vscode_dir,
        with_vscode,
        vscode_profile_root: None,
    })?;
    println!(
        "xtask parity-report OK: {} (rscode: {}/10, vscode: {}/10)",
        outcome.html_path.display(),
        outcome.rscode_found,
        outcome.vscode_found
    );
    Ok(())
}

fn cmd_extract_dom_spec(args: &[String]) -> Result<()> {
    let workspace_root = workspace_root_from_env();
    let mut css_path = None;
    let mut out_path = None;
    let mut verify = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--verify" => verify = true,
            "--css" => css_path = Some(PathBuf::from(next_val(args, &mut i, "--css")?)),
            "--out" => out_path = Some(PathBuf::from(next_val(args, &mut i, "--out")?)),
            other => bail!("unknown flag `{other}` for extract-dom-spec\n\n{USAGE}"),
        }
        i += 1;
    }

    let outcome = run_extract_dom_spec(&ExtractDomSpecOptions {
        workspace_root,
        css_path,
        out_path,
        verify,
    })?;
    let verb = if verify { "verify" } else { "write" };
    println!(
        "xtask extract-dom-spec ({verb}) OK: {} ({} components, css_verified={}, probes_matched={})",
        outcome.spec_path.display(),
        outcome.component_count,
        outcome.css_verified,
        outcome.probes_matched
    );
    Ok(())
}

fn parse_dist_args(args: &[String]) -> Result<DistOptions> {
    let workspace_root = workspace_root_from_env();
    let mut target_triple = default_host_target().to_owned();
    let mut formats_csv = None;
    let mut out_dir = None;
    let mut binary_path = None;
    let mut skip_build = false;
    let mut dry_run = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--target" => target_triple = next_val(args, &mut i, "--target")?,
            "--formats" => formats_csv = Some(next_val(args, &mut i, "--formats")?),
            "--out-dir" => out_dir = Some(PathBuf::from(next_val(args, &mut i, "--out-dir")?)),
            "--binary" => binary_path = Some(PathBuf::from(next_val(args, &mut i, "--binary")?)),
            "--skip-build" => skip_build = true,
            "--dry-run" => dry_run = true,
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            other => bail!("unknown flag `{other}`\n\n{USAGE}"),
        }
        i += 1;
    }

    let out_dir = out_dir.unwrap_or_else(|| {
        workspace_root
            .join("target")
            .join("dist")
            .join(&target_triple)
    });

    Ok(DistOptions {
        workspace_root,
        target_triple,
        formats_csv,
        out_dir,
        binary_path,
        skip_build,
        dry_run,
    })
}

fn next_val(args: &[String], idx: &mut usize, flag: &str) -> Result<String> {
    *idx += 1;
    args.get(*idx)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("missing value for {flag}"))
}
