import sys
import unittest
from unittest.mock import patch

import desktop


class NativeArchitectureTest(unittest.TestCase):
    def test_translated_macos_configures_the_physical_arm_host(self):
        with (
            patch.object(sys, "argv", ["desktop.py", "build"]),
            patch.object(desktop.platform, "system", return_value="Darwin"),
            patch.object(desktop.platform, "machine", return_value="x86_64"),
            patch.object(desktop.subprocess, "check_output", return_value="1\n"),
            patch.object(desktop, "run") as run,
        ):
            desktop.main()
        configure = run.call_args_list[0].args[0]
        self.assertIn("-DCMAKE_OSX_ARCHITECTURES=arm64", configure)
        self.assertIn("-DCHOSCORDB_BUILD_PERFORMANCE_PROBE=ON", configure)
        self.assertNotIn("-DCMAKE_OSX_ARCHITECTURES=x86_64", configure)
        self.assertFalse(any("FLAGS_RELEASE=" in flag for flag in configure))
        self.assertEqual(run.call_args_list[1].args[0][-2:], ["--parallel", "2"])

    def test_intel_macos_keeps_a_native_intel_target(self):
        with (
            patch.object(sys, "argv", ["desktop.py", "build"]),
            patch.object(desktop.platform, "system", return_value="Darwin"),
            patch.object(desktop.platform, "machine", return_value="x86_64"),
            patch.object(desktop.subprocess, "check_output", return_value="0\n"),
            patch.object(desktop, "run") as run,
        ):
            desktop.main()
        self.assertIn("-DCMAKE_OSX_ARCHITECTURES=x86_64", run.call_args_list[0].args[0])


class QtPackageTest(unittest.TestCase):
    def test_windows_uses_the_folder_that_holds_only_its_architecture(self):
        with patch.object(desktop, "QT_VERSION", "6.12.1"):
            self.assertEqual(
                desktop.qt_package("windows", "win64_msvc2022_64"),
                [
                    "install-tool",
                    "windows",
                    "desktop",
                    "qt6_6121/qt6_6121_msvc2022_64",
                    "qt.qt6.6121.win64_msvc2022_64",
                ],
            )

    def test_other_hosts_use_the_qt_command(self):
        for host, architecture in (("mac", "clang_64"), ("linux", "linux_gcc_64")):
            self.assertEqual(
                desktop.qt_package(host, architecture),
                ["install-qt", host, "desktop", desktop.QT_VERSION, architecture],
            )
