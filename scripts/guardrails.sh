#!/bin/sh
# Fast zero-Cargo structural, architectural, and hygiene guardrails for Drswith/rscode.
# Combines file-size downward ratchet, folder-shape check, crate DAG/#![forbid(unsafe_code)] boundary scan,
# and public-repo privacy / marketplace compliance checks.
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

        # ADR-0005 / ADR-0006 / ADR-0008 Decision A: 18-widget zero-tolerance cpui visual wrapper ban.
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
                        f"{rel}:{idx}: forbidden raw `{banned_call}` (use `vsc_ui` locked primitives per ADR-0005/ADR-0006/ADR-0008)"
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
                            f"{rel}:{idx}: forbidden raw `{banned_input}` {scope_msg} (use `VscTextInput` per ADR-0006 Hard Lock 3B)"
                        )
            if not is_scroll_area_prim and "ui.scroll(" in code_only:
                errors.append(
                    f"{rel}:{idx}: forbidden raw `ui.scroll(` outside `crates/rscode-workbench/src/vsc_ui/scroll_area.rs` (use `VscScrollArea` per ADR-0008 Decision A)"
                )

        # ADR-0008 Decision A: statically ban IsolatedWidgetApp mock harnesses in workbench tests.
        if is_test_file and rel.startswith("crates/rscode-workbench/tests/") and "IsolatedWidgetApp" in code_only:
            errors.append(
                f"{rel}:{idx}: forbidden `IsolatedWidgetApp` mock harness (must drive real `WorkbenchApp` per ADR-0008 Decision A)"
            )

        # ADR-0008 Decision D: statically ban smear-masking helpers across crates/.
        for banned_mask in ("glyph_interior_mask", "apply_local_bg_fill"):
            if banned_mask in code_only:
                errors.append(
                    f"{rel}:{idx}: forbidden smear-masking helper `{banned_mask}` (unmasked dual audit required per ADR-0008 Decision D)"
                )

        # ADR-0011 Decision B: statically ban h.app.* backdoors and full-width row masks in parity gates.
        if rel in (
            "crates/rscode-workbench/tests/m21_fullwindow_live_gate.rs",
            "crates/rscode-workbench/tests/vsc_ui_pair_parity_gate.rs",
        ):
            for banned_tok in (
                "seed_mock_",
                '"editor-line"',
                '"term-line"',
                "notifications.push(",
                "drag_terminal_split_sash(",
                "explorer_panes.set_expanded(",
                "tabs.swap(",
                "close_preferences_modal(",
            ):
                if banned_tok in code_only:
                    errors.append(
                        f"{rel}:{idx}: forbidden parity-gate backdoor/mask `{banned_tok}` (ADR-0011 Decision B)"
                    )
            if re.search(r"\bh\.app(?:\.[a-zA-Z0-9_]+)+\s*(?:=|\+=|-=)(?!=)", code_only):
                errors.append(
                    f"{rel}:{idx}: forbidden direct `h.app.<field> =` state injection in parity gate (drive real UI events per ADR-0011 Decision B)"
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
                f"{rel}:{line_no}: forbidden multiline/raw `{snippet}` (use `vsc_ui` locked primitives per ADR-0005/ADR-0006/ADR-0008)"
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
                    if re.search(r"\bunsafe\s*(\{|fn|impl|trait)", rs_text) or "allow(unsafe_code)" in rs_text:
                        errors.append(f"{rs_rel}: `unsafe` in {crate_name} must stay isolated inside `{allowed_subdir.strip('/')}`")

# 4. ADR-0006 Hard Lock 1 & 3B / ADR-0008 Decision A: live Electron DOM truth, unframed text input & Scrollbar::Never checks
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
            "crates/rscode-workbench/src/vsc_ui/text_input.rs: must call `.unframed()` on wrapped `ui.text_input(` (ADR-0006 Hard Lock 3B)"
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
            "crates/rscode-workbench/src/vsc_ui/scroll_area.rs: must pass `Scrollbar::Never` on wrapped `ui.scroll(` (ADR-0008 Decision A)"
        )

import hashlib
import json

xtask_src = root / "crates" / "xtask" / "src"
for rs_file in sorted(xtask_src.rglob("*.rs")):
    rs_rel = rs_file.relative_to(root).as_posix()
    for idx, line in enumerate(rs_file.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
        code_only = line.split("//", 1)[0]
        if "build_canonical_spec" in code_only:
            errors.append(
                f"{rs_rel}:{idx}: forbidden synthetic `build_canonical_spec` inside crates/xtask/src/ (ADR-0006 Hard Lock 1)"
            )

live_spec_path = root / "specs" / "vscode-1.151.1-live-dom.json"
REQUIRED_MODES = ("dark_2026_modern", "light_2026_modern", "dark_modern_classic")
REQUIRED_REGIONS = (
    "titlebar_command_center_idle",
    "titlebar_command_center_hover",
    "titlebar_layout_controls",
    "activity_bar_idle_and_hover",
    "floating_context_menu_open_and_hover",
    "quick_input_command_palette",
    "explorer_tree_and_pane_headers",
    "editor_tabs_modern_and_classic",
    "editor_breadcrumbs_bar",
    "editor_find_widget",
    "panel_tab_bar_and_terminal_list",
    "search_and_extensions_sidebar_inputs",
    "status_bar_idle_and_hover",
    "keybindings_editor_rows_and_kbd",
    "notification_toast_card",
    "hover_tooltip_card",
)
if not live_spec_path.is_file():
    errors.append("Missing required live Electron DOM spec: specs/vscode-1.151.1-live-dom.json")
else:
    try:
        spec = json.loads(live_spec_path.read_text(encoding="utf-8"))
    except Exception as exc:
        errors.append(f"Invalid JSON in specs/vscode-1.151.1-live-dom.json: {exc}")
        spec = None
    if isinstance(spec, dict):
        if spec.get("capture_engine") != "playwright-electron-live":
            errors.append("specs/vscode-1.151.1-live-dom.json: capture_engine must be 'playwright-electron-live'")
        if spec.get("vscode_version") != "1.151.1":
            errors.append("specs/vscode-1.151.1-live-dom.json: vscode_version must be '1.151.1'")
        if not str(spec.get("electron_version", "")).strip():
            errors.append("specs/vscode-1.151.1-live-dom.json: electron_version must be non-empty")
        modes = spec.get("modes") or {}
        for mode_id in REQUIRED_MODES:
            mode_obj = modes.get(mode_id)
            if not isinstance(mode_obj, dict):
                errors.append(f"specs/vscode-1.151.1-live-dom.json: missing mode '{mode_id}'")
                continue
            regions = mode_obj.get("regions") or {}
            for region_id in REQUIRED_REGIONS:
                reg = regions.get(region_id)
                if not isinstance(reg, dict):
                    errors.append(f"specs/vscode-1.151.1-live-dom.json: missing region '{mode_id}/{region_id}'")
                    continue
                crop_rel = f"specs/golden-crops/{mode_id}/{region_id}.png"
                crop_abs = root / crop_rel
                if not crop_abs.is_file():
                    errors.append(f"Missing golden crop PNG: {crop_rel}")
                    continue
                digest = hashlib.sha256(crop_abs.read_bytes()).hexdigest()
                if digest != reg.get("crop_sha256"):
                    errors.append(
                        f"Golden crop SHA-256 mismatch for {crop_rel}: disk={digest} spec={reg.get('crop_sha256')}"
                    )

# 4b. ADR-0008 Decision B: 126-frame interactive ui-pair manifest & PNG SHA-256 anti-cheat guard
ui_pairs_spec_path = root / "specs" / "vscode-1.151.1-ui-pairs.json"
ui_pairs_script_path = root / "scripts" / "capture-vscode-ui-pairs.mjs"
if not ui_pairs_spec_path.is_file():
    errors.append("Missing required ui-pair manifest: specs/vscode-1.151.1-ui-pairs.json")
elif not ui_pairs_script_path.is_file():
    errors.append("Missing required ui-pair recorder: scripts/capture-vscode-ui-pairs.mjs")
else:
    try:
        ui_spec = json.loads(ui_pairs_spec_path.read_text(encoding="utf-8"))
    except Exception as exc:
        errors.append(f"Invalid JSON in specs/vscode-1.151.1-ui-pairs.json: {exc}")
        ui_spec = None
    if isinstance(ui_spec, dict):
        if ui_spec.get("capture_engine") != "playwright-electron-ui-pair":
            errors.append(
                "specs/vscode-1.151.1-ui-pairs.json: capture_engine must be 'playwright-electron-ui-pair'"
            )
        script_digest = hashlib.sha256(ui_pairs_script_path.read_bytes()).hexdigest()
        if script_digest != ui_spec.get("script_sha256"):
            errors.append(
                f"specs/vscode-1.151.1-ui-pairs.json: script_sha256 mismatch (disk={script_digest} spec={ui_spec.get('script_sha256')})"
            )
        ui_modes = ui_spec.get("modes") or {}
        verified_pair_pngs = 0
        for mode_id in REQUIRED_MODES:
            mode_obj = ui_modes.get(mode_id)
            if not isinstance(mode_obj, dict):
                errors.append(f"specs/vscode-1.151.1-ui-pairs.json: missing mode '{mode_id}'")
                continue
            frames = mode_obj.get("frames") or {}
            if not isinstance(frames, dict) or len(frames) != 48:
                errors.append(
                    f"specs/vscode-1.151.1-ui-pairs.json: mode '{mode_id}' must contain exactly 48 frames (found {len(frames) if isinstance(frames, dict) else 'invalid'})"
                )
                continue
            for frame_id, frame in frames.items():
                if not isinstance(frame, dict):
                    errors.append(
                        f"specs/vscode-1.151.1-ui-pairs.json: invalid frame entry '{mode_id}/{frame_id}'"
                    )
                    continue
                png_rel = frame.get("path", "")
                if not png_rel.startswith(f"specs/ui-pairs/golden/{mode_id}/") or not png_rel.endswith(".png"):
                    errors.append(
                        f"specs/vscode-1.151.1-ui-pairs.json: unexpected PNG path '{png_rel}' for '{mode_id}/{frame_id}'"
                    )
                    continue
                png_abs = root / png_rel
                if not png_abs.is_file():
                    errors.append(f"Missing ui-pair golden PNG: {png_rel}")
                    continue
                png_digest = hashlib.sha256(png_abs.read_bytes()).hexdigest()
                if png_digest != frame.get("sha256"):
                    errors.append(
                        f"ui-pair golden PNG SHA-256 mismatch for {png_rel}: disk={png_digest} spec={frame.get('sha256')}"
                    )
                    continue
                verified_pair_pngs += 1
        if verified_pair_pngs != 144:
            errors.append(
                f"specs/vscode-1.151.1-ui-pairs.json: expected 144 verified golden PNGs (3x48), got {verified_pair_pngs}"
            )

# 4c. ADR-0009 Decision 0: Permanently ban rscode-baseline self-snapshots & verify ref-dump SHA-256 manifest
banned_baseline_dir = root / "specs" / "ui-pairs" / "rscode-baseline"
banned_baseline_manifest = root / "specs" / "ui-pairs" / "rscode-baseline-manifest.json"
if banned_baseline_dir.exists():
    errors.append(
        "Forbidden self-snapshot directory exists: specs/ui-pairs/rscode-baseline/ (permanently banned by ADR-0009 Decision 0)"
    )
if banned_baseline_manifest.exists():
    errors.append(
        "Forbidden self-snapshot manifest exists: specs/ui-pairs/rscode-baseline-manifest.json (permanently banned by ADR-0009 Decision 0)"
    )

BANNED_BASELINE_TOKENS = ("rscode-baseline", "RSCODE_UPDATE_UI_PAIR_BASELINES")
for scan_root_rel in ("crates", "scripts", ".github"):
    scan_root = root / scan_root_rel
    if not scan_root.is_dir():
        continue
    for path in sorted(scan_root.rglob("*")):
        if not path.is_file():
            continue
        rel = path.relative_to(root).as_posix()
        if rel == "scripts/guardrails.sh":
            continue
        if path.suffix.lower() in {".png", ".jpg", ".jpeg", ".wasm", ".ttf", ".otf", ".zip", ".dmg"}:
            continue
        try:
            content = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        for token in BANNED_BASELINE_TOKENS:
            if token in content:
                errors.append(
                    f"{rel}: forbidden `{token}` reference (self-baselines permanently banned by ADR-0009 Decision 0)"
                )

ref_manifest_path = root / "specs" / "vscode-1.151.1-ref" / "manifest.json"
REQUIRED_REF_JSONS = (
    "specs/vscode-1.151.1-ref/ref-dom-boxes.json",
    "specs/vscode-1.151.1-ref/ref-menus.json",
    "specs/vscode-1.151.1-ref/ref-commands-and-keys.json",
    "specs/vscode-1.151.1-ref/ref-core-settings.json",
)
if not ref_manifest_path.is_file():
    errors.append("Missing required ref-dump manifest: specs/vscode-1.151.1-ref/manifest.json (ADR-0009 Decision 0)")
else:
    try:
        ref_manifest = json.loads(ref_manifest_path.read_text(encoding="utf-8"))
    except Exception as exc:
        errors.append(f"Invalid JSON in specs/vscode-1.151.1-ref/manifest.json: {exc}")
        ref_manifest = None
    if isinstance(ref_manifest, dict):
        if ref_manifest.get("vscode_version") != "1.151.1":
            errors.append("specs/vscode-1.151.1-ref/manifest.json: vscode_version must be '1.151.1'")
        scripts_map = ref_manifest.get("scripts") or {}
        files_map = ref_manifest.get("files") or {}
        if not scripts_map:
            errors.append("specs/vscode-1.151.1-ref/manifest.json: scripts SHA-256 map must be non-empty")
        for rel_script, expected_sha in sorted(scripts_map.items()):
            script_abs = root / rel_script
            if not script_abs.is_file():
                errors.append(f"Missing ref-dump script listed in manifest: {rel_script}")
                continue
            disk_sha = hashlib.sha256(script_abs.read_bytes()).hexdigest()
            if disk_sha != expected_sha:
                errors.append(
                    f"ref-dump script SHA-256 mismatch for {rel_script}: disk={disk_sha} manifest={expected_sha}"
                )
        for req_json in REQUIRED_REF_JSONS:
            if req_json not in files_map:
                errors.append(f"specs/vscode-1.151.1-ref/manifest.json: missing required entry '{req_json}'")
        for rel_json, expected_sha in sorted(files_map.items()):
            json_abs = root / rel_json
            if not json_abs.is_file():
                errors.append(f"Missing ref-dump JSON listed in manifest: {rel_json}")
                continue
            disk_sha = hashlib.sha256(json_abs.read_bytes()).hexdigest()
            if disk_sha != expected_sha:
                errors.append(
                    f"ref-dump JSON SHA-256 mismatch for {rel_json}: disk={disk_sha} manifest={expected_sha}"
                )

# 4d. ADR-0011 Decision B: Anti-relaxation monotonic threshold freeze & optional gate-lock.sha256 verifier
dual_audit_path = root / "crates" / "xtask" / "src" / "visual_audit" / "dual_audit.rs"
pixel_check_path = root / "crates" / "xtask" / "src" / "visual_audit" / "pixel_check.rs"
if not dual_audit_path.is_file() or not pixel_check_path.is_file():
    errors.append("Missing required visual audit sources: crates/xtask/src/visual_audit/{dual_audit,pixel_check}.rs")
else:
    da_text = dual_audit_path.read_text(encoding="utf-8")
    pc_text = pixel_check_path.read_text(encoding="utf-8")
    const_limits = [
        (da_text, "dual_audit.rs", "MAX_STRUCTURAL_DIFF_RATIO", 0.005),
        (da_text, "dual_audit.rs", "MAX_STRUCTURAL_CHANNEL_DELTA", 3.0),
        (da_text, "dual_audit.rs", "MAX_CENTROID_DELTA_PX", 1.5),
        (da_text, "dual_audit.rs", "MAX_FG_PEAK_DELTA", 30.0),
        (pc_text, "pixel_check.rs", "MAX_FULLWINDOW_MEDIAN_PCT", 0.5),
    ]
    for src_txt, fname, cname, hard_max in const_limits:
        m = re.search(rf"pub\s+const\s+{cname}\s*:\s*[A-Za-z0-9_]+\s*=\s*([0-9]+(?:\.[0-9]+)?)", src_txt)
        if not m:
            errors.append(f"{fname}: missing required constant `{cname}` (ADR-0011 Decision B)")
        else:
            val = float(m.group(1))
            if val > hard_max + 1e-9:
                errors.append(
                    f"{fname}: forbidden threshold relaxation on `{cname}` ({val} > frozen upper bound {hard_max}; ADR-0011 allows downward-only ratcheting)"
                )
    fn_idx = pc_text.find("fn max_structural_diff_pct")
    if fn_idx == -1:
        errors.append("pixel_check.rs: missing `max_structural_diff_pct` (ADR-0011 Decision B)")
    else:
        fn_slice = pc_text[fn_idx:fn_idx + 1200]
        floats = [float(x) for x in re.findall(r"(?<![A-Za-z0-9_])([0-9]+\.[0-9]+)", fn_slice)]
        if not floats or max(floats) > 5.0 + 1e-9:
            errors.append(
                f"pixel_check.rs: forbidden threshold relaxation inside `max_structural_diff_pct` (max={max(floats) if floats else 'none'} > 5.0; ADR-0011 allows downward-only ratcheting toward 0.5%)"
            )

gate_lock_path = root / "scripts" / "gate-lock.sha256"
if gate_lock_path.is_file():
    for raw_line in gate_lock_path.read_text(encoding="utf-8").splitlines():
        s = raw_line.strip()
        if not s or s.startswith("#"):
            continue
        parts = s.split()
        if len(parts) != 2:
            errors.append(f"scripts/gate-lock.sha256: invalid entry {raw_line!r}")
            continue
        expected_sha, locked_rel = parts[0], parts[1]
        locked_abs = root / locked_rel
        if not locked_abs.is_file():
            errors.append(f"scripts/gate-lock.sha256: missing locked gate file {locked_rel}")
            continue
        actual_sha = hashlib.sha256(locked_abs.read_bytes()).hexdigest()
        if actual_sha != expected_sha:
            errors.append(
                f"Immutable gate lock violation on {locked_rel}: disk={actual_sha} lock={expected_sha} (ADR-0011 Decision B forbids weakening visual gates)"
            )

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
    "scripts/bootstrap-vscode-src.sh",
    "scripts/gate-lock.sha256",
):
    if not (root / req).is_file():
        errors.append(f"Missing required repository artifact: {req}")

# 5b. ADR-0012 Lock 4: Coordinator-frozen ADR-0012 specification SHA-256 check (execution agents must not alter ADR-0012)
COORDINATOR_ADR_0012_PATH = root / "docs/ADR-0012-v3-5-144-crop-zero-blindspot-hard-gate-dom-geometry-contract-and-full-workbench-1to1-parity.md"
COORDINATOR_ADR_0012_SHA256 = "f8385237f1d616c904eadfa5a8d89d1e66a7ae4451caab5c0eea65139205d67a"
if COORDINATOR_ADR_0012_PATH.is_file():
    actual_adr12_sha = hashlib.sha256(COORDINATOR_ADR_0012_PATH.read_bytes()).hexdigest()
    if actual_adr12_sha != COORDINATOR_ADR_0012_SHA256:
        errors.append(
            f"Coordinator-locked specification modified: docs/ADR-0012-v3-5-144-crop-zero-blindspot-hard-gate-dom-geometry-contract-and-full-workbench-1to1-parity.md (disk={actual_adr12_sha} expected={COORDINATOR_ADR_0012_SHA256}; execution agents are forbidden from editing ADR-0012)"
        )

COORDINATOR_ADR_0013_PATH = root / "docs/ADR-0013-v3-6-honest-cross-engine-baseline-and-nine-deterministic-desktop-fixes.md"
COORDINATOR_ADR_0013_SHA256 = "f468bc48324eca1e6bc350408b35beaac0717c98b67c45529c571e0b7643c470"
if COORDINATOR_ADR_0013_PATH.is_file():
    actual_adr13_sha = hashlib.sha256(COORDINATOR_ADR_0013_PATH.read_bytes()).hexdigest()
    if actual_adr13_sha != COORDINATOR_ADR_0013_SHA256:
        errors.append(
            f"Coordinator-locked specification modified: docs/ADR-0013-v3-6-honest-cross-engine-baseline-and-nine-deterministic-desktop-fixes.md (disk={actual_adr13_sha} expected={COORDINATOR_ADR_0013_SHA256}; execution agents are forbidden from editing ADR-0013)"
        )

# 5c. ADR-0012 Lock 1: Physical $VSCODE_SRC (Code - OSS 1.151.1) presence and version check
vscode_src_dir = pathlib.Path(
    os.environ.get("VSCODE_SRC") or (pathlib.Path.home() / ".cache" / "rscode" / "vscode-1.151.1")
)
workbench_main_ts = vscode_src_dir / "src" / "vs" / "workbench" / "workbench.desktop.main.ts"
vscode_pkg_json = vscode_src_dir / "package.json"
if not workbench_main_ts.is_file():
    errors.append(
        f"Missing $VSCODE_SRC checkout: {workbench_main_ts} not found (run ./scripts/bootstrap-vscode-src.sh)"
    )
elif not vscode_pkg_json.is_file():
    errors.append(
        f"Missing $VSCODE_SRC package.json at {vscode_pkg_json} (run ./scripts/bootstrap-vscode-src.sh)"
    )
else:
    try:
        vpkg = json.loads(vscode_pkg_json.read_text(encoding="utf-8"))
        vver = vpkg.get("version")
        if vver != "1.151.1":
            errors.append(
                f"$VSCODE_SRC version mismatch at {vscode_pkg_json}: expected '1.151.1', got {vver!r} (run ./scripts/bootstrap-vscode-src.sh)"
            )
    except Exception as exc:
        errors.append(
            f"Invalid JSON in {vscode_pkg_json}: {exc} (run ./scripts/bootstrap-vscode-src.sh)"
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
