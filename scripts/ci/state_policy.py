#!/usr/bin/env python3

from pathlib import Path
import re

from ratchet import Kind, Ratchet, counted
from source_mask import desktop_files, rust_library_files

MAX_FLAGS = 3
MACHINE = "_machine.rs"
STATE_ENUM = re.compile(r"\benum\s+(\w*(?:State|Phase))\b")
BOOL_MEMBERS = re.compile(r"^[ \t]+bool\s+(\w+_\b[^;()]*);", re.MULTILINE)
MEMBER = re.compile(r"(?:^|,)\s*\w+_(?=\s*(?:[={,]|$))")
RUST_TESTS = ("crates/*/tests/**/*.rs", "crates/*/src/**/*.rs")


def line_of(code, offset):
    return code.count("\n", 0, offset) + 1


def tested_tables(root):
    tables = set()
    for pattern in RUST_TESTS:
        for path in root.glob(pattern):
            text = path.read_text(encoding="utf-8")
            tables.update(re.findall(r'table::load\(\s*"(\w+)"', text))
            tables.update(re.findall(r'"[./]*specs/(\w+)/transitions\.json"', text))
    return tables


def modelled(root, family):
    folder = root / "specs" / family
    return (folder / "transitions.json").is_file() and any(folder.glob("*.cfg"))


def rust_census(root, tables):
    counts = {}
    for path, code in rust_library_files(root):
        if path.endswith(MACHINE):
            family = Path(path).name.removesuffix(MACHINE)
            if not (modelled(root, family) and family in tables):
                counts[path] = {"machine": counted([1])}
            continue
        for match in STATE_ENUM.finditer(code):
            counts.setdefault(path, {})[f"{match[1]} enum"] = counted(
                [line_of(code, match.start())]
            )
    return counts


def spec_census(root, tables):
    return {
        f"specs/{folder.name}": {"spec": counted([1])}
        for folder in sorted((root / "specs").glob("*/"))
        if not (modelled(root, folder.name) and folder.name in tables)
    }


def flag_census(root):
    counts = {}
    for path, code in desktop_files(root):
        lines = [
            line_of(code, match.start())
            for match in BOOL_MEMBERS.finditer(code)
            for _ in MEMBER.finditer(match[1])
        ]
        if len(lines) > MAX_FLAGS:
            counts[path] = {"flags": counted(lines)}
    return counts


def census(root):
    tables = tested_tables(root)
    return rust_census(root, tables) | spec_census(root, tables) | flag_census(root)


POLICY = Ratchet(
    title="State policy",
    description="Reject stateful code that has no model.",
    failure="Stateful code has no model or no conformance test, "
    "or the baseline is higher than the code.",
    baseline=Path(__file__).with_name("state_policy_baseline.json"),
    kinds={
        "machine": Kind(
            "state machine without a checked model",
            "add specs/<family> with a .cfg and transitions.json, "
            "and a Rust test that compares step with the table",
        ),
        "spec": Kind(
            "model that no Rust test compares with the code",
            "load its transitions.json in a Rust test",
        ),
        "enum": Kind(
            "state enum outside a state machine",
            "put the states and the step function in a *_machine.rs file with a model",
        ),
        "flags": Kind(
            "state flag in C++",
            "put the state in a Rust state machine and read it through the bridge",
            MAX_FLAGS,
        ),
    },
    measure=census,
)

if __name__ == "__main__":
    raise SystemExit(POLICY.main())
