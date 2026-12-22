import unittest

from function_policy import DATA_SAFETY_FILES, POLICY, ROOT
from function_scan import cpp_functions, rust_functions
from policy_fixture import findings


def measured(functions):
    return [(item.name, item.line, item.lines, item.complexity) for item in functions]


class FunctionScanTest(unittest.TestCase):
    def test_measures_rust_functions_with_their_type(self):
        code = (
            "impl<T: Clone> Shape for Grid<T> {\n"
            "    fn area(&self) -> u32 {\n"
            "        let zero = self.side.map_or_else(|| 0, |side| side);\n"
            "        if zero > 1 && zero < 5 || zero == 9 {\n"
            "            return 1;\n"
            "        }\n"
            "        match zero {\n"
            "            0 => 1,\n"
            "            _ => 2,\n"
            "        }\n"
            "    }\n"
            "}\n"
            "trait Shape {\n    fn area(&self) -> u32;\n}\n"
            "fn free() {}\n"
        )
        self.assertEqual(
            measured(rust_functions(code)),
            [("Grid::area", 2, 10, 5), ("free", 16, 1, 1)],
        )

    def test_measures_cpp_functions(self):
        code = (
            "#define WRAP(a) { a }\n"
            "namespace choscordb {\n"
            "class Pane {\n"
            "public:\n"
            "    int size() const { return ready ? 1 : 0; }\n"
            "};\n"
            "Pane::Pane(int a)\n"
            "    : first_{a}, second_(a) {\n"
            "    for (;;)\n"
            "        run([] { return 1; });\n"
            "}\n"
            "void reset(int) {}\n"
            "void reset() {}\n"
            "}\n"
        )
        self.assertEqual(
            measured(cpp_functions(code)),
            [
                ("Pane::size", 5, 1, 2),
                ("Pane::Pane", 7, 5, 2),
                ("reset", 12, 1, 1),
                ("reset#2", 13, 1, 1),
            ],
        )


class FunctionPolicyTest(unittest.TestCase):
    def test_rejects_a_long_function_in_each_language(self):
        body = "    step();\n" * 60
        for path, head in (
            ("crates/core/src/a.rs", "fn run() {"),
            ("desktop/app/a.cpp", "void run() {"),
        ):
            with self.subTest(path=path):
                self.assertEqual(
                    findings(POLICY, {path: f"{head}\n{body}}}\n"}),
                    [(path, 1, "run: new long function (62, the limit is 60)")],
                )

    def test_limits_complexity_only_where_data_can_change(self):
        text = "fn run() {\n" + "    if a {}\n" * 15 + "}\n"
        path = "crates/driver-mysql/src/editing.rs"
        self.assertEqual(
            findings(POLICY, {path: text, "crates/core/src/a.rs": text}),
            [
                (
                    path,
                    1,
                    "run: new complex function in code that can change or lose data "
                    "(16, the limit is 15)",
                )
            ],
        )

    def test_each_data_safety_pattern_matches_a_file(self):
        for pattern in DATA_SAFETY_FILES:
            with self.subTest(pattern=pattern):
                self.assertTrue(list(ROOT.glob(pattern)))

    def test_the_repository_matches_its_baseline(self):
        self.assertEqual(POLICY.violations(), [])


if __name__ == "__main__":
    unittest.main()
