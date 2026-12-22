#!/usr/bin/env python3

from pathlib import Path
import re

from ratchet import Kind, Ratchet, counted
from source_mask import desktop_files, rust_library_files

RUST_SLEEP = re.compile(r"(?<!fn )\b(?:sleep|sleep_ms|park_timeout)\s*\(")
CPP_SLEEP = re.compile(
    r"\b(?:sleep|msleep|usleep|nanosleep|sleep_for|sleep_until|Sleep|qSleep|qWait)\s*\(|"
    r"\bsingleShot\s*\(\s*(?!0\s*,)[\d.]"
)
CPP_PUMP = re.compile(r"\bprocessEvents\s*\(")


def hits(code, pattern):
    return [code.count("\n", 0, match.start()) + 1 for match in pattern.finditer(code)]


def census(root):
    counts = {}
    sources = [
        *(
            (path, code, (("delay", RUST_SLEEP),))
            for path, code in rust_library_files(root)
        ),
        *(
            (path, code, (("delay", CPP_SLEEP), ("pump", CPP_PUMP)))
            for path, code in desktop_files(root)
        ),
    ]
    for path, code, patterns in sources:
        for kind, pattern in patterns:
            if found := hits(code, pattern):
                counts.setdefault(path, {})[kind] = counted(found)
    return counts


POLICY = Ratchet(
    title="Wait policy",
    description="Reject new app code that waits for a fixed time instead of for an event.",
    failure="A file has more fixed waits than the baseline permits, "
    "or the baseline is higher than the code.",
    baseline=Path(__file__).with_name("wait_policy_baseline.json"),
    kinds={
        "delay": Kind(
            "wait for a fixed time",
            "wait for the event: a signal, a channel, a Condvar or a process exit; "
            "for a time limit use tokio::time::timeout or sleep_until with the deadline",
        ),
        "pump": Kind(
            "nested event loop turn",
            "return to the event loop and continue from the signal",
        ),
    },
    measure=census,
)

if __name__ == "__main__":
    raise SystemExit(POLICY.main())
