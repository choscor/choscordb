#!/usr/bin/env python3

from pathlib import Path
import argparse
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
TYPES = (
    "build",
    "chore",
    "ci",
    "docs",
    "feat",
    "fix",
    "perf",
    "refactor",
    "style",
    "test",
)
CONVENTIONAL = re.compile(
    rf"^(?:{'|'.join(TYPES)})(?:\([a-z0-9][a-z0-9._/-]*\))?!?: \S"
)
MERGE = re.compile(
    r"^Merge (?:(?:branch|commit|pull request|remote-tracking branch) \S"
    r"|[0-9a-f]{40} into [0-9a-f]{40}$)"
)


def subjects(root, base):
    result = subprocess.run(
        ["git", "log", "--format=%s", f"{base}..HEAD"],
        cwd=root,
        capture_output=True,
        text=True,
        check=True,
    )
    return result.stdout.splitlines()


def violations(root, base):
    return [
        {"subject": subject}
        for subject in subjects(root, base)
        if not CONVENTIONAL.match(subject) and not MERGE.match(subject)
    ]


def main(argv=None, root=ROOT):
    parser = argparse.ArgumentParser(
        description="Require Conventional Commits subjects on the commits after a base ref."
    )
    parser.add_argument("--base", default="origin/main", help="base ref of the range")
    args = parser.parse_args(argv)
    found = violations(root, args.base)
    for item in found:
        print(f"commit subject: {item['subject']}", file=sys.stderr)
    if found:
        print(
            "Commit policy: FAIL. Use `<type>(<scope>): <subject>` with a type in "
            f"{', '.join(TYPES)}.",
            file=sys.stderr,
        )
        return 1
    print("Commit policy: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
