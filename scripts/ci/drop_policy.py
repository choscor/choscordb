#!/usr/bin/env python3

from pathlib import Path
import re

from comment_policy import VENDORED_DIRECTORY
from ratchet import Kind, Ratchet, counted

PATTERNS = {
    "suppressions": re.compile(
        r"\b(?:let_underscore_must_use|unused_result_ok|let_underscore_future)\b"
    ),
    "bindings": re.compile(r"^\s*let\s+(?:mut\s+)?_[A-Za-z0-9]\w*\s*(?::[^=]*)?=(?!=)"),
}


def census(root):
    counts = {}
    for path in sorted((root / "crates").rglob("*.rs")):
        if VENDORED_DIRECTORY in path.relative_to(root).parts:
            continue
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        for kind, pattern in PATTERNS.items():
            hits = [
                number for number, line in enumerate(lines, 1) if pattern.search(line)
            ]
            if hits:
                relative = path.relative_to(root).as_posix()
                counts.setdefault(relative, {})[kind] = counted(hits)
    return counts


POLICY = Ratchet(
    title="Drop policy",
    description="Reject new Rust code that drops an error through a suppression or an underscore binding.",
    failure="A file has more dropped-error sites than the baseline permits, "
    "or the baseline is higher than the code.",
    baseline=Path(__file__).with_name("drop_policy_baseline.json"),
    kinds={
        "suppressions": Kind(
            "a lint suppression that lets a Result or must-use value drop",
            "propagate the error with ?, or return it to the caller",
        ),
        "bindings": Kind(
            "a named underscore binding, which hides a dropped Result from clippy",
            "give the value a real name and use it, or propagate the error with ?",
        ),
    },
    measure=census,
)
violations = POLICY.violations

if __name__ == "__main__":
    raise SystemExit(POLICY.main())
