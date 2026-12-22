import unittest

from policy_fixture import findings
from wait_policy import POLICY


class WaitPolicyTest(unittest.TestCase):
    def rules(self, path, line):
        text = f"void a() {{\n    {line}\n}}\n"
        return [rule for _, _, rule in findings(POLICY, {path: text})]

    def test_rejects_a_fixed_wait_in_app_code(self):
        for path, line in (
            ("crates/core/src/a.rs", "std::thread::sleep(DELAY);"),
            ("crates/core/src/a.rs", "tokio::time::sleep(DELAY).await;"),
            ("desktop/app/a.cpp", "QThread::msleep(20);"),
            ("desktop/app/a.cpp", "QTimer::singleShot(250, this, [] {});"),
            ("desktop/app/a.cpp", "std::this_thread::sleep_for(delay);"),
        ):
            with self.subTest(line=line):
                self.assertEqual(self.rules(path, line), ["new wait for a fixed time"])

    def test_rejects_a_nested_event_loop_turn(self):
        self.assertEqual(
            self.rules("desktop/app/a.cpp", "QCoreApplication::processEvents();"),
            ["new nested event loop turn"],
        )

    def test_accepts_a_deadline_and_a_deferred_call(self):
        for path, line in (
            ("crates/core/src/a.rs", "tokio::time::sleep_until(deadline).await;"),
            ("crates/core/src/a.rs", "tokio::time::timeout(LIMIT, work).await;"),
            ("desktop/app/a.cpp", "QTimer::singleShot(0, this, [] {});"),
        ):
            with self.subTest(line=line):
                self.assertEqual(self.rules(path, line), [])

    def test_the_repository_matches_its_baseline(self):
        self.assertEqual(POLICY.violations(), [])


if __name__ == "__main__":
    unittest.main()
