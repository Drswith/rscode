"""Negative controls for the local Rust behavior gate. Run with python3 -B scripts/rokartur/behavior_test.py."""
import unittest

from behavior import apply_scope, cargo_filter, check_output, check_previous_map, frame_times


PANIC = """test foo ...
thread 'foo' (45) panicked at tests/foo.rs:30:4:
[RK-100] expected 2, got 3
FAILED
"""
OK = "test bar ... ok\n"
FAIL_SUMMARY = "test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out;"
KNOWN = {"foo": {"failure_id": "RK-100", "panic": "[RK-100] expected 2, got 3"}}


class GateTest(unittest.TestCase):
    def test_new_coverage_cannot_replace_old_assertions(self):
        previous = [("a", "partial", "first", ""), ("a", "probe", "second", "")]
        first = {"test": "first", "scope": "direct"}
        second = {"test": "second", "scope": "probe"}
        extra = {"test": "extra", "scope": "probe"}
        check_previous_map(previous, {"a": {"evidence": [extra, second, first]}})
        for changed in ([], [first], [extra, first]):
            with self.assertRaisesRegex(ValueError, "a / second removed"):
                check_previous_map(previous, {"a": {"evidence": changed},
                                              "b": {"evidence": [second]}})

    def test_existing_assertions_cannot_be_downgraded(self):
        scopes = ("probe", "partial", "direct")
        for before in scopes:
            for after in scopes:
                with self.subTest(before=before, after=after):
                    previous = [("a", before, "same", "old note")]
                    current = {"a": {"evidence": [{"test": "same", "scope": after},
                                                  {"test": "extra", "scope": "direct"}]}}
                    if (before, after) in {("direct", "partial"), ("direct", "probe"),
                                           ("partial", "probe")}:
                        with self.assertRaisesRegex(ValueError, "a / same downgraded"):
                            check_previous_map(previous, current)
                    else:
                        check_previous_map(previous, current)

    def test_ui_review_cannot_hide_a_case_or_count_internal_evidence(self):
        cases = {"a": {"evidence": []}, "b": {"evidence": [{"test": "hover"}]}}
        scope = [("a", "internal", "cache"), ("b", "mixed", "hover visibility")]
        apply_scope(cases, scope)
        for bad in [scope[:1], scope[::-1], scope * 2, [scope[0], ("b", "internal", "x")],
                    [scope[0], ("b", "excluded", "x")], [scope[0], ("b", "ui", "")]]:
            with self.assertRaises(ValueError):
                apply_scope(cases, bad)

    def test_routes_private_geometry_tests(self):
        self.assertEqual(cargo_filter("src/vsc_ui/floating_menu/metrics.rs:5", "flip", {}),
                         ("lib", "vsc_ui::floating_menu::metrics::tests::flip"))

    def test_release_frame_records_require_all_600_samples(self):
        line = ("---- explorer stdout ----\nframe-time frames=600 moved=18000.0 min=5000 "
                "median/p95/p99/max(ms)=[0.150, 0.240, 1.006, 9.000]\n")
        self.assertEqual(frame_times(line)["explorer"]["distance"], 18000)
        self.assertFalse(frame_times(line.replace("600", "599")))
        with self.assertRaises(ValueError):
            frame_times(line + line)

    def test_only_exact_known_failures_pass(self):
        log = PANIC + OK + FAIL_SUMMARY
        result = check_output({"foo", "bar"}, KNOWN, log, 101)
        self.assertEqual(result["errors"], [])
        self.assertEqual(result["known"], {"foo": "RK-100"})
        self.assertEqual(result["passed"], ["bar"])
        self.assertEqual(result["unexpected"], {})
        changed = check_output({"foo", "bar"}, {}, log, 101)
        self.assertEqual(changed["unexpected"], {"foo": KNOWN["foo"]["panic"]})
        self.assertTrue(changed["errors"])
        for bad in (
            log.replace("got 3", "got 4"),
            log.replace("RK-100", "RK-101"),
            log.replace("test bar", "test other"),
            log.replace("foo", "bar"),
            log.replace(OK, ""),
            log.replace(OK, OK + OK),
            log.replace(FAIL_SUMMARY, ""),
            log.replace("0 ignored", "1 ignored"),
            log + "thread 'worker' panicked at src/lib.rs:12:2:\nworker stopped\n",
        ):
            with self.subTest(log=bad):
                self.assertTrue(check_output({"foo", "bar"}, KNOWN, bad, 101)["errors"])
        for code in (0, 1, -9):
            self.assertTrue(check_output({"foo", "bar"}, KNOWN, log, code)["errors"])
        self.assertTrue(check_output({"foo", "bar"}, {}, log, 101)["errors"])

    def test_filters_allow_unrelated_cases_only_in_shared_targets(self):
        log = (PANIC + OK + FAIL_SUMMARY).replace("0 filtered", "191 filtered")
        self.assertTrue(check_output({"foo", "bar"}, KNOWN, log, 101)["errors"])
        self.assertFalse(check_output({"foo", "bar"}, KNOWN, log, 101, filtered=True)["errors"])
        self.assertTrue(check_output({"foo", "bar", "missing"}, KNOWN, log, 101, filtered=True)["errors"])

    def test_a_fix_is_reported_without_hiding_a_missing_test(self):
        log = ("test foo ... ok\n" + OK
               + "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;")
        result = check_output({"foo", "bar"}, KNOWN, log, 0)
        self.assertEqual(result["errors"], [])
        self.assertEqual(result["fixed"], {"foo": "RK-100"})
        self.assertTrue(check_output({"foo", "bar", "missing"}, KNOWN, log, 0)["errors"])


if __name__ == "__main__":
    unittest.main()
