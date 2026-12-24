from datetime import datetime, timedelta, timezone
import unittest

import release_evidence

COMMIT = "a" * 40
NOW = datetime(2026, 12, 24, tzinfo=timezone.utc)


def run(**changes):
    return {
        "run_number": 1,
        "head_sha": COMMIT,
        "head_branch": "main",
        "event": "push",
        "status": "completed",
        "conclusion": "success",
        "created_at": "2026-12-23T12:00:00Z",
        "html_url": "https://example.test/run",
    } | changes


class MainRunTests(unittest.TestCase):
    def finding(self, *runs):
        return release_evidence.main_finding("linux.yml", list(runs), COMMIT)

    def test_a_green_run_of_the_commit_passes(self):
        self.assertIsNone(self.finding(run()))

    def test_each_other_result_is_refused(self):
        for changes in (
            {"conclusion": "failure"},
            {"conclusion": "cancelled"},
            {"conclusion": "skipped"},
            {"status": "in_progress", "conclusion": None},
        ):
            with self.subTest(changes=changes):
                self.assertIn("not green", self.finding(run(**changes)))

    def test_a_run_of_other_code_does_not_count(self):
        for changes in (
            {"head_sha": "b" * 40},
            {"head_branch": "next"},
            {"event": "workflow_dispatch"},
        ):
            with self.subTest(changes=changes):
                self.assertIn("no run on main", self.finding(run(**changes)))
        self.assertIn("no run on main", self.finding())

    def test_the_newest_run_decides(self):
        failed = run(run_number=2, conclusion="failure")
        self.assertIn("not green", self.finding(failed, run()))


class WeeklyRunTests(unittest.TestCase):
    def finding(self, *runs):
        return release_evidence.weekly_finding("fuzz.yml", list(runs), NOW)

    def test_a_recent_green_weekly_or_manual_run_passes(self):
        for event in ("schedule", "workflow_dispatch"):
            with self.subTest(event=event):
                self.assertIsNone(self.finding(run(event=event, head_sha="b" * 40)))

    def test_a_failed_weekly_run_is_refused(self):
        failed = run(event="schedule", run_number=2, conclusion="failure")
        self.assertIn("not green", self.finding(run(event="schedule"), failed))

    def test_a_missing_weekly_run_is_refused(self):
        self.assertIn("no completed", self.finding())
        self.assertIn("no completed", self.finding(run()))
        self.assertIn(
            "no completed", self.finding(run(event="schedule", head_branch="next"))
        )

    def test_an_old_weekly_run_is_refused(self):
        limit = NOW - release_evidence.MAXIMUM_AGE
        recent = run(event="schedule", created_at=limit.isoformat())
        old = run(
            event="schedule", created_at=(limit - timedelta(seconds=1)).isoformat()
        )
        self.assertIsNone(self.finding(recent))
        self.assertIn("older than 10 days", self.finding(old))


class FindingsTests(unittest.TestCase):
    def test_each_workflow_is_examined(self):
        found = release_evidence.findings(COMMIT, NOW, lambda workflow, query: [])
        names = release_evidence.MAIN_WORKFLOWS + release_evidence.WEEKLY_WORKFLOWS
        self.assertEqual([finding.split(":")[0] for finding in found], list(names))


if __name__ == "__main__":
    unittest.main()
