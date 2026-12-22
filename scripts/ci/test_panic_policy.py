import unittest

from panic_policy import POLICY
from policy_fixture import findings

LIBRARY = "crates/core/src/query.rs"


class PanicPolicyTest(unittest.TestCase):
    def rules(self, text, path=LIBRARY):
        return [rule for _, _, rule in findings(POLICY, {path: text})]

    def test_rejects_each_call_that_can_panic(self):
        for line, rule in (
            ("value.unwrap();", "new unwrap in library code"),
            ("value\n        .expect(reason);", "new expect in library code"),
            ("unreachable!();", "new panic macro in library code"),
            ("rows[0];", "new index or slice that can go out of range"),
            ("&sql[start..];", "new index or slice that can go out of range"),
            ("rows()[1];", "new index or slice that can go out of range"),
        ):
            with self.subTest(line=line):
                self.assertEqual(self.rules(f"fn a() {{\n    {line}\n}}\n"), [rule])

    def test_accepts_code_that_cannot_panic(self):
        for line in (
            "value.unwrap_or_default();",
            "rows.get(0);",
            "let bytes: [u8; 4] = [0; 4];",
            "#[derive(Debug)] struct A;",
            "vec![1, 2];",
            "&rows[..];",
            'let text = "rows[0].unwrap()";',
        ):
            with self.subTest(line=line):
                self.assertEqual(self.rules(f"fn a() {{\n    {line}\n}}\n"), [])

    def test_ignores_tests(self):
        body = "fn a() { b.unwrap(); }\n"
        self.assertEqual(self.rules(body, "crates/core/tests/query.rs"), [])
        self.assertEqual(self.rules(f"#[cfg(test)]\nmod tests {{\n{body}}}\n"), [])

    def test_the_repository_matches_its_baseline(self):
        self.assertEqual(POLICY.violations(), [])


if __name__ == "__main__":
    unittest.main()
