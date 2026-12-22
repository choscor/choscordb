#!/usr/bin/env python3

import argparse
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile

import desktop

ROOT = Path(__file__).resolve().parents[2]
BASELINE = ROOT / "tests/performance/baseline.json"
MIB = 1024 * 1024

SCENARIOS = {
    "browse": "browse_keeps_memory_flat",
    "sort_filter": "sort_and_filter_keep_memory_flat",
    "export": "exports_keep_memory_flat",
    "import": "imports_and_sql_files_keep_memory_flat",
    "connections": "many_connections_share_one_memory_budget",
    "open_results": "many_open_results_stay_inside_the_memory_budget",
    "cancel": "cancel_ends_a_long_query_inside_the_grace_period",
    "long_session": "a_long_session_does_not_leak",
    "catalog": "a_large_catalog_loads_in_pages",
    "sql_text": "sql_text_work_grows_in_line_with_the_document",
}
COUNTED = (
    "browse",
    "sort_filter",
    "export",
    "import",
    "connections",
    "catalog",
    "sql_text",
)
SERVER_SCENARIO = "postgres_connections_browse_large_results_with_flat_memory"
SOAK_SCENARIO = "a_session_of_hours_keeps_memory_files_and_threads_flat"

TOLERANCES = {
    "instructions": 0.10,
    "allocated_bytes": 0.10,
    "peak_heap_bytes": 0.25,
    "peak_rss_bytes": 0.35,
}
APP_MEMORY = (
    "idle_rss_bytes",
    "connected_sqlite_rss_bytes",
    "sampled_browse_peak_rss_bytes",
    "session_end_rss_bytes",
)
APP_TOLERANCE = 0.25
APP_RUNS = 3
NOISE_BYTES = MIB
BLOCK_LIMIT_MS = 100
SESSION_GROWTH_BYTES = 16 * MIB
SOAK_GROWTH_BYTES = 32 * MIB


def compare(measured, baseline, tolerances):
    failures, improvements = [], []
    if set(measured) != set(baseline):
        changed = sorted(set(measured) ^ set(baseline))
        failures.append(f"the baseline and the measurement differ in {changed}")
    for name in sorted(set(measured) & set(baseline)):
        if set(measured[name]) != set(baseline[name]):
            failures.append(f"{name}: the metrics differ from the baseline")
            continue
        for metric, value in sorted(measured[name].items()):
            expected, tolerance = baseline[name][metric], tolerances[metric]
            line = (
                f"{name} {metric}: {value:,} against {expected:,} "
                f"({(value / expected - 1) * 100:+.1f}%, limit {tolerance * 100:.0f}%)"
            )
            if metric.endswith("_bytes") and abs(value - expected) < NOISE_BYTES:
                continue
            if value > expected * (1 + tolerance):
                failures.append(line)
            elif value < expected * (1 - tolerance):
                improvements.append(line)
    return failures, improvements


def app_failures(reports, baseline):
    failures = []
    memory = {
        "app": {key: int(min(r[key] for r in reports)) for key in baseline["memory"]}
    }
    slower, _ = compare(
        memory, {"app": baseline["memory"]}, dict.fromkeys(APP_MEMORY, APP_TOLERANCE)
    )
    failures += slower
    calibration = min(r["calibration_ms"] for r in reports)
    scale = max(1.0, calibration / baseline["calibration_ms"])
    limit = BLOCK_LIMIT_MS * scale
    for phase in sorted(reports[0]["phase_blocked_p90_ms"]):
        blocked = min(r["phase_blocked_p90_ms"][phase] for r in reports)
        if blocked > limit:
            failures.append(
                f"{phase}: one event blocks the interface for {blocked:.0f} ms, "
                f"limit {limit:.0f} ms"
            )
    growth = min(session_growth(r) for r in reports)
    if growth > SESSION_GROWTH_BYTES:
        failures.append(f"the app session kept {growth:,} more bytes of memory")
    objects = min(r["session_end_objects"] - r["session_warm_objects"] for r in reports)
    if objects > 0:
        failures.append(f"the app session kept {objects} more Qt objects")
    return failures


def session_growth(report):
    return int(report["session_end_rss_bytes"] - report["session_warm_rss_bytes"])


def engine_binary():
    environment = {
        **os.environ,
        "CARGO_PROFILE_RELEASE_LTO": "off",
        "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "16",
        "CARGO_TARGET_DIR": str(ROOT / "target/performance"),
    }
    command = [
        "cargo",
        "test",
        "--release",
        "--locked",
        "-p",
        "choscordb-core",
        "--test",
        "load",
        "--no-run",
        "--message-format=json",
    ]
    print("Running:", subprocess.list2cmdline(command), flush=True)
    output = subprocess.run(
        command, cwd=ROOT, env=environment, check=True, stdout=subprocess.PIPE
    ).stdout
    for line in output.splitlines():
        artifact = json.loads(line)
        if artifact.get("executable") and artifact["target"]["name"] == "load":
            return artifact["executable"]
    raise RuntimeError("Cargo did not build the load tests")


def run_scenario(binary, test, level, *, ignored=False, prefix=(), environment=None):
    with tempfile.TemporaryDirectory(prefix="choscordb-load-") as directory:
        report = Path(directory) / "report.json"
        command = [*prefix, binary, "--exact", test, "--nocapture"]
        if ignored:
            command.append("--ignored")
        process = subprocess.Popen(
            command,
            cwd=ROOT / "crates/core",
            env={
                **os.environ,
                **(environment or {}),
                "CHOSCORDB_LOAD_LEVEL": level,
                "CHOSCORDB_LOAD_REPORT": str(report),
            },
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        output = process.stdout.read()
        _, status, usage = os.wait4(process.pid, 0)
        process.returncode = os.waitstatus_to_exitcode(status)
        if process.returncode or not report.is_file():
            raise RuntimeError(f"{test} failed at the {level} level:\n{output}")
        return json.loads(report.read_text()), usage.ru_maxrss * 1024, output


def count_instructions(binary, test):
    prefix = [
        "valgrind",
        "--tool=cachegrind",
        "--cache-sim=no",
        "--cachegrind-out-file=/dev/null",
    ]
    _, _, output = run_scenario(binary, test, "light", prefix=prefix)
    count = re.search(r"I\s+refs:\s+([\d,]+)", output)
    if count is None:
        raise RuntimeError(f"Valgrind did not count the instructions of {test}")
    return int(count.group(1).replace(",", ""))


def measure_engine(binary):
    measured = {}
    for name, test in SCENARIOS.items():
        report, resident, _ = run_scenario(binary, test, "full")
        measured[name] = {
            "allocated_bytes": report["allocated_bytes"],
            "peak_heap_bytes": report["peak_heap_bytes"],
            "peak_rss_bytes": resident,
        }
        if name in COUNTED:
            measured[name]["instructions"] = count_instructions(binary, test)
        print(name, json.dumps(measured[name]), flush=True)
    return measured


def report_result(failures, improvements=()):
    for line in improvements:
        print(f"improved, record it with --update: {line}")
    for line in failures:
        print(f"performance: {line}", file=sys.stderr)
    if failures:
        print(
            "Find the change that causes this. Use --update only for a cost that the "
            "change explains.",
            file=sys.stderr,
        )
    return 1 if failures else 0


def recorded(section):
    return json.loads(BASELINE.read_text())[section]


def save(section, value):
    baseline = json.loads(BASELINE.read_text()) if BASELINE.is_file() else {}
    baseline[section] = value
    BASELINE.write_text(json.dumps(baseline, indent=2, sort_keys=True) + "\n")
    print(f"Recorded the {section} baseline in {BASELINE.relative_to(ROOT)}")
    return 0


def engine(args):
    if shutil.which("valgrind") is None:
        print("Install Valgrind: sudo apt-get install -y valgrind", file=sys.stderr)
        return 2
    measured = measure_engine(engine_binary())
    if args.update:
        return save("engine", measured)
    return report_result(*compare(measured, recorded("engine"), TOLERANCES))


def app(args):
    with tempfile.TemporaryDirectory(prefix="choscordb-app-") as directory:
        reports = [
            desktop.run(
                args.probe.resolve(strict=True), Path(directory) / "r.json", 300
            )
            for _ in range(APP_RUNS)
        ]
    for report in reports:
        kept = {key: report[key] for key in (*APP_MEMORY, "calibration_ms")}
        print(json.dumps({**kept, "blocked_ms": report["phase_blocked_p90_ms"]}))
    if args.update:
        memory = {key: int(min(r[key] for r in reports)) for key in APP_MEMORY}
        calibration = min(r["calibration_ms"] for r in reports)
        return save("app", {"memory": memory, "calibration_ms": calibration})
    return report_result(app_failures(reports, recorded("app")))


def load(_args):
    binary = engine_binary()
    for test in SCENARIOS.values():
        report, resident, _ = run_scenario(binary, test, "release")
        print(json.dumps({**report, "peak_rss_bytes": resident}), flush=True)
    report, resident, _ = run_scenario(binary, SERVER_SCENARIO, "release", ignored=True)
    print(json.dumps({**report, "peak_rss_bytes": resident}), flush=True)
    return 0


def soak(args):
    environment = {"CHOSCORDB_LOAD_SOAK_MINUTES": str(args.minutes)}
    _, _, output = run_scenario(
        engine_binary(), SOAK_SCENARIO, "release", ignored=True, environment=environment
    )
    print(output)
    return 0


def app_soak(args):
    with tempfile.TemporaryDirectory(prefix="choscordb-app-") as directory:
        report = desktop.run(
            args.probe.resolve(strict=True),
            Path(directory) / "report.json",
            (args.minutes + 10) * 60,
            args.minutes,
        )
    print(json.dumps({k: v for k, v in report.items() if k.startswith("session_")}))
    failures = []
    if session_growth(report) > SOAK_GROWTH_BYTES:
        failures.append(
            f"the app kept {session_growth(report):,} more bytes after "
            f"{report['session_cycles']:,.0f} cycles"
        )
    if report["session_end_objects"] > report["session_warm_objects"]:
        failures.append("the app kept more Qt objects after the session")
    return report_result(failures)


def positive(value):
    minutes = int(value)
    if minutes < 1:
        raise argparse.ArgumentTypeError("the duration must be positive")
    return minutes


def main():
    parser = argparse.ArgumentParser(
        description="Compare the engine and the app with the recorded performance baseline."
    )
    commands = parser.add_subparsers(required=True)
    command = commands.add_parser(
        "engine", help="instructions and memory of the engine"
    )
    command.add_argument("--update", action="store_true")
    command.set_defaults(run=engine)
    command = commands.add_parser("app", help="memory and blocked time of the app")
    command.add_argument("probe", type=Path)
    command.add_argument("--update", action="store_true")
    command.set_defaults(run=app)
    command = commands.add_parser("load", help="the heavy load, with PostgreSQL")
    command.set_defaults(run=load)
    command = commands.add_parser("soak", help="a long engine session, with PostgreSQL")
    command.add_argument("minutes", type=positive)
    command.set_defaults(run=soak)
    command = commands.add_parser("app-soak", help="a long app session")
    command.add_argument("probe", type=Path)
    command.add_argument("minutes", type=positive)
    command.set_defaults(run=app_soak)
    args = parser.parse_args()
    if platform.system() != "Linux":
        parser.error("the baseline is for Linux")
    return args.run(args)


if __name__ == "__main__":
    sys.exit(main())
