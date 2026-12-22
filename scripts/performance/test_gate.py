import copy
import unittest

import gate

ENGINE = {
    "browse": {
        "instructions": 100 * gate.MIB,
        "allocated_bytes": 100 * gate.MIB,
        "peak_heap_bytes": 100 * gate.MIB,
        "peak_rss_bytes": 100 * gate.MIB,
    }
}
REPORT = {
    **{key: 100 * gate.MIB for key in gate.APP_MEMORY},
    "calibration_ms": 20.0,
    "phase_blocked_p90_ms": {"settings": 80.0, "scroll": 10.0},
    "session_warm_rss_bytes": 100 * gate.MIB,
    "session_warm_objects": 2000,
    "session_end_objects": 2000,
}
APP = {
    "memory": {key: 100 * gate.MIB for key in gate.APP_MEMORY},
    "calibration_ms": 20.0,
}


class EngineBudgetTest(unittest.TestCase):
    def compare(self, metric, value):
        measured = copy.deepcopy(ENGINE)
        measured["browse"][metric] = value
        return gate.compare(measured, ENGINE, gate.TOLERANCES)

    def test_each_metric_fails_only_above_its_tolerance(self):
        for metric, tolerance in gate.TOLERANCES.items():
            with self.subTest(metric=metric):
                limit = round(100 * gate.MIB * (1 + tolerance))
                self.assertEqual(self.compare(metric, limit), ([], []))
                failures, _ = self.compare(metric, limit + 1)
                self.assertEqual(len(failures), 1)
                self.assertIn(metric, failures[0])

    def test_a_small_difference_in_bytes_is_noise(self):
        for metric, passes in (("allocated_bytes", True), ("instructions", False)):
            with self.subTest(metric=metric):
                failures, _ = gate.compare(
                    {"cancel": {metric: 400_000}},
                    {"cancel": {metric: 200_000}},
                    gate.TOLERANCES,
                )
                self.assertEqual(failures == [], passes)

    def test_an_improvement_is_reported_and_passes(self):
        failures, improvements = self.compare("instructions", 50 * gate.MIB)
        self.assertEqual(failures, [])
        self.assertEqual(len(improvements), 1)

    def test_a_missing_scenario_or_metric_fails(self):
        self.assertTrue(gate.compare({}, ENGINE, gate.TOLERANCES)[0])
        self.assertTrue(gate.compare({"browse": {}}, ENGINE, gate.TOLERANCES)[0])

    def test_the_recorded_baseline_has_each_scenario(self):
        baseline = gate.recorded("engine")
        self.assertEqual(set(baseline), set(gate.SCENARIOS))
        self.assertEqual(
            {name for name, metrics in baseline.items() if "instructions" in metrics},
            set(gate.COUNTED),
        )
        self.assertEqual(set(gate.recorded("app")["memory"]), set(gate.APP_MEMORY))


class AppBudgetTest(unittest.TestCase):
    def failures(self, **changes):
        report = {**copy.deepcopy(REPORT), **changes}
        return gate.app_failures([report] * gate.APP_RUNS, APP)

    def test_the_baseline_passes(self):
        self.assertEqual(self.failures(), [])

    def test_a_blocked_interface_fails_in_the_phase_that_blocks(self):
        failures = self.failures(phase_blocked_p90_ms={"settings": 101.0})
        self.assertEqual(len(failures), 1)
        self.assertIn("settings", failures[0])

    def test_one_slow_run_does_not_fail(self):
        slow = {**REPORT, "phase_blocked_p90_ms": {"settings": 400.0, "scroll": 10.0}}
        self.assertEqual(gate.app_failures([slow, REPORT, slow], APP), [])

    def test_a_slower_computer_gets_a_longer_limit(self):
        phases = {"settings": 150.0}
        self.assertEqual(
            self.failures(phase_blocked_p90_ms=phases, calibration_ms=40.0), []
        )
        self.assertTrue(self.failures(phase_blocked_p90_ms=phases, calibration_ms=10.0))

    def test_memory_and_objects_that_stay_fail(self):
        self.assertTrue(self.failures(idle_rss_bytes=126 * gate.MIB))
        self.assertTrue(self.failures(session_end_rss_bytes=117 * gate.MIB))
        self.assertTrue(self.failures(session_end_objects=2001))


if __name__ == "__main__":
    unittest.main()
