#!/usr/bin/env python3

from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import fuzz


class FuzzTests(unittest.TestCase):
    def test_each_target_has_a_corpus_folder(self):
        library = (fuzz.ROOT / "crates/fuzz-targets/src/lib.rs").read_text()
        declared = re.findall(r'(?:\btarget\(|\bname: )"(\w+)"', library)
        self.assertEqual(sorted(declared), fuzz.target_names())

    def test_an_unknown_target_stops_before_the_build(self):
        with mock.patch.object(fuzz, "build") as build, mock.patch("sys.stderr"):
            with self.assertRaises(SystemExit):
                fuzz.main(["run", "no_such_target"])
        build.assert_not_called()

    def run_program(self, program):
        with tempfile.TemporaryDirectory() as folder:
            with mock.patch.object(fuzz, "WORK", Path(folder)):
                fake = Path(folder) / "fake"
                fake.write_text(f"#!{sys.executable}\n{program}\n")
                fake.chmod(0o755)
                with mock.patch("builtins.print"):
                    return fuzz.fuzz(fake, ["sql_text", "pin_file"], 0, 2)

    @unittest.skipIf(sys.platform == "win32", "libFuzzer runs on Linux and macOS")
    def test_only_a_target_with_a_fault_fails(self):
        self.assertEqual(self.run_program("raise SystemExit(0)"), [])
        self.assertEqual(
            self.run_program(
                "import os\n"
                "raise SystemExit(os.environ['CHOSCORDB_FUZZ_TARGET'] == 'pin_file')"
            ),
            ["pin_file"],
        )

    @unittest.skipIf(sys.platform == "win32", "libFuzzer runs on Linux and macOS")
    def test_only_a_timeout_that_repeats_is_a_fault(self):
        program = (
            "import sys\n"
            "if any(name.startswith('-max_total_time') for name in sys.argv):\n"
            "    print('Test unit written to /tmp/timeout-1')\n"
            "    raise SystemExit(70)\n"
        )
        self.assertEqual(self.run_program(program + "raise SystemExit(0)"), [])
        self.assertEqual(
            sorted(self.run_program(program + "raise SystemExit(70)")),
            ["pin_file", "sql_text"],
        )

    def test_a_private_run_names_only_the_target(self):
        with tempfile.TemporaryDirectory() as folder:
            with mock.patch.object(fuzz, "WORK", Path(folder)):
                (Path(folder) / "sql_text.log").write_text(
                    "panicked\nTest unit written to /secret/crash-1\n"
                )
                self.assertIn("/secret/crash-1", fuzz.summary("sql_text", 1))
                private = fuzz.summary("sql_text", 1, private=True)
        self.assertRegex(private, r"^sql_text: FAULT")
        self.assertNotRegex(private, "panicked|/secret")

    def test_a_failed_run_returns_an_error(self):
        with (
            mock.patch.object(fuzz, "build"),
            mock.patch.object(fuzz, "fuzz", return_value=["sql_text"]),
            mock.patch("builtins.print"),
        ):
            self.assertEqual(fuzz.main(["run", "sql_text"]), 1)

    def test_the_corpus_keeps_its_bytes_on_each_platform(self):
        attributes = subprocess.run(
            ["git", "check-attr", "text", "crates/fuzz-targets/corpus/sql_text/x"],
            check=True,
            cwd=fuzz.ROOT,
            text=True,
            stdout=subprocess.PIPE,
        ).stdout
        self.assertIn("text: unset", attributes)


if __name__ == "__main__":
    unittest.main()
