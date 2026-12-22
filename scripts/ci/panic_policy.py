#!/usr/bin/env python3

from pathlib import Path
import re

from ratchet import Kind, Ratchet, counted
from source_mask import rust_library_files

PATTERNS = {
    "unwrap": re.compile(r"\.\s*unwrap(?:_err)?\s*\(\s*\)"),
    "expect": re.compile(r"\.\s*expect(?:_err)?\s*\("),
    "panic": re.compile(r"\b(?:panic|unreachable|todo|unimplemented)!"),
    "index": re.compile(r"(?<=[\w)\]?])\[(?!\s*(?:\.\.)?\s*\])"),
}


def census(root):
    counts = {}
    for path, code in rust_library_files(root):
        for kind, pattern in PATTERNS.items():
            hits = [
                code.count("\n", 0, match.start()) + 1
                for match in pattern.finditer(code)
            ]
            if hits:
                counts.setdefault(path, {})[kind] = counted(hits)
    return counts


POLICY = Ratchet(
    title="Panic policy",
    description="Reject new Rust library code that can panic.",
    failure="A file has more calls that can panic than the baseline permits, "
    "or the baseline is higher than the code.",
    baseline=Path(__file__).with_name("panic_policy_baseline.json"),
    kinds={
        "unwrap": Kind(
            "unwrap in library code",
            "return a typed error with ?, or handle the empty case",
        ),
        "expect": Kind(
            "expect in library code",
            "return a typed error with ?, or handle the empty case",
        ),
        "panic": Kind(
            "panic macro in library code",
            "return a typed error",
        ),
        "index": Kind(
            "index or slice that can go out of range",
            "use get, first, last, split_at_checked, strip_prefix or an iterator",
        ),
    },
    measure=census,
)

if __name__ == "__main__":
    raise SystemExit(POLICY.main())
