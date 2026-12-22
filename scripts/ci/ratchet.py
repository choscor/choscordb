from dataclasses import dataclass
from pathlib import Path
from typing import Callable
import argparse
import json
import sys

ROOT = Path(__file__).resolve().parents[2]


@dataclass(frozen=True)
class Measure:
    value: int
    lines: tuple[int, ...]


def counted(hits):
    return Measure(len(hits), tuple(hits))


@dataclass(frozen=True)
class Kind:
    rule: str
    advice: str
    limit: int = 0


@dataclass(frozen=True)
class Ratchet:
    title: str
    description: str
    failure: str
    baseline: Path
    kinds: dict[str, Kind]
    measure: Callable

    def recorded(self):
        return json.loads(self.baseline.read_text(encoding="utf-8"))

    def kind(self, key):
        return self.kinds[key.rsplit(" ", 1)[-1]]

    def violations(self, root=ROOT, baseline=None):
        baseline = self.recorded() if baseline is None else baseline
        measured = self.measure(root)
        found = []
        for path in sorted(set(measured) | set(baseline)):
            current = measured.get(path, {})
            allowed = baseline.get(path, {})
            for key in [*current, *(key for key in allowed if key not in current)]:
                found.extend(self.compared(path, key, current.get(key), allowed))
        return found

    def compared(self, path, key, measure, allowed):
        kind = self.kind(key)
        subject = key.rpartition(" ")[0]
        prefix = f"{subject}: " if subject else ""
        value = measure.value if measure else 0
        permitted = max(kind.limit, allowed.get(key, 0))
        if value > permitted:
            size = f" ({value}, the limit is {permitted})" if kind.limit else ""
            return [
                {
                    "path": path,
                    "line": line,
                    "rule": f"{prefix}new {kind.rule}{size}",
                    "advice": kind.advice,
                }
                for line in measure.lines
            ]
        if key in allowed and value < allowed[key]:
            fix = (
                f"lower {path} {key} to {value}"
                if value > kind.limit
                else f"remove {path} {key}"
            )
            return [
                {
                    "path": path,
                    "line": measure.lines[0] if measure and measure.lines else 1,
                    "rule": f"stale baseline for {key}",
                    "advice": f"{fix} in {self.baseline.name}, or run this gate with --lower",
                }
            ]
        return []

    def lowered(self, root=ROOT, baseline=None):
        baseline = self.recorded() if baseline is None else baseline
        measured = self.measure(root)
        result = {}
        for path, allowed in baseline.items():
            current = measured.get(path, {})
            kept = {
                key: min(value, current[key].value)
                for key, value in allowed.items()
                if key in current and current[key].value > self.kind(key).limit
            }
            if kept:
                result[path] = kept
        return result

    def main(self, argv=None):
        parser = argparse.ArgumentParser(description=self.description)
        parser.add_argument(
            "--json", action="store_true", help="print findings as JSON"
        )
        parser.add_argument(
            "--lower",
            action="store_true",
            help="lower the baseline to the present values; it never raises a value",
        )
        args = parser.parse_args(argv)
        if args.lower:
            self.baseline.write_text(
                json.dumps(self.lowered(), indent=2, sort_keys=True) + "\n",
                encoding="utf-8",
            )
        found = self.violations()
        if args.json:
            print(json.dumps({"findings": found}, indent=2))
        for item in found:
            print(
                f"{item['path']}:{item['line']}: {item['rule']} ({item['advice']})",
                file=sys.stderr,
            )
        if found:
            print(f"{self.title}: FAIL. {self.failure}", file=sys.stderr)
            return 1
        print(f"{self.title}: PASS")
        return 0
