"""Isolated retention and lock tests. No access to the checkout's build tree."""
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import cleanup


class CleanupTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.base = Path(scratch.name).resolve()
        self.target = self.base / "target"
        self.report = self.target / "rokartur"
        self.history = self.target / "rokartur-history"
        self.report.mkdir(parents=True)

    def test_test_wrapper_cleans_failed_run_and_preserves_exit_code(self):
        script = "import os,sys,pathlib; p=pathlib.Path(os.environ['TMPDIR']); " \
                 "print(p); (p/'fixture').mkdir(); sys.exit(9)"
        run = subprocess.run([sys.executable, "-B", cleanup.__file__, "--", sys.executable, "-c", script],
                             text=True, capture_output=True)
        self.assertEqual(run.returncode, 9, run.stderr)
        self.assertFalse(Path(run.stdout.strip()).exists())
        self.assertTrue(self.report.exists())

    def round(self, n):
        for key in cleanup.SECTIONS:
            (self.report / key).mkdir(exist_ok=True)
            (self.report / key / "summary.json").write_text("{}")
        for key in (*cleanup.PAGES, "unit.log"):
            (self.report / key).write_text(str(n))
        for section in cleanup.PAIRS:
            (self.report / section / "report.json").write_text('{"results":[]}')
        (self.report / "interaction/events.json").write_text("[]")
        (self.report / "behavior.json").write_text(json.dumps({"runs": {"unit": {"log": "unit.log"}}}))
        cleanup.snapshot(self.target)

    def test_two_complete_reports_only_and_no_eviction_on_partial_copy(self):
        (self.report / "src").mkdir()
        (self.report / "src/baseline").touch()
        for i in (1, 2, 2, 3):
            self.round(i)
        rounds = sorted(self.history.iterdir())
        self.assertEqual([p.joinpath("unit.log").read_text() for p in rounds], ["2", "3"])
        self.assertFalse((rounds[-1] / "src").exists())
        foreign = self.history / "round-1-0000000000000000"
        foreign.mkdir()
        (self.report / "interaction/events.json").write_text("4")
        (self.report / "unit.log").unlink()
        with self.assertRaises(FileNotFoundError):
            cleanup.snapshot(self.target)
        self.assertEqual(sorted(self.history.iterdir()), sorted([*rounds, foreign]))
        (self.report / "unit.log").touch()
        (self.report / "interaction/events.json").write_text('[{"scene":"tree","image":"vs-1.png"}]')
        with self.assertRaisesRegex(ValueError, "invalid screenshot"):
            cleanup.snapshot(self.target)
        self.assertEqual(sorted(self.history.iterdir()), sorted([*rounds, foreign]))
        self.round(4)
        self.assertTrue(foreign.exists())
        self.assertTrue((self.report / "src/baseline").exists())

    def test_debug_replay_is_part_of_the_snapshot(self):
        self.round(1)
        report = self.report / "debug-hits/report.json"
        report.write_text('{"results":[{"id":"frame","shots":[{"seq":1,"fields":{}}]}]}')
        with self.assertRaisesRegex(ValueError, "invalid screenshot"):
            cleanup.snapshot(self.target)
        folder = report.parent / "frame"
        folder.mkdir()
        for side in ("vs", "rs", "diff"):
            (folder / f"{side}-1.png").write_bytes(b"frame")
        cleanup.snapshot(self.target)
        snapshots = sorted(self.history.iterdir())
        self.assertEqual(len(snapshots), 2)
        self.assertTrue((snapshots[-1] / "debug-hits/frame/diff-1.png").is_file())

    def test_unsafe_log_never_escapes_report(self):
        self.round(1)
        (self.report / "behavior.json").write_text('{"runs":{"x":{"log":"../../mine.log"}}}')
        with self.assertRaisesRegex(ValueError, "log name"):
            cleanup.snapshot(self.target)
        self.assertEqual(len(list(self.history.iterdir())), 1)

    @unittest.skipUnless(os.name == "posix", "Cargo flock")
    def test_active_build_and_last_successful_generation_are_untouched(self):
        import fcntl
        profile = self.target / "debug"
        out = profile / "build/example/0123456789abcdef/out"
        out.mkdir(parents=True)
        lock = profile / ".cargo-lock"
        lock.touch()
        old = out / "example-0123456789abcdef.a.old.rcgu.o"
        reused = out / "example-0123456789abcdef.a.new.rcgu.o"
        recent = out / "example-0123456789abcdef.b.new.rcgu.o"
        linked = out / "libexample.rlib"
        for stamp, file in enumerate((reused, old, recent, linked), 1):
            file.touch()
            os.utime(file, (stamp, stamp))
        with lock.open("rb") as handle:
            fcntl.flock(handle, fcntl.LOCK_EX)
            cleanup.cleanup(self.target)
        self.assertTrue(old.exists())
        os.utime(linked, (1, 1))
        self.assertEqual(cleanup.prune_build(profile, 5), 0)
        os.utime(linked, (4, 4))
        self.assertEqual(cleanup.prune_build(profile, 5), 1)
        self.assertEqual(set(out.iterdir()), {reused, recent, linked})

    @unittest.skipUnless(os.name == "posix", "Cargo flock")
    def test_only_old_test_builds_with_same_target_are_expired(self):
        profile = self.target / "debug"
        builds = []
        for stamp, name in enumerate(("alpha", "beta", "alpha", "alpha"), 1):
            unit = profile / "build/example" / f"{stamp:016x}"
            (unit / "fingerprint").mkdir(parents=True)
            (unit / "fingerprint" / f"test-integration-test-{name}.json").touch()
            (unit / "out").mkdir()
            exe = unit / "out" / f"{name}-{unit.name}"
            exe.touch()
            for path in (exe, unit):
                os.utime(path, (stamp, stamp))
            builds.append(unit)
        (profile / ".cargo-lock").touch()
        self.assertEqual(cleanup.prune_build(profile, 3), 1)
        self.assertEqual([p.exists() for p in builds], [False, True, True, True])

    @unittest.skipUnless(os.name == "posix", "Cargo flock")
    def test_only_superseded_cache_hashes_and_no_symlink_traversal(self):
        profile = self.target / "debug"
        inc = profile / "incremental"
        inc.mkdir(parents=True)
        (profile / ".cargo-lock").touch()
        for name, stamp in [("abc-1111111111111", 1), ("abc-2222222222222", 2),
                            ("abc-3333333333333", 3), ("unique-0000000000000", 1)]:
            p = inc / name
            p.mkdir()
            os.utime(p, (stamp, stamp))
        (inc / "abc-4444444444444").symlink_to(self.report, target_is_directory=True)
        self.assertEqual(cleanup.prune_build(profile, 2), 1)
        self.assertFalse((inc / "abc-1111111111111").exists())
        self.assertTrue((inc / "unique-0000000000000").exists())
        self.assertTrue(self.report.exists())
        with patch.dict(os.environ, CI="true"):
            cleanup.cleanup(self.target, report=True)
        self.assertFalse(self.history.exists())


if __name__ == "__main__":
    unittest.main()
