#!/bin/sh
# Idempotently bootstraps and verifies a read-only local checkout of Code - OSS 1.151.1 (MIT)
# outside the rscode Git repository so Coding Agents read authoritative upstream .css/.ts/.test.ts
# specifications directly instead of eyeballing screenshots (ADR-0011 Decision 0).
#
# Usage:
#   ./scripts/bootstrap-vscode-src.sh            # clone if missing, then verify 1.151.1
#   ./scripts/bootstrap-vscode-src.sh --check    # verify existing $VSCODE_SRC without network

set -eu

TARGET_VERSION="1.151.1"
VSCODE_SRC_DIR="${VSCODE_SRC:-$HOME/.cache/rscode/vscode-${TARGET_VERSION}}"
MODE="${1:-ensure}"

verify_checkout() {
    dir="$1"
    if [ ! -f "$dir/package.json" ] || [ ! -d "$dir/src/vs/workbench" ]; then
        return 1
    fi
    python3 - "$dir" "$TARGET_VERSION" << 'PY'
import json
import pathlib
import sys

d = pathlib.Path(sys.argv[1])
expected = sys.argv[2]
pkg = json.loads((d / "package.json").read_text(encoding="utf-8"))
ver = pkg.get("version", "")
lic = (d / "LICENSE.txt").read_text(encoding="utf-8", errors="replace") if (d / "LICENSE.txt").is_file() else ""
if ver != expected:
    print(f"ERROR: VSCODE_SRC version mismatch: expected {expected}, found {ver!r} in {d}", file=sys.stderr)
    sys.exit(1)
if "MIT License" not in lic and "Permission is hereby granted" not in lic:
    print(f"ERROR: VSCODE_SRC LICENSE.txt missing MIT header in {d}", file=sys.stderr)
    sys.exit(1)
print(f"VSCODE_SRC verified: {d} (Code - OSS {ver}, MIT)")
PY
}

if [ "$MODE" = "--check" ]; then
    if verify_checkout "$VSCODE_SRC_DIR"; then
        exit 0
    fi
    echo "ERROR: VSCODE_SRC not bootstrapped at $VSCODE_SRC_DIR (run ./scripts/bootstrap-vscode-src.sh)" >&2
    exit 1
fi

if ! verify_checkout "$VSCODE_SRC_DIR" 2>/dev/null; then
    mkdir -p "$(dirname "$VSCODE_SRC_DIR")"
    rm -rf "$VSCODE_SRC_DIR"
    echo "Cloning microsoft/vscode tag ${TARGET_VERSION} (shallow, MIT) into ${VSCODE_SRC_DIR}..."
    git clone --depth 1 --branch "${TARGET_VERSION}" https://github.com/microsoft/vscode.git "$VSCODE_SRC_DIR"
    chmod -R a-w "$VSCODE_SRC_DIR/src" || true
    verify_checkout "$VSCODE_SRC_DIR"
fi

cat <<EOF
Export or pass when running tasks:
  export VSCODE_SRC="${VSCODE_SRC_DIR}"
Key upstream CSS/TS spec roots:
  - Widgets & Menus:    ${VSCODE_SRC_DIR}/src/vs/base/browser/ui/
  - Workbench Shell:    ${VSCODE_SRC_DIR}/src/vs/workbench/browser/
  - Activity Contribs:  ${VSCODE_SRC_DIR}/src/vs/workbench/contrib/
  - Editor Find/Hover:  ${VSCODE_SRC_DIR}/src/vs/editor/contrib/
EOF
