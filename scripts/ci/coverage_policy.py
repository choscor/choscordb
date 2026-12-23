#!/usr/bin/env python3

import argparse
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
BASELINE = ROOT / "scripts/ci/coverage_baseline.json"
SCOPES = {
    "rust": re.compile(r"(?:^|/)crates/[^/]+/src/"),
    "cpp": re.compile(r"(?:^|(?<!/tests)/)desktop/"),
}


def line_coverage(report, scope):
    lines = {}
    source = None
    for record in report.splitlines():
        if record.startswith("SF:"):
            name = record[3:].replace("\\", "/")
            source = name if SCOPES[scope].search(name) else None
        elif record.startswith("DA:") and source is not None:
            number, hits = record[3:].split(",")[:2]
            key = (source, int(number))
            lines[key] = max(lines.get(key, 0), int(hits))
    if not lines:
        raise ValueError(f"the report has no {scope} source lines")
    return 100 * sum(hits > 0 for hits in lines.values()) / len(lines)


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Reject a coverage report that is below the recorded minimum."
    )
    parser.add_argument("scope", choices=sorted(SCOPES))
    parser.add_argument("report", type=Path)
    parser.add_argument("--baseline", type=Path, default=BASELINE)
    args = parser.parse_args(argv)
    try:
        actual = line_coverage(args.report.read_text(encoding="utf-8"), args.scope)
        minimum = json.loads(args.baseline.read_text(encoding="utf-8"))[args.scope]
    except (OSError, ValueError, KeyError) as error:
        print(f"coverage: {error}", file=sys.stderr)
        return 2
    print(f"{args.scope} line coverage: {actual:.2f}% (minimum {minimum}%)")
    if actual < minimum:
        print(
            f"coverage: {args.scope} is below its minimum; add tests for the new code",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
