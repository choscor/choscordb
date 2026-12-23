from pathlib import Path
import tempfile
import unittest

import drop_policy

ROLLBACK = """fn rollback(directory: &Dir, name: &str) {
    let _cleanup = directory.remove_file(name);
}
"""
EXPECTED = """fn rollback(directory: &Dir, name: &str) {
    #[expect(clippy::let_underscore_must_use, reason = "best effort")]
    let _ = directory.remove_file(name);
}
"""
PROPAGATED = """fn rollback(directory: &Dir, name: &str) -> io::Result<()> {
    directory.remove_file(name)
}
"""


class DropPolicyTest(unittest.TestCase):
    def rules(self, files, baseline):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for relative, text in files.items():
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            return [
                (item["path"], item["line"], item["rule"])
                for item in drop_policy.violations(root, baseline)
            ]

    def test_rejects_a_named_underscore_binding_that_drops_a_result(self):
        self.assertEqual(
            self.rules({"crates/core/src/move.rs": ROLLBACK}, {}),
            [
                (
                    "crates/core/src/move.rs",
                    2,
                    "new a named underscore binding, which hides a dropped Result from clippy",
                )
            ],
        )

    def test_rejects_a_new_suppression_of_the_drop_lints(self):
        self.assertEqual(
            [
                rule
                for _, line, rule in self.rules(
                    {"crates/core/src/move.rs": EXPECTED}, {}
                )
            ],
            ["new a lint suppression that lets a Result or must-use value drop"],
        )

    def test_skips_vendored_code(self):
        vendored = "crates/driver-mysql/third_party/x/src/lib.rs"
        self.assertEqual(self.rules({vendored: ROLLBACK}, {}), [])

    def test_accepts_sites_that_the_baseline_records(self):
        self.assertEqual(
            self.rules(
                {"crates/core/src/move.rs": EXPECTED + ROLLBACK},
                {"crates/core/src/move.rs": {"suppressions": 1, "bindings": 1}},
            ),
            [],
        )

    def test_accepts_a_propagated_error(self):
        self.assertEqual(self.rules({"crates/core/src/move.rs": PROPAGATED}, {}), [])

    def test_rejects_a_baseline_that_is_higher_than_the_code(self):
        self.assertEqual(
            self.rules(
                {"crates/core/src/move.rs": PROPAGATED},
                {"crates/core/src/move.rs": {"bindings": 1}},
            ),
            [("crates/core/src/move.rs", 1, "stale baseline for bindings")],
        )

    def test_the_repository_matches_its_baseline(self):
        self.assertEqual(drop_policy.violations(), [])


if __name__ == "__main__":
    unittest.main()
