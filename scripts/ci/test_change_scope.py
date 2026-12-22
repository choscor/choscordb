import contextlib
import io
import unittest
from unittest import mock

import change_scope


class ChangeScopeTests(unittest.TestCase):
    def test_only_documentation_skips_the_builds(self):
        docs = ["docs/ci.md", "README.md", "docs/images/a.png", "crates/core/README.md"]
        self.assertFalse(change_scope.touches_code(docs))
        for name in (
            "crates/core/src/lib.rs",
            "desktop/app/main.cpp",
            ".github/workflows/quick.yml",
            "scripts/ci/docs/tool.py",
            "specs/connection.tla",
            "Cargo.lock",
        ):
            with self.subTest(name=name):
                self.assertTrue(change_scope.touches_code([*docs, name]))

    def test_an_unknown_change_runs_everything(self):
        self.assertTrue(change_scope.touches_code([]))
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(change_scope.main(["--base", ""]), 0)
        self.assertEqual(output.getvalue(), "code=true\n")

    def test_a_failed_diff_is_not_a_documentation_change(self):
        with mock.patch.object(
            change_scope.subprocess,
            "run",
            side_effect=change_scope.subprocess.CalledProcessError(128, "git"),
        ):
            with self.assertRaises(change_scope.subprocess.CalledProcessError):
                change_scope.main(["--base", "origin/next"])


if __name__ == "__main__":
    unittest.main()
