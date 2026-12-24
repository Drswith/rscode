---
name: clean-room-gatekeeper
description: Enforce Apache-2.0 clean-room licensing, zero GPU/WebView crate bans, Winc v0.1.970 ceiling, pure-Rust M7/M9 extension dependencies, and cross-platform path safety.
---

# Clean-Room Compliance & Dependency Gatekeeper Skill

Use this skill before adding or updating any Cargo dependency, porting reference algorithms, handling `.vsix` / Open VSX endpoints, or spawning external child processes.

## 1. Six Reference Baselines & Hard Legal Boundaries

- **`B1` `DEEIX-AI/cpui`**: Strictly pin `=0.4.3` (`Apache-2.0`; `cpui-test` includes `OFL-1.1` fonts). Never use `0.4.1`/`0.4.2` (contained experimental Windows D3D11/DXGI code removed in `0.4.3`).
- **`B2` `DEEIX-AI/Winc`**: Strictly freeze at `v0.1.970` (`b16b8282d8cbdbe6b7a2ec3e5e1d893231bf9fdf`, `Apache-2.0`), headless modules only. **Never** view or port `PR #634` (`v0.2.0`) or later (`GPL-3.0-or-later`, including Winc's `0.2.441` LSP, `0.3.539` plugins, and `0.3.978` debugger).
- **`B4` `Code - OSS` (`microsoft/vscode` `1.151.1`, `MIT`)**: Use original `rscode` branding/icons. **Permanently block `marketplace.visualstudio.com`** in code and config; online `.vsix` discovery/downloads must target **`open-vsx.org`** only.
- **`NOTICE` Maintenance**: Whenever adding static assets (e.g., `codicon.ttf` `CC-BY-4.0`, `MIT` theme/icon JSONs) or permissive third-party notice obligations, update root `NOTICE` in the same change.

## 2. Approved Pure-Rust Stack for Upcoming Milestones (`M6–M9`)

- **Git SCM (`M5`)**: Background `git` porcelain v2 subprocesses (`#![forbid(unsafe_code)]`) — **never** C `git2` / `libgit2-sys`.
- **Dual-Track Syntax & `.vsix` (`M7`)**: Pure-Rust `zip` + `serde_json` for declarative `.vsix` `contributes`; `syntect` configured strictly as `default-features = false, features = ["default-fancy"]` (`MIT` pure-Rust `fancy-regex`) — **never** enable `syntect`'s default `onig` C FFI feature.
- **3-Tier Plugin Host (`M9`)**: Pure-Rust WebAssembly interpreter `wasmi` (`MIT OR Apache-2.0`, `~400 KB`, capability sandbox + Fuel trap quota) — **never** pull `wasmtime` / Cranelift JIT (`15 MB+`). Optional `rquickjs` (`js-macro` feature) stays off by default.

## 3. Cross-Platform Editor Pitfalls Checklist

- **`ropey` Line Semantics**: Keep `ropey = { ..., features = ["simd", "cr_lines"] }` (no `unicode_lines`) so buffer line numbers align 1:1 with `rustc`, `git`, `rg`, and LSP diagnostics.
- **Windows `\\?\` Extended Path Prefix**: Avoid passing raw `std::fs::canonicalize` output (`\\?\C:\...`) directly to `git`, `rust-analyzer`, or task subprocesses on Windows; normalize/strip the verbatim prefix first.

## 4. Mandatory Compliance Verification

```sh
./scripts/guardrails.sh
mise exec -- cargo deny check licenses bans
mise exec -- cargo test -p rscode-workspace --test architecture_dag_gate
```
