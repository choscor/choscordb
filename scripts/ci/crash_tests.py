#!/usr/bin/env python3

import argparse
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SEEDS = {"main": "1-3", "release": "1-25"}
SMALL_DISK = "size=2m,mode=1777"


def administrator(command):
    return command if os.geteuid() == 0 else ["sudo", "--non-interactive", *command]


def test_command():
    return [
        "cargo",
        "test",
        "--package",
        "choscordb-crash-tests",
        "--locked",
        "--no-fail-fast",
        "--",
        "--ignored",
        "--test-threads=1",
    ]


def run_tests(level):
    with tempfile.TemporaryDirectory(prefix="choscordb-small-disk-") as disk:
        mount = ["mount", "-t", "tmpfs", "-o", SMALL_DISK, "tmpfs", disk]
        subprocess.run(administrator(mount), check=True)
        try:
            environment = {
                **os.environ,
                "CHOSCORDB_SMALL_DISK": disk,
                "CHOSCORDB_CRASH_SEEDS": os.environ.get(
                    "CHOSCORDB_CRASH_SEEDS", SEEDS[level]
                ),
            }
            return subprocess.run(test_command(), cwd=ROOT, env=environment).returncode
        finally:
            subprocess.run(administrator(["umount", disk]), check=True)


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Stop the engine at each write, fail each write and fill a small disk."
    )
    parser.add_argument("level", choices=sorted(SEEDS))
    args = parser.parse_args(argv)
    if platform.system() != "Linux":
        print("crash-tests: run this stage on Linux", file=sys.stderr)
        return 2
    if shutil.which("strace") is None:
        print("crash-tests: install strace, for example apt-get install strace")
        return 2
    return run_tests(args.level)


if __name__ == "__main__":
    sys.exit(main())
