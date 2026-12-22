#!/usr/bin/env python3

import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
CRATE = ROOT / "fuzz"
CORPUS = ROOT / "crates/fuzz-targets/corpus"
WORK = ROOT / "build/fuzz"
BINARY = "choscordb-fuzz"
COVERAGE_FLAGS = (
    "-Cpasses=sancov-module",
    "-Cllvm-args=-sanitizer-coverage-level=4",
    "-Cllvm-args=-sanitizer-coverage-inline-8bit-counters",
    "-Cllvm-args=-sanitizer-coverage-pc-table",
    "-Cllvm-args=-sanitizer-coverage-trace-compares",
    "-Ccodegen-units=1",
    "-Zsanitizer=address",
)
MAX_INPUT_BYTES = 64 * 1024
INPUT_TIMEOUT_SECONDS = 20
MEMORY_LIMIT_MB = 3072
ALLOCATION_LIMIT_MB = 1024 * 1024
EXIT_GRACE_SECONDS = 120
TIMEOUT_EXIT_CODE = 70


def target_names():
    return sorted(path.name for path in CORPUS.iterdir() if path.is_dir())


def host_triple():
    details = subprocess.run(
        ["rustc", "-vV"], check=True, cwd=ROOT, text=True, stdout=subprocess.PIPE
    ).stdout
    return next(
        line.removeprefix("host: ")
        for line in details.splitlines()
        if line.startswith("host: ")
    )


def build():
    triple = host_triple()
    shutil.copyfile(ROOT / "Cargo.lock", CRATE / "Cargo.lock")
    environment = {
        **os.environ,
        "RUSTC_BOOTSTRAP": "1",
        "RUSTFLAGS": " ".join(COVERAGE_FLAGS),
        "CARGO_TARGET_DIR": str(WORK / "target"),
    }
    command = ["cargo", "build", "--release", "--target", triple]
    print(f"Running: {' '.join(command)} (in {CRATE.name}/)", flush=True)
    subprocess.run(command, check=True, cwd=CRATE, env=environment)
    return WORK / "target" / triple / "release" / BINARY


def fuzz_environment(target, scratch):
    return {
        **os.environ,
        "CHOSCORDB_FUZZ_TARGET": target,
        "ASAN_OPTIONS": "detect_leaks=0:detect_odr_violation=0:allocator_may_return_null=1",
        "RUST_BACKTRACE": "1",
        "TMPDIR": str(scratch),
    }


def limits():
    return [
        f"-timeout={INPUT_TIMEOUT_SECONDS}",
        f"-rss_limit_mb={MEMORY_LIMIT_MB}",
        f"-malloc_limit_mb={ALLOCATION_LIMIT_MB}",
        f"-max_len={MAX_INPUT_BYTES}",
    ]


def scratch_root():
    shared_memory = Path("/dev/shm")
    return shared_memory if shared_memory.is_dir() else None


def fuzz_one(binary, target, seconds, scratch):
    found = WORK / "corpus" / target
    crashes = WORK / "crashes" / target
    for folder in (found, crashes):
        folder.mkdir(parents=True, exist_ok=True)
    log = WORK / f"{target}.log"
    command = [
        str(binary),
        str(found),
        str(CORPUS / target),
        f"-max_total_time={seconds}",
        f"-artifact_prefix={crashes}/",
        "-print_final_stats=1",
        *limits(),
    ]
    with log.open("wb") as output:
        return subprocess.Popen(
            command,
            cwd=scratch,
            env=fuzz_environment(target, scratch),
            stdout=output,
            stderr=subprocess.STDOUT,
        )


def fuzz(binary, targets, seconds, jobs, private=False):
    waiting, running, failed = [(target, seconds) for target in targets], {}, []
    with tempfile.TemporaryDirectory(dir=scratch_root()) as scratch:
        while waiting or running:
            while waiting and len(running) < jobs:
                target, left = waiting.pop(0)
                folder = Path(scratch) / target
                folder.mkdir(exist_ok=True)
                print(f"Fuzzing {target} for {left} s", flush=True)
                process = fuzz_one(binary, target, left, folder)
                running[target] = (process, time.monotonic() + left)
            time.sleep(0.5)
            for target, (process, end) in list(running.items()):
                late = time.monotonic() > end + EXIT_GRACE_SECONDS
                if process.poll() is None and not late:
                    continue
                if process.poll() is None:
                    process.kill()
                    process.wait()
                del running[target]
                if process.returncode == TIMEOUT_EXIT_CODE and passes_again(
                    binary, target
                ):
                    print(
                        f"{target}: a slow input passed when it ran again", flush=True
                    )
                    left = int(end - time.monotonic())
                    if left > 0:
                        waiting.append((target, left))
                    continue
                if process.returncode != 0:
                    failed.append(target)
                print(summary(target, process.returncode, private), flush=True)
    return failed


def saved_input(log):
    saved = [
        line.rsplit(" ", 1)[-1]
        for line in log.splitlines()
        if "Test unit written to" in line
    ]
    return saved[-1] if saved else None


def read_log(target):
    return (WORK / f"{target}.log").read_text(encoding="utf-8", errors="replace")


def passes_again(binary, target):
    saved = saved_input(read_log(target))
    return saved is not None and replay(binary, target, [saved]) == 0


def summary(target, code, private=False):
    log = read_log(target)
    if code == 0:
        runs = [
            line.split()[-1]
            for line in log.splitlines()
            if line.startswith("stat::number_of_executed_units")
        ]
        return f"{target}: no fault in {runs[-1] if runs else 'an unknown number of'} inputs"
    if private:
        return f"{target}: FAULT. Run this target on your computer to see it."
    saved = saved_input(log) or "no saved input"
    return f"{target}: FAULT, {saved}\n{log[-6000:]}"


def replay(binary, target, inputs):
    with tempfile.TemporaryDirectory(dir=scratch_root()) as scratch:
        return subprocess.run(
            [str(binary), *limits(), *(str(Path(path).resolve()) for path in inputs)],
            cwd=scratch,
            env=fuzz_environment(target, scratch),
        ).returncode


def minimize(binary, targets):
    for target in targets:
        kept = WORK / "minimized" / target
        shutil.rmtree(kept, ignore_errors=True)
        kept.mkdir(parents=True)
        with tempfile.TemporaryDirectory(dir=scratch_root()) as scratch:
            sources = [CORPUS / target, WORK / "corpus" / target]
            subprocess.run(
                [
                    str(binary),
                    "-merge=1",
                    *limits(),
                    str(kept),
                    *(str(source) for source in sources if source.is_dir()),
                ],
                check=True,
                cwd=scratch,
                env=fuzz_environment(target, scratch),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
        inputs = list(kept.iterdir())
        size = sum(path.stat().st_size for path in inputs)
        print(f"{target}: {len(inputs)} inputs, {size} bytes in {kept}", flush=True)


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Fuzz the Rust code that reads data from servers and files."
    )
    commands = parser.add_subparsers(dest="command", required=True)
    run = commands.add_parser("run", help="search for new faults")
    run.add_argument("--seconds", type=int, default=60, help="time for each target")
    run.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    run.add_argument(
        "--private", action="store_true", help="name only the targets that have a fault"
    )
    run.add_argument("targets", nargs="*")
    again = commands.add_parser("replay", help="run saved inputs one time")
    again.add_argument("target")
    again.add_argument("inputs", nargs="+")
    smaller = commands.add_parser("minimize", help="keep the inputs that add coverage")
    smaller.add_argument("targets", nargs="*")
    args = parser.parse_args(argv)
    chosen = [args.target] if args.command == "replay" else args.targets
    unknown = sorted(set(chosen) - set(target_names()))
    if unknown:
        parser.error(
            f"unknown target {', '.join(unknown)}; use {', '.join(target_names())}"
        )
    binary = build()
    if args.command == "replay":
        return replay(binary, args.target, args.inputs)
    targets = chosen or target_names()
    if args.command == "minimize":
        minimize(binary, targets)
        return 0
    failed = fuzz(binary, targets, args.seconds, args.jobs, args.private)
    if failed:
        print(f"Fuzzing: FAIL. Faults in {', '.join(failed)}.", file=sys.stderr)
        return 1
    print("Fuzzing: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
