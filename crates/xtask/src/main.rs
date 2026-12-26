//! `cargo xtask` CLI entrypoint for cross-platform `rscode` packaging and release signing (`ADR-0003`).

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use xtask::{
    CuaPairOptions, DEFAULT_MIN_NLS_COVERAGE, DistOptions, ExtractDomSpecOptions,
    LedgerCheckOptions, MIN_LEDGER_UNITS, NlsAuditOptions, REMOTE_SERVER_MAX_BYTES,
    ReleaseManifest, VisualAuditOptions, VscodeSrcCheckOptions, check_size_ceiling, decode_key_32,
    default_host_target,
    parity::{ParityReportOptions, run_parity_report},
    run_cua_pair, run_dist, run_extract_dom_spec, run_ledger_check, run_nls_audit,
    run_visual_audit, run_vscode_src_check, sign_manifest_file, verify_linux_static_musl_elf,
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
  cargo xtask extract-dom-spec --verify [--spec <PATH>]
  cargo xtask visual-audit [--out-dir <DIR>] [--rscode-crops-dir <DIR>] [--skip-render] [--strict-live]
  cargo xtask cua-pair [--smoke] [--modes <CSV>] [--frames <CSV>] [--out-dir <DIR>] [--rscode-bin <PATH>] [--vscode-bin <PATH>]
  cargo xtask pixel-check --golden <PNG> --actual <PNG> [--glyph-boxes <JSON>] [--heatmap <PNG>]
  cargo xtask nls-audit [--pack-dir <DIR>] [--vscode-nls-dir <DIR>] [--min-coverage <PCT>]
  cargo xtask ledger-check [--ledger <PATH>] [--min-units <N>]
  cargo xtask vscode-src-check [--vscode-src <DIR>] [--out <PATH>]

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
        "visual-audit" => cmd_visual_audit(&args[1..]),
        "cua-pair" => cmd_cua_pair(&args[1..]),
        "pixel-check" => cmd_pixel_check(&args[1..]),
        "nls-audit" => cmd_nls_audit(&args[1..]),
        "ledger-check" => cmd_ledger_check(&args[1..]),
        "vscode-src-check" => cmd_vscode_src_check(&args[1..]),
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
    let mut legacy_rscode_only = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--rscode-only" => legacy_rscode_only = true,
            "--with-vscode" => with_vscode = true,
            "--out-dir" => out_dir = PathBuf::from(next_val(args, &mut i, "--out-dir")?),
            "--rscode-dir" => rscode_dir = Some(PathBuf::from(next_val(args, &mut i, "--rscode-dir")?)),
            "--vscode-dir" => vscode_dir = Some(PathBuf::from(next_val(args, &mut i, "--vscode-dir")?)),
            other => bail!("unknown flag `{other}` for parity-report\n\n{USAGE}"),
        }
        i += 1;
    }

    if !legacy_rscode_only && !with_vscode && vscode_dir.is_none() {
        // Default mode retired `--rscode-only`: run honest live-Electron visual audit.
        let outcome = run_visual_audit(&VisualAuditOptions {
            workspace_root,
            out_dir,
            rscode_crops_dir: rscode_dir,
            skip_render: false,
            strict_live: false,
        })?;
        println!(
            "xtask parity-report (live-Electron visual-audit): {}/{} exact -> {}",
            outcome.live_exact_passed,
            outcome.total_cells,
            outcome.report_path.display()
        );
        return Ok(());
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

fn cmd_visual_audit(args: &[String]) -> Result<()> {
    let workspace_root = workspace_root_from_env();
    let mut out_dir = workspace_root.join("target").join("visual-audit");
    let mut rscode_crops_dir = None;
    let mut skip_render = false;
    let mut strict_live = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-dir" => out_dir = PathBuf::from(next_val(args, &mut i, "--out-dir")?),
            "--rscode-crops-dir" => {
                rscode_crops_dir = Some(PathBuf::from(next_val(args, &mut i, "--rscode-crops-dir")?));
            }
            "--skip-render" => skip_render = true,
            "--strict-live" => strict_live = true,
            other => bail!("unknown flag `{other}` for visual-audit\n\n{USAGE}"),
        }
        i += 1;
    }

    let outcome = run_visual_audit(&VisualAuditOptions {
        workspace_root,
        out_dir,
        rscode_crops_dir,
        skip_render,
        strict_live,
    })?;
    println!(
        "xtask visual-audit OK: {}/{} live-Electron exact -> {} ({})",
        outcome.live_exact_passed,
        outcome.total_cells,
        outcome.summary_path.display(),
        outcome.report_path.display()
    );
    Ok(())
}

fn cmd_cua_pair(args: &[String]) -> Result<()> {
    let workspace_root = workspace_root_from_env();
    let mut out_dir = workspace_root.join("target").join("cua-pair");
    let mut rscode_bin = None;
    let mut vscode_bin = None;
    let mut smoke = false;
    let mut modes = Vec::new();
    let mut frames = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--smoke" => smoke = true,
            "--modes" => {
                modes = next_val(args, &mut i, "--modes")?
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
            }
            "--frames" => {
                frames = next_val(args, &mut i, "--frames")?
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
            }
            "--out-dir" => out_dir = PathBuf::from(next_val(args, &mut i, "--out-dir")?),
            "--rscode-bin" => rscode_bin = Some(PathBuf::from(next_val(args, &mut i, "--rscode-bin")?)),
            "--vscode-bin" => vscode_bin = Some(PathBuf::from(next_val(args, &mut i, "--vscode-bin")?)),
            other => bail!("unknown flag `{other}` for cua-pair\n\n{USAGE}"),
        }
        i += 1;
    }

    let outcome = run_cua_pair(&CuaPairOptions {
        workspace_root,
        out_dir,
        rscode_bin,
        vscode_bin,
        smoke,
        modes,
        frames,
    })
    .map_err(anyhow::Error::msg)?;
    println!(
        "xtask cua-pair OK: {} frame(s) -> {} (ax_trusted={}, post_mode={})",
        outcome.manifest.frames.len(),
        outcome.manifest_path.display(),
        outcome.manifest.driver_ax_trusted,
        outcome.manifest.event_post_mode,
    );
    for fr in &outcome.manifest.frames {
        let top = fr
            .clusters
            .first()
            .map(|c| {
                let sel = c
                    .dom_hints
                    .first()
                    .map_or("none", |h| h.node_key.as_str());
                format!(
                    "top=({},{} {}x{}, {} px, {})",
                    c.bbox.x, c.bbox.y, c.bbox.width, c.bbox.height, c.mismatch_pixels, sel
                )
            })
            .unwrap_or_else(|| "top=none".to_owned());
        println!(
            "  [{}/{}] diff={:.2}% ({} px), clusters={}, vscode={}x{}@{}x, rscode={}x{}@{}x, {}",
            fr.mode,
            fr.frame_id,
            fr.mismatch_ratio * 100.0,
            fr.total_mismatch_pixels,
            fr.clusters.len(),
            fr.vscode_capture.pixel_width,
            fr.vscode_capture.pixel_height,
            fr.vscode_capture.backing_scale,
            fr.rscode_capture.pixel_width,
            fr.rscode_capture.pixel_height,
            fr.rscode_capture.backing_scale,
            top
        );
    }
    Ok(())
}

fn cmd_pixel_check(args: &[String]) -> Result<()> {
    let mut golden_path: Option<PathBuf> = None;
    let mut actual_path: Option<PathBuf> = None;
    let mut glyph_boxes_path: Option<PathBuf> = None;
    let mut heatmap_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--golden" => golden_path = Some(PathBuf::from(next_val(args, &mut i, "--golden")?)),
            "--actual" => actual_path = Some(PathBuf::from(next_val(args, &mut i, "--actual")?)),
            "--glyph-boxes" => {
                glyph_boxes_path = Some(PathBuf::from(next_val(args, &mut i, "--glyph-boxes")?));
            }
            "--heatmap" => heatmap_path = Some(PathBuf::from(next_val(args, &mut i, "--heatmap")?)),
            other => bail!("unknown flag `{other}` for pixel-check\n\n{USAGE}"),
        }
        i += 1;
    }

    let golden_path = golden_path.ok_or_else(|| anyhow::anyhow!("missing required --golden <PNG>"))?;
    let actual_path = actual_path.ok_or_else(|| anyhow::anyhow!("missing required --actual <PNG>"))?;
    let golden = xtask::visual_audit::png_codec::RgbImage::load_png(&golden_path)
        .map_err(anyhow::Error::msg)?;
    let actual = xtask::visual_audit::png_codec::RgbImage::load_png(&actual_path)
        .map_err(anyhow::Error::msg)?;
    let glyph_boxes = match glyph_boxes_path {
        Some(p) => {
            let raw = fs::read_to_string(&p)
                .with_context(|| format!("failed reading `{}`", p.display()))?;
            let val: serde_json::Value = serde_json::from_str(&raw)
                .with_context(|| format!("failed parsing `{}`", p.display()))?;
            xtask::parse_glyph_boxes(&val)
        }
        None => Vec::new(),
    };
    let g_view = xtask::visual_audit::dual_audit::RgbView {
        width: golden.width,
        height: golden.height,
        data: &golden.data,
    };
    let a_view = xtask::visual_audit::dual_audit::RgbView {
        width: actual.width,
        height: actual.height,
        data: &actual.data,
    };
    let metrics = xtask::pixel_check_full_window(g_view, a_view, &glyph_boxes);
    if !metrics.passed
        && let Some(hm_path) = heatmap_path
    {
        let hm = xtask::render_diff_heatmap(&golden, &actual, &glyph_boxes);
        hm.save_png(&hm_path).map_err(anyhow::Error::msg)?;
    }
    if !metrics.passed {
        bail!(
            "xtask pixel-check FAILED ({:.4}% diff, {}/{} px): {}",
            metrics.structural_diff_ratio * 100.0,
            metrics.structural_diff_pixels,
            metrics.structural_total_pixels,
            metrics.failure_reasons.join("; ")
        );
    }
    println!(
        "xtask pixel-check OK: {}x{} ({:.4}% diff, {}/{} px)",
        golden.width,
        golden.height,
        metrics.structural_diff_ratio * 100.0,
        metrics.structural_diff_pixels,
        metrics.structural_total_pixels
    );
    Ok(())
}

fn cmd_extract_dom_spec(args: &[String]) -> Result<()> {
    let workspace_root = workspace_root_from_env();
    let mut spec_path = None;
    let mut verify = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--verify" => verify = true,
            "--spec" => spec_path = Some(PathBuf::from(next_val(args, &mut i, "--spec")?)),
            other => bail!("unknown flag `{other}` for extract-dom-spec\n\n{USAGE}"),
        }
        i += 1;
    }

    let outcome = run_extract_dom_spec(&ExtractDomSpecOptions {
        workspace_root,
        spec_path,
        verify,
    })?;
    println!(
        "xtask extract-dom-spec (--verify) OK: {} (vscode={}, electron={}, {} modes, {} crops SHA-256 verified)",
        outcome.spec_path.display(),
        outcome.vscode_version,
        outcome.electron_version,
        outcome.mode_count,
        outcome.crop_count,
    );
    Ok(())
}

fn cmd_nls_audit(args: &[String]) -> Result<()> {
    let workspace_root = workspace_root_from_env();
    let mut pack_dir = None;
    let mut vscode_nls_dir = None;
    let mut min_coverage = DEFAULT_MIN_NLS_COVERAGE;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--pack-dir" => pack_dir = Some(PathBuf::from(next_val(args, &mut i, "--pack-dir")?)),
            "--vscode-nls-dir" => {
                vscode_nls_dir = Some(PathBuf::from(next_val(args, &mut i, "--vscode-nls-dir")?))
            }
            "--min-coverage" => {
                let raw = next_val(args, &mut i, "--min-coverage")?;
                min_coverage = raw
                    .parse::<f64>()
                    .with_context(|| format!("invalid --min-coverage value `{raw}`"))?;
            }
            other => bail!("unknown flag `{other}` for nls-audit\n\n{USAGE}"),
        }
        i += 1;
    }

    let outcome = run_nls_audit(&NlsAuditOptions {
        workspace_root,
        pack_dir,
        vscode_nls_dir,
        min_coverage,
    })?;
    println!(
        "xtask nls-audit OK: binding={:.1}% (commands={}/{}, menubar={}/{}, context_menus={}/{}, unreferenced=0, unique_keys={})",
        outcome.binding_coverage_pct,
        outcome.bound_commands,
        outcome.total_commands,
        outcome.bound_menubar_items,
        outcome.total_menubar_items,
        outcome.bound_context_menu_items,
        outcome.total_context_menu_items,
        outcome.unique_nls_keys,
    );
    if let (Some(hits), Some(pct)) = (outcome.pack_hits, outcome.pack_hit_pct) {
        println!(
            "xtask nls-audit pack hit-rate: {:.1}% ({}/{}, misses={})",
            pct,
            hits,
            outcome.unique_nls_keys,
            outcome.pack_misses.len(),
        );
        for miss in &outcome.pack_misses {
            println!("  miss: {} :: {} ({:?})", miss.module, miss.key, miss.default_en);
        }
    }
    if let Some(hits) = outcome.vscode_nls_hits {
        println!(
            "xtask nls-audit vscode-nls-dir hits: {}/{}",
            hits, outcome.unique_nls_keys
        );
    }
    Ok(())
}

fn cmd_ledger_check(args: &[String]) -> Result<()> {
    let workspace_root = workspace_root_from_env();
    let mut ledger_path = None;
    let mut min_units = MIN_LEDGER_UNITS;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--ledger" => ledger_path = Some(PathBuf::from(next_val(args, &mut i, "--ledger")?)),
            "--min-units" => {
                let raw = next_val(args, &mut i, "--min-units")?;
                min_units = raw
                    .parse::<usize>()
                    .with_context(|| format!("invalid --min-units value `{raw}`"))?;
            }
            other => bail!("unknown flag `{other}` for ledger-check\n\n{USAGE}"),
        }
        i += 1;
    }

    let outcome = run_ledger_check(&LedgerCheckOptions {
        workspace_root,
        ledger_path,
        min_units,
    })?;
    println!(
        "xtask ledger-check OK: {} unique units (verified_1_to_1={}, pure_cpu_semantic_equivalent={}, excluded_by_adr={}, open_gap={}, indexed_tests={})",
        outcome.total_units,
        outcome.verified_1_to_1,
        outcome.pure_cpu_semantic_equivalent,
        outcome.excluded_by_adr,
        outcome.open_gap,
        outcome.indexed_test_fns,
    );
    let area_summary = outcome
        .area_counts
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(", ");
    println!("xtask ledger-check areas: {area_summary}");
    Ok(())
}

fn cmd_vscode_src_check(args: &[String]) -> Result<()> {
    let workspace_root = workspace_root_from_env();
    let (mut vscode_src, mut out_path, mut i) = (None, None, 0);
    while i < args.len() {
        match args[i].as_str() {
            "--vscode-src" => vscode_src = Some(PathBuf::from(next_val(args, &mut i, "--vscode-src")?)),
            "--out" => out_path = Some(PathBuf::from(next_val(args, &mut i, "--out")?)),
            other => bail!("unknown flag `{other}` for vscode-src-check\n\n{USAGE}"),
        }
        i += 1;
    }
    let (report, written) = run_vscode_src_check(&VscodeSrcCheckOptions {
        workspace_root, vscode_src, out_path,
    })?;
    println!(
        "xtask vscode-src-check OK: v{} (MIT, read_only={}, anchors={}/{}, css_metrics={}, tokens={}, ledger={}/{}) -> {}",
        report.vscode_version, report.src_vs_read_only,
        report.anchors_checked - report.anchors_broken, report.anchors_checked,
        report.total_css_metrics_extracted, report.total_color_tokens_indexed,
        report.ledger.resolved_units, report.ledger.total_units, written.display(),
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
