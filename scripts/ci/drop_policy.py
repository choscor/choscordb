#!/usr/bin/env python3

from pathlib import Path
import argparse
import json
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
BASELINE = Path(__file__).with_name("drop_policy_baseline.json")
KINDS = {
    "suppressions": (
        re.compile(
            r"\b(?:let_underscore_must_use|unused_result_ok|let_underscore_future)\b"
        ),
        "a lint suppression that lets a Result or must-use value drop",
        "propagate the error with ?, or return it to the caller",
    ),
    "bindings": (
        re.compile(r"^\s*let\s+(?:mut\s+)?_[A-Za-z0-9]\w*\s*(?::[^=]*)?=(?!=)"),
        "a named underscore binding, which hides a dropped Result from clippy",
        "give the value a real name and use it, or propagate the error with ?",
    ),
}


def finding(path, line, rule, advice):
    return {"path": path, "line": line, "rule": rule, "advice": advice}


def census(root):
    counts = {}
    crates = root / "crates"
    if not crates.is_dir():
        return counts
    for path in sorted(crates.rglob("*.rs")):
        relative = path.relative_to(root).as_posix()
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        for kind, (pattern, _, _) in KINDS.items():
            hits = [
                number for number, line in enumerate(lines, 1) if pattern.search(line)
            ]
            if hits:
                counts.setdefault(relative, {})[kind] = hits
    return counts


def violations(root=ROOT, baseline=None):
    if baseline is None:
        baseline = json.loads(BASELINE.read_text(encoding="utf-8"))
    found = []
    counts = census(root)
    for relative in sorted(set(counts) | set(baseline)):
        for kind, (_, rule, advice) in KINDS.items():
            hits = counts.get(relative, {}).get(kind, [])
            allowed = baseline.get(relative, {}).get(kind, 0)
            if len(hits) > allowed:
                found.extend(
                    finding(relative, line, f"new {rule}", advice) for line in hits
                )
            elif len(hits) < allowed:
                found.append(
                    finding(
                        relative,
                        1,
                        f"stale baseline for {kind}",
                        f"lower {relative} {kind} to {len(hits)} in {BASELINE.name}",
                    )
                )
    return found


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Reject new Rust code that drops an error through a suppression or an underscore binding."
    )
    parser.add_argument("--json", action="store_true", help="print findings as JSON")
    args = parser.parse_args(argv)
    found = violations()
    if args.json:
        print(json.dumps({"findings": found}, indent=2))
    for item in found:
        print(
            f"{item['path']}:{item['line']}: {item['rule']} ({item['advice']})",
            file=sys.stderr,
        )
    if found:
        print(
            "Drop policy: FAIL. A file has more dropped-error sites than "
            f"{BASELINE.name} permits, or the baseline is higher than the code.",
            file=sys.stderr,
        )
        return 1
    print("Drop policy: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
