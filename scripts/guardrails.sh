#!/bin/sh
# Fast zero-Cargo structural, architectural, and hygiene guardrails for Drswith/rscode (V4.0 / ADR-0014).
# Combines file-size downward ratchet, folder-shape check, crate DAG/#![forbid(unsafe_code)] boundary scan,
# 18-widget raw cpui wrapper ban, declarative ref-table check, coordinator ADR lock, and privacy/marketplace compliance.
#
# Usage:
#   ./scripts/guardrails.sh                     # validate all guardrails
#   ./scripts/guardrails.sh --update-exceptions # ratchet file-size-exceptions.txt ceilings downward

set -eu

REPO_ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
export REPO_ROOT
MODE="${1:-check}"
export MODE

python3 - << 'EOF'
import collections
import hashlib
import json
import os
import pathlib
import re
import sys

root = pathlib.Path(os.environ["REPO_ROOT"])
mode = os.environ["MODE"]
exceptions_path = root / "scripts" / "file-size-exceptions.txt"

WARN_PROD_LINES = 600
MAX_PROD_LINES = 1200
WARN_TEST_LINES = 1100
WARN_DIR_FILES = 40
MAX_DIR_FILES = 60

SYNTHETIC_TEST_USERS = {
    "dev",
    "alice",
    "bob",
    "test",
    "user",
    "example",
    "My Name",
    "My%20Name",
}

MAC_USER_RE = re.compile(r'/Users/([^/"\'\s\\]+)')
WIN_USER_RE = re.compile(r'[A-Za-z]:(?:\\|/)+Users(?:\\|/)+([^\\/"\']+)')
BANNED_CPUI_MULTILINE_RE = re.compile(
    r'(?:\bui\s*\.\s*(context_menu|menu_bar|tabs|select|checkbox|text_input|button|breadcrumb|kbd|tooltip|tooltip_with|scroll|badge|resizable|menu_item|menu_separator)\s*\(|\.\s*(text_input|scroll|shadow_lg|shadow_md)\s*\()'
)

errors = []
warnings = []

# Load downward-only exceptions table
exceptions = {}
header_comments = []
if exceptions_path.is_file():
    for raw in exceptions_path.read_text(encoding="utf-8").splitlines():
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            if raw.startswith("#"):
                header_comments.append(raw)
            continue
        parts = stripped.split()
        if len(parts) != 2 or not parts[1].isdigit():
            errors.append(f"Invalid line in scripts/file-size-exceptions.txt: {raw!r}")
            continue
        exceptions[parts[0]] = int(parts[1])

def split_prod_line_count(lines):
    prod = 0
    for line in lines:
        if line.strip().startswith("#[cfg(test)]"):
            break
        prod += 1
    return prod

crates_dir = root / "crates"
dir_prod_files = collections.defaultdict(list)
observed_prod = {}

# 1. Scan all .rs files under crates/
for rs_path in sorted(crates_dir.rglob("*.rs")):
    rel = rs_path.relative_to(root).as_posix()
    text = rs_path.read_text(encoding="utf-8", errors="replace")
    lines = text.splitlines()
    total_lines = len(lines)
    is_test_file = "/tests/" in f"/{rel}" or rel.endswith("_tests.rs")
    prod_boundary = 0 if is_test_file else split_prod_line_count(lines)

    prod_code_lines = []
    for idx, line in enumerate(lines, 1):
        in_test_zone = is_test_file or idx > prod_boundary
        code_only = line.split("//", 1)[0].strip()
        if not in_test_zone:
            prod_code_lines.append(line.split("//", 1)[0])

        # Wildcard crate import ban
        if "use crate::*;" in code_only:
            errors.append(f"{rel}:{idx}: forbidden wildcard `use crate::*;`")

        # Privacy & local-machine path leak scan
        if "/private/var/" in line:
            errors.append(f"{rel}:{idx}: leaked `/private/var/` machine-local path in source")

        for m in MAC_USER_RE.finditer(line):
            uname = m.group(1)
            if not (in_test_zone and uname in SYNTHETIC_TEST_USERS):
                errors.append(f"{rel}:{idx}: leaked `/Users/{uname}` machine-local path in source")

        for m in WIN_USER_RE.finditer(line):
            uname = m.group(1)
            if not (in_test_zone and uname in SYNTHETIC_TEST_USERS):
                errors.append(f"{rel}:{idx}: leaked `Users\\{uname}` machine-local path in source")

        # Marketplace ToS compliance ban in production code
        if not in_test_zone and "marketplace.visualstudio.com" in line:
            errors.append(
                f"{rel}:{idx}: forbidden `marketplace.visualstudio.com` reference in production code (ADR-0002 allows open-vsx.org only)"
            )

        # ADR-0005 / ADR-0006 / ADR-0008 / ADR-0014: 18-widget zero-tolerance cpui visual wrapper ban.
        if not in_test_zone and rel.startswith("crates/rscode-workbench/src/"):
            in_vsc_ui = rel.startswith("crates/rscode-workbench/src/vsc_ui/")
            is_text_input_prim = rel == "crates/rscode-workbench/src/vsc_ui/text_input.rs"
            is_scroll_area_prim = rel == "crates/rscode-workbench/src/vsc_ui/scroll_area.rs"
            for banned_call in (
                "ui.context_menu(",
                "ui.menu_bar(",
                "ui.tabs(",
                "ui.select(",
                "ui.checkbox(",
                "ui.button(",
                "ui.breadcrumb(",
                "ui.kbd(",
                "ui.tooltip(",
                "ui.tooltip_with(",
                "ui.badge(",
                "ui.resizable(",
                "ui.menu_item(",
                "ui.menu_separator(",
                ".shadow_lg(",
                ".shadow_md(",
            ):
                if banned_call in code_only:
                    errors.append(
                        f"{rel}:{idx}: forbidden raw `{banned_call}` (use `vsc_ui` locked primitives per ADR-0014)"
                    )
            if not is_text_input_prim:
                for banned_input in ("ui.text_input(", ".text_input("):
                    if banned_input in code_only:
                        scope_msg = (
                            "inside `vsc_ui/` (only `vsc_ui/text_input.rs` may wrap unframed `.text_input(`)"
                            if in_vsc_ui
                            else "outside `crates/rscode-workbench/src/vsc_ui/text_input.rs`"
                        )
                        errors.append(
                            f"{rel}:{idx}: forbidden raw `{banned_input}` {scope_msg} (use `VscTextInput`)"
                        )
            if not is_scroll_area_prim and "ui.scroll(" in code_only:
                errors.append(
                    f"{rel}:{idx}: forbidden raw `ui.scroll(` outside `crates/rscode-workbench/src/vsc_ui/scroll_area.rs` (use `VscScrollArea`)"
                )

        # Statically ban IsolatedWidgetApp mock harnesses in workbench tests.
        if is_test_file and rel.startswith("crates/rscode-workbench/tests/") and "IsolatedWidgetApp" in code_only:
            errors.append(
                f"{rel}:{idx}: forbidden `IsolatedWidgetApp` mock harness (must drive real `WorkbenchApp`)"
            )

    # Multiline regex ban catches line-wrapped `ui\n    .scroll(` etc.
    if not is_test_file and rel.startswith("crates/rscode-workbench/src/"):
        is_text_input_prim = rel == "crates/rscode-workbench/src/vsc_ui/text_input.rs"
        is_scroll_area_prim = rel == "crates/rscode-workbench/src/vsc_ui/scroll_area.rs"
        prod_text = "\n".join(prod_code_lines)
        for m in BANNED_CPUI_MULTILINE_RE.finditer(prod_text):
            kind = m.group(1) or m.group(2)
            if kind == "text_input" and is_text_input_prim:
                continue
            if kind == "scroll" and is_scroll_area_prim:
                continue
            line_no = prod_text[:m.start()].count("\n") + 1
            snippet = " ".join(m.group(0).split())
            errors.append(
                f"{rel}:{line_no}: forbidden multiline/raw `{snippet}` (use `vsc_ui` locked primitives)"
            )

    if is_test_file:
        if total_lines > WARN_TEST_LINES:
            warnings.append(f"{rel}: test file has {total_lines} lines (> {WARN_TEST_LINES})")
        continue

    prod_lines = prod_boundary
    observed_prod[rel] = prod_lines
    dir_prod_files[rs_path.parent.relative_to(root).as_posix()].append(rs_path.name)

    if rel in exceptions:
        ceiling = exceptions[rel]
        if prod_lines > ceiling:
            errors.append(
                f"{rel}: {prod_lines} production lines exceeds downward-ratchet ceiling {ceiling} (decompose into submodules instead of growing)"
            )
    else:
        if prod_lines > MAX_PROD_LINES:
            errors.append(
                f"{rel}: {prod_lines} production lines exceeds hard cap {MAX_PROD_LINES} (split into focused submodules)"
            )
        elif prod_lines > WARN_PROD_LINES:
            warnings.append(
                f"{rel}: {prod_lines} production lines (> {WARN_PROD_LINES} soft target)"
            )

# Optional downward-only ratchet update
if mode == "--update-exceptions":
    new_entries = []
    for rel, old_ceiling in sorted(exceptions.items()):
        cur = observed_prod.get(rel)
        if cur is None or cur <= MAX_PROD_LINES:
            print(f"[ratchet] graduated {rel} (now {cur} <= {MAX_PROD_LINES})")
            continue
        new_ceiling = min(old_ceiling, cur)
        if new_ceiling < old_ceiling:
            print(f"[ratchet] tightened {rel}: {old_ceiling} -> {new_ceiling}")
        new_entries.append((rel, new_ceiling))
    out_lines = header_comments or ["# Grandfathered production line-count ceilings (downward-only)."]
    for rel, ceil in new_entries:
        out_lines.append(f"{rel} {ceil}")
    exceptions_path.write_text("\n".join(out_lines) + "\n", encoding="utf-8")
    sys.exit(0)
elif mode != "check":
    print(f"Unknown argument: {mode} (expected no args or --update-exceptions)", file=sys.stderr)
    sys.exit(2)

# 2. Folder-shape check (breadth + prefix-family accumulation)
for dir_rel, names in sorted(dir_prod_files.items()):
    count = len(names)
    if count > MAX_DIR_FILES:
        errors.append(f"{dir_rel}: contains {count} source files (> {MAX_DIR_FILES} hard cap)")
    elif count > WARN_DIR_FILES:
        warnings.append(f"{dir_rel}: contains {count} source files (> {WARN_DIR_FILES} soft warn)")

    stems = {n[:-3] for n in names if n.endswith(".rs") and n not in ("lib.rs", "main.rs", "mod.rs")}
    prefix_groups = collections.defaultdict(list)
    for stem in sorted(stems):
        if "_" in stem:
            prefix = stem.split("_", 1)[0]
            prefix_groups[prefix].append(stem)
    for prefix, group in sorted(prefix_groups.items()):
        has_base = prefix in stems or (root / dir_rel / prefix).is_dir()
        if (has_base and len(group) >= 2) or len(group) >= 3:
            joined = ", ".join(f"{s}.rs" for s in group)
            errors.append(
                f"{dir_rel}: prefix family `{prefix}_*.rs` ({joined}) should be grouped under `{dir_rel}/{prefix}/`"
            )

# 3. Crate boundary, cpui isolation, and #![forbid(unsafe_code)] fast check
UI_ALLOWED_CRATES = {"rscode-workbench", "rscode"}
SCOPED_UNSAFE_ALLOWLIST = {
    "rscode-terminal": "/src/pty/",
    "rscode": "/src/macos_menu/",
}

root_cargo = (root / "Cargo.toml").read_text(encoding="utf-8")
for bad_ver in ('cpui = "0.4.1"', 'cpui = "=0.4.1"', 'cpui = "0.4.2"', 'cpui = "=0.4.2"'):
    if bad_ver in root_cargo:
        errors.append(f"Cargo.toml: forbidden DXGI cpui version `{bad_ver}` (must stay >= 0.4.3 pure-CPU)")

for manifest_path in sorted(crates_dir.glob("*/Cargo.toml")):
    crate_dir = manifest_path.parent
    crate_name = crate_dir.name
    manifest_text = manifest_path.read_text(encoding="utf-8")

    if crate_name not in UI_ALLOWED_CRATES:
        for ui_dep in ("cpui", "cpui-render", "cpui-desktop", "cpui-icons"):
            if re.search(rf"(?m)^\s*{re.escape(ui_dep)}\b", manifest_text):
                errors.append(f"crates/{crate_name}/Cargo.toml: headless crate must not depend on `{ui_dep}`")

    entry_rs = crate_dir / "src" / "lib.rs"
    if not entry_rs.is_file():
        entry_rs = crate_dir / "src" / "main.rs"
    if entry_rs.is_file():
        entry_text = entry_rs.read_text(encoding="utf-8")
        allowed_subdir = SCOPED_UNSAFE_ALLOWLIST.get(crate_name)
        if allowed_subdir is None:
            if "#![forbid(unsafe_code)]" not in entry_text:
                errors.append(f"{entry_rs.relative_to(root)}: missing `#![forbid(unsafe_code)]`")
        else:
            if crate_name == "rscode" and "#![deny(unsafe_code)]" not in entry_text:
                errors.append(f"{entry_rs.relative_to(root)}: expected `#![deny(unsafe_code)]`")
            for rs_file in sorted((crate_dir / "src").rglob("*.rs")):
                rs_rel = rs_file.relative_to(root).as_posix()
                if allowed_subdir not in rs_rel:
                    rs_text = rs_file.read_text(encoding="utf-8")
                    if re.search(r"\bunsafe\s*(\\{|fn|impl|trait)", rs_text) or "allow(unsafe_code)" in rs_text:
                        errors.append(f"{rs_rel}: `unsafe` in {crate_name} must stay isolated inside `{allowed_subdir.strip('/')}`")

# 4. Skinless primitive invariants: unframed VscTextInput & Scrollbar::Never VscScrollArea
text_input_prim = root / "crates" / "rscode-workbench" / "src" / "vsc_ui" / "text_input.rs"
if not text_input_prim.is_file():
    errors.append("Missing required primitive: crates/rscode-workbench/src/vsc_ui/text_input.rs")
else:
    ti_code = "\n".join(
        line.split("//", 1)[0]
        for line in text_input_prim.read_text(encoding="utf-8", errors="replace").splitlines()
    )
    if ".unframed()" not in ti_code:
        errors.append(
            "crates/rscode-workbench/src/vsc_ui/text_input.rs: must call `.unframed()` on wrapped `ui.text_input(`"
        )

scroll_area_prim = root / "crates" / "rscode-workbench" / "src" / "vsc_ui" / "scroll_area.rs"
if not scroll_area_prim.is_file():
    errors.append("Missing required primitive: crates/rscode-workbench/src/vsc_ui/scroll_area.rs")
else:
    sa_code = "\n".join(
        line.split("//", 1)[0]
        for line in scroll_area_prim.read_text(encoding="utf-8", errors="replace").splitlines()
    )
    if "Scrollbar::Never" not in sa_code:
        errors.append(
            "crates/rscode-workbench/src/vsc_ui/scroll_area.rs: must pass `Scrollbar::Never` on wrapped `ui.scroll(`"
        )

# 4b. Declarative VS Code menu/command/setting reference tables (zero Electron runtime needed)
REQUIRED_DECLARATIVE_REFS = (
    "specs/vscode-1.151.1-ref/ref-menus.json",
    "specs/vscode-1.151.1-ref/ref-commands-and-keys.json",
    "specs/vscode-1.151.1-ref/ref-core-settings.json",
)
for req_json in REQUIRED_DECLARATIVE_REFS:
    json_abs = root / req_json
    if not json_abs.is_file():
        errors.append(f"Missing declarative VS Code reference table: {req_json}")

# 5. Required root compliance & architecture files
for req in (
    "LICENSE",
    "NOTICE",
    "deny.toml",
    "AGENTS.md",
    "CLAUDE.md",
    "docs/ARCHITECTURE.md",
    "docs/ADR-0001-pure-cpu-and-clean-room-baselines.md",
    "docs/ADR-0002-declarative-vsix-and-three-tier-plugin-architecture.md",
    "docs/ADR-0003-cross-platform-desktop-packaging-and-release-pipeline.md",
    "docs/ADR-0004-v2-1-modern-ui-settings-layout-and-context-ux.md",
    "docs/ADR-0005-zero-rework-1-to-1-ui-menubar-notifications-and-multi-root.md",
    "docs/ADR-0006-v2-9-anti-cheat-live-electron-truth-zero-cpui-skin-and-visual-diff-gate.md",
    "docs/ADR-0007-v3-0-openvsx-nls-language-packs-coverage-ledger-and-vscode-import.md",
    "docs/ADR-0008-v3-1-18-widget-cpui-skin-ban-42-frame-ui-pair-and-unmasked-pixel-gate.md",
    "docs/ADR-0009-v3-2-ban-self-baseline-full-activity-panels-true-split-terminal-and-180-frame-live-gate.md",
    "docs/ADR-0010-v3-3-pixel-margins-spacing-and-modal-micro-typography-parity.md",
    "docs/ADR-0011-v3-4-vscode-src-direct-porting-macos-cua-pair-auto-diff-and-immutable-gate-lock.md",
    "docs/ADR-0012-v3-5-144-crop-zero-blindspot-hard-gate-dom-geometry-contract-and-full-workbench-1to1-parity.md",
    "docs/ADR-0013-v3-6-honest-cross-engine-baseline-and-nine-deterministic-desktop-fixes.md",
    "docs/ADR-0014-v4-0-modern-pill-defragilization-free-layout-matrix-and-honest-feature-freeze.md",
):
    if not (root / req).is_file():
        errors.append(f"Missing required repository artifact: {req}")

# 5b. Coordinator-frozen ADR SHA-256 checks (execution agents must not alter locked ADRs)
LOCKED_ADRS = (
    (
        "docs/ADR-0012-v3-5-144-crop-zero-blindspot-hard-gate-dom-geometry-contract-and-full-workbench-1to1-parity.md",
        "f8385237f1d616c904eadfa5a8d89d1e66a7ae4451caab5c0eea65139205d67a",
    ),
    (
        "docs/ADR-0013-v3-6-honest-cross-engine-baseline-and-nine-deterministic-desktop-fixes.md",
        "f468bc48324eca1e6bc350408b35beaac0717c98b67c45529c571e0b7643c470",
    ),
    (
        "docs/ADR-0014-v4-0-modern-pill-defragilization-free-layout-matrix-and-honest-feature-freeze.md",
        "18b370ace0d1570c51a38e4aaaccceed29a284c0af9f1821ceb521c03f7fde0d",
    ),
)
for adr_rel, expected_sha in LOCKED_ADRS:
    adr_abs = root / adr_rel
    if adr_abs.is_file():
        actual_sha = hashlib.sha256(adr_abs.read_bytes()).hexdigest()
        if actual_sha != expected_sha:
            errors.append(
                f"Coordinator-locked specification modified: {adr_rel} (disk={actual_sha} expected={expected_sha}; execution agents are forbidden from editing locked ADRs)"
            )

for w in warnings:
    print(f"WARN: {w}")

if errors:
    for e in errors:
        print(f"ERROR: {e}", file=sys.stderr)
    print(f"\nguardrails FAILED with {len(errors)} error(s) and {len(warnings)} warning(s).", file=sys.stderr)
    sys.exit(1)

print(f"guardrails OK ({len(observed_prod)} production .rs files checked, {len(warnings)} soft warning(s), 0 errors).")
EOF
