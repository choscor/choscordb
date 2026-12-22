import unittest
from unittest import mock

import crash_tests


class CrashTestsTest(unittest.TestCase):
    def run_with(self, returncode, environment=None):
        calls = []

        def run(command, **options):
            calls.append((command, options))
            return mock.Mock(returncode=returncode)

        with (
            mock.patch.object(crash_tests.subprocess, "run", run),
            mock.patch.object(crash_tests.os, "geteuid", return_value=1000),
            mock.patch.dict(crash_tests.os.environ, environment or {}),
        ):
            result = crash_tests.run_tests("main")
        return result, calls

    def test_a_failed_test_fails_the_stage_and_removes_the_disk(self):
        result, calls = self.run_with(101)
        self.assertEqual(result, 101)
        mount, tests, unmount = calls
        self.assertEqual(mount[0][:3], ["sudo", "--non-interactive", "mount"])
        self.assertIn("--ignored", tests[0])
        self.assertEqual(unmount[0][2:], ["umount", mount[0][-1]])
        self.assertEqual(tests[1]["env"]["CHOSCORDB_SMALL_DISK"], mount[0][-1])

    def test_the_seeds_are_fixed_and_one_seed_can_be_repeated(self):
        _, calls = self.run_with(0)
        self.assertEqual(calls[1][1]["env"]["CHOSCORDB_CRASH_SEEDS"], "1-3")
        _, calls = self.run_with(0, {"CHOSCORDB_CRASH_SEEDS": "17"})
        self.assertEqual(calls[1][1]["env"]["CHOSCORDB_CRASH_SEEDS"], "17")

    def test_other_systems_do_not_pass(self):
        with mock.patch.object(crash_tests.platform, "system", return_value="Darwin"):
            self.assertEqual(crash_tests.main(["main"]), 2)


if __name__ == "__main__":
    unittest.main()
