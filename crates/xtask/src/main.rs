//! `cargo xtask` CLI entrypoint for cross-platform `rscode` packaging (`ADR-0003`).

#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;

use anyhow::{Result, bail};
use xtask::{DistOptions, default_host_target, run_dist, workspace_root_from_env};

const USAGE: &str = "\
cargo xtask dist — Cross-platform desktop packaging CLI for rscode

USAGE:
  cargo xtask dist [OPTIONS]

OPTIONS:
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
    if args[0] != "dist" {
        bail!("unknown xtask subcommand `{}`\n\n{USAGE}", args[0]);
    }

    let opts = parse_dist_args(&args[1..])?;
    let outcome = run_dist(&opts)?;

    if opts.dry_run {
        println!(
            "{}",
            serde_json::to_string_pretty(&outcome.plan)?
        );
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
            "--target" => {
                i += 1;
                target_triple = args
                    .get(i)
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("missing value for --target"))?;
            }
            "--formats" => {
                i += 1;
                formats_csv = Some(
                    args.get(i)
                        .cloned()
                        .ok_or_else(|| anyhow::anyhow!("missing value for --formats"))?,
                );
            }
            "--out-dir" => {
                i += 1;
                out_dir = Some(PathBuf::from(
                    args.get(i)
                        .ok_or_else(|| anyhow::anyhow!("missing value for --out-dir"))?,
                ));
            }
            "--binary" => {
                i += 1;
                binary_path = Some(PathBuf::from(
                    args.get(i)
                        .ok_or_else(|| anyhow::anyhow!("missing value for --binary"))?,
                ));
            }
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
