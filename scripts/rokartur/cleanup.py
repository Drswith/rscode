"""Bound local verification output. Only touch owned paths under this checkout's target."""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from contextlib import ExitStack, contextmanager
from pathlib import Path

TARGET = Path(__file__).resolve().parents[2] / "target"
PAIRS = ("runs", "reference", "debug-hits")
SECTIONS = (*PAIRS, "interaction", "corners", "registry", "a11y")
PAGES = ("verification.md", "differences.md", "coverage.tsv", "index.html", "regions.html",
         "regions.json", "behavior.json")
ROUND = re.compile(r"round-\d+-[0-9a-f]{16}")
MARKER = ".rscode-verification"


@contextmanager
def test_env():
    # The locked headless tests create Git fixtures with process-specific names.
    # No sweep of the shared system temp directory, even after a failed test.
    with tempfile.TemporaryDirectory(prefix="rs-test-") as scratch:
        scratch = os.path.realpath(scratch)
        env = dict(os.environ, TMPDIR=scratch, TMP=scratch, TEMP=scratch)
        if sys.platform == "darwin":
            # Keep visible file paths stable. Only the SingleInstance socket needs a shorter path.
            with tempfile.TemporaryDirectory(dir="/tmp", prefix="rs-ipc-") as runtime:
                yield dict(env, XDG_RUNTIME_DIR=os.path.realpath(runtime))
        else:
            yield env


def directory(path):
    return path.is_dir() and not path.is_symlink() and path.resolve() == path


def acquire(stack, path):
    import fcntl
    handle = stack.enter_context(path.open("rb"))
    fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)


def prune_build(profile, cutoff):
    """Keep final artifacts and the newest codegen batch for each Cargo unit."""
    if not directory(profile):
        return 0
    with ExitStack() as stack:
        locks = list(profile.glob(".cargo*lock"))
        if profile / ".cargo-lock" not in locks or any(p.is_symlink() or not p.is_file() for p in locks):
            return 0
        for lock in sorted(locks):
            acquire(stack, lock)
        count = 0
        units = {}
        build = profile / "build"
        if directory(build):
            for crate in build.iterdir():
                if not directory(crate):
                    continue
                for unit in crate.iterdir():
                    out = unit / "out"
                    if not re.fullmatch("[a-f0-9]{16}", unit.name) or not directory(out):
                        continue
                    artifacts = [f for f in os.scandir(out) if f.is_file(follow_symlinks=False)]
                    linked = [f for f in artifacts if f.name.endswith((".rlib", "-" + unit.name))]
                    objects = [f for f in artifacts if re.fullmatch(
                        rf"\w+-{unit.name}\.[a-z0-9]+\.[a-z0-9]+\.rcgu\.o", f.name)]
                    if not linked:
                        continue
                    newest = max(f.stat().st_mtime_ns for f in linked)
                    if objects and max(f.stat().st_mtime_ns for f in objects) > newest:
                        continue
                    if directory(unit / "fingerprint"):
                        tests = list((unit / "fingerprint").glob("test-*.json"))
                        if len(tests) == 1:
                            units.setdefault((crate.name, tests[0].name), []).append((newest / 1e9, unit))
                    if objects:
                        # Reused codegen units can have old mtimes. Preserve the whole generation.
                        latest = max(f.stat().st_mtime_ns for f in objects)
                        keep = {f.name.split(".")[-3] for f in objects if f.stat().st_mtime_ns == latest}
                        for f in objects:
                            if f.name.split(".")[-3] not in keep:
                                os.unlink(f.path)
                                count += 1
        incremental = profile / "incremental"
        if directory(incremental):
            for cache in incremental.iterdir():
                match = re.fullmatch(r"(\w+)-[a-z0-9]{13}", cache.name)
                if match and directory(cache):
                    units.setdefault(match[1], []).append((cache.stat().st_mtime, cache))
        # Old toolchain/profile hashes only. Keep a unique build even if it is old.
        for versions in units.values():
            newest = max(stamp for stamp, _ in versions)
            for stamp, path in versions:
                if stamp < min(cutoff, newest) and path.stat().st_mtime < cutoff:
                    shutil.rmtree(path)
                    count += 1
        return count


def report_digest(source):
    reports = (*PAGES, *(f"{pair}/report.json" for pair in PAIRS), "interaction/summary.json",
               "interaction/events.json", "registry/summary.json", "corners/summary.json")
    if (source / "a11y/summary.json").exists():
        reports += ("a11y/summary.json",)
    signature = hashlib.sha256()
    for name in reports:
        path = source / name
        if not path.is_file() or path.resolve() != path:
            raise ValueError(f"invalid report input {path}")
        signature.update(path.read_bytes())
    return signature.hexdigest()[:16]


def check_images(root):
    def check(path):
        if not path.is_relative_to(root) or path.resolve() != path or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"invalid screenshot {path}")

    for section in PAIRS:
        for case in json.loads((root / section / "report.json").read_text())["results"]:
            for shot in case["shots"]:
                if "fields" in shot or shot.get("referenceOnly"):
                    for side in (("vs",) if shot.get("referenceOnly") else ("vs", "rs", "diff")):
                        check(root / section / case["id"] / f"{side}-{shot['seq']}.png")
    for event in json.loads((root / "interaction/events.json").read_text()):
        for key in ("image", "rsImage"):
            if event.get(key):
                check(root / "interaction" / event["scene"] / event[key])


def snapshot(target):
    """Publish only finished reports, before pruning. Re-summarizing a run is idempotent."""
    source = target / "rokartur"
    history = target / "rokartur-history"
    if not directory(source):
        raise ValueError("invalid report root")
    history.mkdir(exist_ok=True)
    if not directory(history):
        raise ValueError("invalid report history")
    digest = report_digest(source)
    previous = sorted(p for p in history.iterdir() if ROUND.fullmatch(p.name) and directory(p)
                      and (p / MARKER).is_file() and not (p / MARKER).is_symlink()
                      and (p / MARKER).read_text() == p.name)
    if previous and previous[-1].name.endswith("-" + digest):
        return
    name = f"round-{time.time_ns()}-{digest}"
    logs = [run["log"] for run in json.loads((source / "behavior.json").read_text())["runs"].values()]
    if not all(re.fullmatch(r"[\w-]+\.log", log) for log in logs):
        raise ValueError("invalid test log name")
    with tempfile.TemporaryDirectory(dir=history, prefix=".pending-") as tmp:
        stage = Path(tmp) / name
        stage.mkdir()
        for key in (*PAGES, *logs, *SECTIONS):
            src = source / key
            if key == "a11y" and not src.exists():
                continue
            if src.is_symlink():
                raise ValueError(f"unexpected report link {src}")
            if key in SECTIONS:
                if not directory(src):
                    raise ValueError(f"missing report section {src}")
                if sys.platform == "darwin":
                    subprocess.run(["/bin/cp", "-cR", str(src), str(stage / key)], check=True)
                else:
                    shutil.copytree(src, stage / key, symlinks=True)
            else:
                shutil.copy2(src, stage / key)
        check_images(stage)
        if report_digest(stage) != digest or report_digest(source) != digest:
            raise ValueError("report changed during archival")
        (stage / MARKER).write_text(name)
        stage.rename(history / name)
    for old in previous[:-1]:
        shutil.rmtree(old)


def cleanup(target, report=False):
    if not directory(target) or os.name != "posix":
        return
    # Never wait on a running Cargo job or follow a redirected target directory.
    with ExitStack() as stack:
        lock = target / ".rscode-cleanup.lock"
        if lock.is_symlink() or (lock.exists() and not lock.is_file()):
            return
        lock.touch(exist_ok=True)
        try:
            acquire(stack, lock)
        except BlockingIOError:
            return
        if report and not os.environ.get("CI"):
            snapshot(target)
        for profile in ("debug", "release"):
            try:
                count = prune_build(target / profile, time.time() - 86400)
                print(f"verification cleanup: {profile}, {count} expired entries", file=sys.stderr)
            except BlockingIOError:
                print(f"verification cleanup: {profile} busy, skipped", file=sys.stderr)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report", action="store_true")
    parser.add_argument("command", nargs="*")
    args = parser.parse_args()
    if args.command:
        with test_env() as env:
            sys.exit(subprocess.run(args.command, env=env).returncode)
    cleanup(TARGET, args.report)
