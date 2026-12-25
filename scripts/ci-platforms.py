"""Select hosted test runners from the checked-out PR merge or main push."""

import json
import os
import subprocess
import sys

LINUX = "ubuntu-24.04"
MAC = "macos-latest"
WINDOWS = "windows-2022"
ALL = [LINUX, MAC, WINDOWS]
# Run native integration points early. Ordinary tests, snapshots and version
# updates get their cross-platform run on main, or via workflow_dispatch.
NATIVE_PATHS = (
    ".cargo/", ".github/workflows/", "scripts/ci-platforms.py",
    "crates/rscode/src/", "crates/rscode-terminal/src/pty/",
    "crates/rscode-workspace/src/keymap/", "crates/xtask/src/dist.rs",
)
MAC_PATHS = (
    "crates/rscode/src/macos_menu/", "crates/rscode-workbench/tests/vsc_ui_pair_parity_gate.rs",
    "specs/ui-pairs/",
)


def platforms(event, paths):
    if event == "workflow_dispatch" or not paths:
        return ALL
    runners = set()
    for path in paths:
        if path in {"scripts/guardrails.sh", "scripts/file-size-exceptions.txt"}:
            continue
        if path.endswith(".md") and ("/" not in path or path.startswith(("docs/", ".agents/"))):
            continue
        runners.add(LINUX)
        if event != "pull_request":
            return ALL
        if path.startswith(MAC_PATHS) or path.endswith(("/macos.rs", "/unix.rs")):
            runners.add(MAC)
        elif path.endswith("/windows.rs"):
            runners.add(WINDOWS)
        elif (
            path in {"Cargo.lock", "Cargo.toml", "mise.toml"}
            or path.endswith(("/Cargo.toml", "/build.rs"))
            or path.startswith(NATIVE_PATHS)
        ):
            return ALL
    return [runner for runner in ALL if runner in runners]


if __name__ == "__main__":
    assert platforms("pull_request", ["docs/ADR.md"]) == []
    assert platforms("push", ["AGENTS.md", "scripts/guardrails.sh"]) == []
    assert platforms("pull_request", ["scripts/ci-platforms.py"]) == ALL
    assert platforms("pull_request", ["VERSION", "crates/rscode-server/tests/test.rs"]) == [LINUX]
    assert platforms("pull_request", ["README.md", "crates/rscode-core/src/buffer.rs"]) == [LINUX]
    assert platforms("pull_request", ["crates/rscode-terminal/src/pty/windows.rs"]) == [LINUX, WINDOWS]
    assert platforms("pull_request", ["crates/rscode/src/macos_menu/mod.rs"]) == [LINUX, MAC]
    assert platforms("pull_request", ["specs/ui-pairs/baseline.png"]) == [LINUX, MAC]
    assert platforms("pull_request", ["windows/windows.rs", "mac/macos.rs"]) == ALL
    assert platforms("pull_request", []) == ALL
    assert platforms("pull_request", ["Cargo.lock"]) == ALL
    assert platforms("push", ["src/lib.rs"]) == ALL
    assert platforms("workflow_dispatch", ["README.md"]) == ALL

    # A shallow checkout may not contain the old tip after a multi-commit push.
    base = os.environ.get("BASE_SHA")
    changed = []
    if base:
        diff = subprocess.run(
            ["git", "diff", "--no-renames", "--name-only", "-z", base, "HEAD", "--"],
            stdout=subprocess.PIPE,
        )
        if diff.returncode == 0:
            changed = os.fsdecode(diff.stdout).split("\0")[:-1]
        else:
            print("::warning::Base unavailable, testing all platforms", file=sys.stderr)
    print("platforms=" + json.dumps(platforms(os.environ["GITHUB_EVENT_NAME"], changed)))
