import shutil
import subprocess
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PINNED = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"][
    "channel"
]


@unittest.skipUnless(shutil.which("cmake"), "CMake is not installed")
class RustVersionTests(unittest.TestCase):
    def configure(self, script):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            compiler = root / "answer.cmake"
            compiler.write_text(script)
            module = (ROOT / "cmake/RustVersion.cmake").as_posix()
            (root / "CMakeLists.txt").write_text(
                "cmake_minimum_required(VERSION 3.28)\n"
                "project(RustVersion NONE)\n"
                "function(execute_process)\n"
                '  cmake_parse_arguments(PARSE_ARGV 0 call "" '
                '"OUTPUT_VARIABLE;ERROR_VARIABLE;RESULT_VARIABLE" "")\n'
                f"  include({compiler.as_posix()})\n"
                '  set(${call_OUTPUT_VARIABLE} "${answer}" PARENT_SCOPE)\n'
                '  set(${call_ERROR_VARIABLE} "${problem}" PARENT_SCOPE)\n'
                '  set(${call_RESULT_VARIABLE} "${code}" PARENT_SCOPE)\n'
                "endfunction()\n"
                f"include({module})\n"
                "choscordb_require_pinned_rust(rustc)\n"
            )
            return subprocess.run(
                ["cmake", "-S", root, "-B", root / "build"],
                capture_output=True,
                text=True,
            )

    def test_the_pinned_version_is_accepted(self):
        result = self.configure(
            f'set(answer "rustc {PINNED} (0 2026-01-01)")\nset(code 0)\n'
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_different_version_stops_the_build(self):
        result = self.configure(
            'set(answer "rustc 1.0.0 (0 2015-05-15)")\nset(code 0)\n'
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(f"The build needs Rust {PINNED}", result.stderr)
        self.assertIn("1.0.0", result.stderr)

    def test_a_failed_installation_stops_the_build_and_shows_the_reason(self):
        result = self.configure('set(problem "rolling back changes")\nset(code 1)\n')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("rolling back changes", result.stderr)


if __name__ == "__main__":
    unittest.main()
