import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest

import coverage_policy

RUST = """SF:/work/choscordb/crates/core/src/lib.rs
DA:1,4
DA:2,0
end_of_record
SF:/work/choscordb/crates/core/src/lib.rs
DA:2,1
DA:3,0
DA:4,0
end_of_record
SF:/work/choscordb/crates/core/tests/actor.rs
DA:1,1
end_of_record
"""
CPP = """SF:/work/choscordb/desktop/app/main_window.cpp
DA:1,1
DA:2,0
end_of_record
SF:/work/choscordb/tests/desktop/window_test.cpp
DA:1,1
end_of_record
"""


class CoveragePolicyTest(unittest.TestCase):
    def check(self, scope, report, minimum):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "report.lcov"
            path.write_text(report, encoding="utf-8")
            baseline = Path(directory) / "baseline.json"
            baseline.write_text(json.dumps(minimum), encoding="utf-8")
            output = io.StringIO()
            with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
                code = coverage_policy.main(
                    [scope, str(path), "--baseline", str(baseline)]
                )
            return code, output.getvalue()

    def test_only_production_lines_count_and_duplicates_merge(self):
        self.assertEqual(coverage_policy.line_coverage(RUST, "rust"), 50)
        self.assertEqual(coverage_policy.line_coverage(CPP, "cpp"), 50)

    def test_the_minimum_is_inclusive(self):
        self.assertEqual(self.check("rust", RUST, {"rust": 50})[0], 0)
        code, output = self.check("rust", RUST, {"rust": 50.1})
        self.assertEqual(code, 1)
        self.assertIn("rust is below its minimum", output)

    def test_an_empty_report_or_a_missing_minimum_is_an_error(self):
        self.assertEqual(self.check("cpp", RUST, {"cpp": 0})[0], 2)
        self.assertEqual(self.check("cpp", CPP, {"rust": 0})[0], 2)

    def test_each_scope_has_a_recorded_minimum(self):
        minimum = json.loads(coverage_policy.BASELINE.read_text(encoding="utf-8"))
        self.assertEqual(set(minimum), set(coverage_policy.SCOPES))


if __name__ == "__main__":
    unittest.main()
