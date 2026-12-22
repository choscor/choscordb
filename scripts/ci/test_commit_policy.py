from pathlib import Path
import os
import subprocess
import tempfile
import unittest

import commit_policy

FIXED_DATE = "2026-01-01T00:00:00+00:00"


class CommitPolicyTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.email", "ci@example.invalid")
        self.git("config", "user.name", "CI")
        self.commit("chore: Start")
        self.git("checkout", "-q", "-b", "change")

    def git(self, *args):
        environment = {
            **os.environ,
            "GIT_AUTHOR_DATE": FIXED_DATE,
            "GIT_COMMITTER_DATE": FIXED_DATE,
        }
        subprocess.run(
            ["git", *args],
            cwd=self.root,
            env=environment,
            check=True,
            capture_output=True,
        )

    def commit(self, subject):
        self.git("commit", "-q", "--allow-empty", "-m", subject)

    def subjects(self):
        return [item["subject"] for item in commit_policy.violations(self.root, "main")]

    def test_conventional_subjects_with_and_without_scope_pass(self):
        self.commit("fix(desktop): Hide mnemonic underlines")
        self.commit("ci: Check commit subjects")
        self.commit("feat(core)!: Drop the old protocol")
        self.assertEqual(self.subjects(), [])

    def test_subject_without_known_type_fails(self):
        self.commit("Update the README")
        self.commit("feature: Add a driver")
        self.commit("fix:missing space")
        self.commit("fix(): Empty scope")
        self.assertEqual(
            self.subjects(),
            [
                "fix(): Empty scope",
                "fix:missing space",
                "feature: Add a driver",
                "Update the README",
            ],
        )

    def test_merge_subjects_pass(self):
        self.commit("Merge branch 'feat/oracle-driver' into integration/overnight")
        self.commit(f"Merge commit '{'a' * 40}' into next")
        self.commit("Merge pull request #43 from choscor/release/v0.2.0")
        self.assertEqual(self.subjects(), [])

    def test_the_pull_request_merge_of_github_passes_but_its_commits_do_not(self):
        self.commit("wip")
        self.commit(f"Merge {'a' * 40} into {'b' * 40}")
        self.commit(f"Merge {'a' * 40} into main")
        self.assertEqual(self.subjects(), [f"Merge {'a' * 40} into main", "wip"])

    def test_main_reports_each_bad_subject_and_fails(self):
        self.commit("wip")
        self.assertEqual(commit_policy.main(["--base", "main"], root=self.root), 1)
        self.git("reset", "-q", "--hard", "main")
        self.commit("docs: Explain the gate")
        self.assertEqual(commit_policy.main(["--base", "main"], root=self.root), 0)


if __name__ == "__main__":
    unittest.main()
