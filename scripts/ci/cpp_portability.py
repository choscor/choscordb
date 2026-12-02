#!/usr/bin/env python3

import argparse
from pathlib import Path
import re
import sys

from quality import CPP_SUFFIXES


ROOT = Path(__file__).resolve().parents[2]
QWIDGET_MEMBER_NAME = re.compile(
    r"(?:\b(?:auto|const|[A-Z]\w*(?:<[^<>;]*>)?)\s*[*&]*\s+|[*&]\s*)(data)\s*(?=[=;,){])"
)


def violations(root):
    problems = []
    for path in sorted((root / "desktop").rglob("*")):
        if not path.is_file() or path.suffix not in CPP_SUFFIXES:
            continue
        for line_number, line in enumerate(
            path.read_text(encoding="utf-8").splitlines(), 1
        ):
            if QWIDGET_MEMBER_NAME.search(line):
                problems.append(
                    f"{path.relative_to(root).as_posix()}:{line_number}: a variable named "
                    "data hides the QWidget::data member and fails MSVC C4458 (rename it)"
                )
    return problems


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Reject C++ names that only MSVC or GCC reject in a macOS build."
    )
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args(argv)
    problems = violations(args.root)
    if problems:
        print("\n".join(problems), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
