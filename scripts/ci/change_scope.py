#!/usr/bin/env python3

import argparse
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
DOCUMENTATION = re.compile(r"docs/.*|\.claude/.*\.md|[^/]+\.md|crates/[^/]+/README\.md")


def touches_code(names):
    names = list(names)
    return not names or any(not DOCUMENTATION.fullmatch(name) for name in names)


def changed_names(base):
    diff = subprocess.run(
        ["git", "diff", "--name-only", "--no-renames", f"{base}...HEAD"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    return diff.stdout.splitlines()


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Print code=true unless a change touches documentation only."
    )
    parser.add_argument(
        "--base", required=True, help="base ref, or an empty value to check everything"
    )
    args = parser.parse_args(argv)
    code = not args.base or touches_code(changed_names(args.base))
    print(f"code={'true' if code else 'false'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
