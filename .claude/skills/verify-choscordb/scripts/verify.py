#!/usr/bin/env python3

import argparse
import datetime
import json
import os
from pathlib import Path
import shutil
import signal
import sqlite3
import subprocess
import sys
import time

REPO = Path(__file__).resolve().parents[4]
SKILL = Path(__file__).resolve().parent
BUILD = REPO / "build" / "dev"
BINARY = BUILD / "choscordb.app" / "Contents" / "MacOS" / "choscordb"
VERIFY = REPO / "build" / "verify"
RUNS = VERIFY / "runs"
EVIDENCE = VERIFY / "evidence"
AX_BINARY = VERIFY / "bin" / "choscordb-ax"
AX_SOURCE = SKILL / "ax.swift"
CURRENT = VERIFY / "current"
APP_ID = "com.choscor.ChoscorDB"
REAL_DATA = Path.home() / "Library" / "Application Support" / APP_ID
SEED = REPO / "examples" / "databases" / "setup_sqlite.py"
DATA_OVERRIDE = "CHOSCORDB_TEST_DATA_DIR"


def fail(message):
    print(f"FAIL: {message}", file=sys.stderr)
    raise SystemExit(1)


def run_id(args):
    if getattr(args, "run", None):
        return args.run
    if not CURRENT.is_file():
        fail("no current run; pass --run or start one with launch")
    return CURRENT.read_text(encoding="utf-8").strip()


def state_path(identifier):
    return RUNS / identifier / "state.json"


def load_state(args):
    identifier = run_id(args)
    path = state_path(identifier)
    if not path.is_file():
        fail(f"run {identifier} has no state at {path}")
    return json.loads(path.read_text(encoding="utf-8"))


def storage_of(state):
    return Path(state["data_dir"]) / "choscordb.sqlite"


def real_data_fingerprint():
    if not REAL_DATA.exists():
        return {"exists": False}
    entries = {}
    for child in sorted(REAL_DATA.iterdir()):
        stat = child.stat()
        entries[child.name] = [stat.st_size, stat.st_mtime_ns]
    return {"exists": True, "entries": entries}


def process_command(pid):
    completed = subprocess.run(
        ["ps", "-o", "comm=", "-p", str(pid)], capture_output=True, text=True, check=False
    )
    return completed.stdout.strip()


def owns(state):
    command = process_command(state["pid"])
    return bool(command) and Path(command).resolve() == Path(state["binary"]).resolve()


def ensure_ax():
    if AX_BINARY.is_file() and AX_BINARY.stat().st_mtime >= AX_SOURCE.stat().st_mtime:
        return
    AX_BINARY.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["swiftc", "-O", str(AX_SOURCE), "-o", str(AX_BINARY)], check=True)


def ax(pid, *arguments, check=True):
    ensure_ax()
    completed = subprocess.run(
        [str(AX_BINARY), arguments[0], str(pid), *arguments[1:]],
        capture_output=True,
        text=True,
        check=False,
    )
    if check and completed.returncode:
        fail(f"ax {' '.join(arguments)}: {completed.stderr.strip()}")
    return completed


def tree(pid):
    output = ax(pid, "tree").stdout
    return [json.loads(line) for line in output.splitlines() if line.strip()]


def leaf(node):
    return node["identifier"].rsplit(".", 1)[-1]


def command_build(args):
    if not (BUILD / "build.ninja").is_file():
        subprocess.run(
            ["cmake", "--preset", "dev", f"-DCMAKE_PREFIX_PATH={args.prefix}"], cwd=REPO, check=True
        )
    target = [] if args.all else ["--target", "choscordb"]
    subprocess.run(["cmake", "--build", "--preset", "dev", *target], cwd=REPO, check=True)
    ensure_ax()
    print(f"built {BINARY}")
    print(f"built {AX_BINARY}")


def wait_ready(state, timeout):
    deadline = time.monotonic() + timeout
    last = "no window yet"
    while time.monotonic() < deadline:
        if not owns(state):
            fail(f"pid {state['pid']} exited during launch; see {state['stderr']}")
        windows = json.loads(ax(state["pid"], "windows").stdout or "[]")
        if windows and storage_of(state).is_file():
            names = {leaf(node) for node in tree(state["pid"])}
            if "navigatorAddConnection" in names:
                return windows
            last = "window shown but navigatorAddConnection not in the accessibility tree"
        time.sleep(0.5)
    fail(f"not ready after {timeout}s: {last}")


def command_launch(args):
    if not BINARY.is_file():
        fail(f"{BINARY} is missing; run verify.py build first")
    identifier = args.run or datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
    root = RUNS / identifier
    if root.exists():
        fail(f"run directory {root} already exists; choose another --run")
    home = root / "home"
    data_dir = root / "data"
    evidence = EVIDENCE / identifier
    for directory in (home, evidence):
        directory.mkdir(parents=True)
    seed = root / "choscordb-demo.sqlite"
    subprocess.run([sys.executable, str(SEED), "--output", str(seed)], check=True)
    environment = os.environ.copy()
    environment["CFFIXED_USER_HOME"] = str(home)
    environment["HOME"] = str(home)
    environment[DATA_OVERRIDE] = str(data_dir)
    environment.pop("QT_QPA_PLATFORM", None)
    stdout = open(evidence / "app.stdout.log", "wb")
    stderr = open(evidence / "app.stderr.log", "wb")
    before = real_data_fingerprint()
    process = subprocess.Popen(
        [str(BINARY)],
        cwd=root,
        env=environment,
        stdout=stdout,
        stderr=stderr,
        stdin=subprocess.DEVNULL,
        start_new_session=True,
    )
    state = {
        "run": identifier,
        "pid": process.pid,
        "binary": str(BINARY),
        "home": str(home),
        "data_dir": str(data_dir),
        "seed": str(seed),
        "evidence": str(evidence),
        "stderr": str(evidence / "app.stderr.log"),
        "git_head": subprocess.run(
            ["git", "rev-parse", "HEAD"], cwd=REPO, capture_output=True, text=True, check=False
        ).stdout.strip(),
        "binary_mtime": BINARY.stat().st_mtime,
        "real_data_before": before,
        "started": time.time(),
    }
    state_path(identifier).write_text(json.dumps(state, indent=2), encoding="utf-8")
    CURRENT.write_text(identifier, encoding="utf-8")
    windows = wait_ready(state, args.timeout)
    print(json.dumps({"ready": True, "run": identifier, "pid": process.pid, "windows": windows,
                      "seed": str(seed), "evidence": str(evidence), "data_dir": str(data_dir)},
                     indent=2))


def command_doctor(args):
    state = load_state(args)
    checks = []

    def record(name, ok, detail):
        checks.append({"check": name, "ok": ok, "detail": detail})

    record("process owned by this run", owns(state),
           f"pid {state['pid']} runs {process_command(state['pid']) or 'nothing'}")
    environment = subprocess.run(
        ["ps", "eww", "-o", "command=", "-p", str(state["pid"])],
        capture_output=True, text=True, check=False,
    ).stdout
    record("isolated home in process environment",
           f"CFFIXED_USER_HOME={state['home']}" in environment, state["home"])
    record("data dir override in process environment",
           f"{DATA_OVERRIDE}={state['data_dir']}" in environment, state["data_dir"])
    record("isolated storage exists", storage_of(state).is_file(), str(storage_of(state)))
    record("real data dir unchanged since launch",
           real_data_fingerprint() == state["real_data_before"], str(REAL_DATA))
    ensure_ax()
    trusted = ax(state["pid"], "windows", check=False)
    windows = json.loads(trusted.stdout or "[]") if trusted.returncode == 0 else []
    record("window on screen", bool(windows), json.dumps(windows))
    probe = ax(state["pid"], "find", "--id", "navigatorAddConnection", check=False)
    record("accessibility tree readable", probe.returncode == 0,
           probe.stderr.strip() or "navigatorAddConnection found")
    head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=REPO, capture_output=True, text=True,
                          check=False).stdout.strip()
    newer = subprocess.run(
        ["find", "desktop", "crates", "-newer", str(BINARY), "-type", "f", "-print", "-quit"],
        cwd=REPO, capture_output=True, text=True, check=False,
    ).stdout.strip()
    record("binary not older than sources", not newer,
           f"HEAD {head}; first newer source: {newer or 'none'}")
    for check in checks:
        print(f"{'ok  ' if check['ok'] else 'FAIL'} {check['check']}: {check['detail']}")
    if not all(check["ok"] for check in checks):
        raise SystemExit(1)


def command_ax(args):
    state = load_state(args)
    if not owns(state):
        fail(f"pid {state['pid']} is not this run's ChoscorDB")
    completed = ax(state["pid"], *args.arguments, check=False)
    sys.stdout.write(completed.stdout)
    sys.stderr.write(completed.stderr)
    raise SystemExit(completed.returncode)


def command_wait(args):
    state = load_state(args)
    deadline = time.monotonic() + args.timeout
    while time.monotonic() < deadline:
        for node in tree(state["pid"]):
            if args.id and leaf(node) != args.id:
                continue
            text = " ".join([node["title"], node["description"], node["value"]])
            if args.contains in text:
                print(json.dumps(node))
                return
        time.sleep(0.3)
    fail(f"no element {args.id or '*'} containing {args.contains!r} after {args.timeout}s")


def command_shot(args):
    state = load_state(args)
    if not owns(state):
        fail(f"pid {state['pid']} is not this run's ChoscorDB")
    evidence = Path(state["evidence"])
    windows = json.loads(ax(state["pid"], "windows").stdout or "[]")
    if not windows:
        fail("no on-screen window to capture")
    written = []
    for index, window in enumerate(windows):
        suffix = "" if index == 0 else f"-{index}"
        image = evidence / f"{args.name}{suffix}.png"
        subprocess.run(["screencapture", "-o", "-x", "-l", str(window["id"]), str(image)],
                       check=True)
        written.append(str(image))
    nodes = evidence / f"{args.name}.ax.jsonl"
    nodes.write_text(ax(state["pid"], "tree").stdout, encoding="utf-8")
    written.append(str(nodes))
    print("\n".join(written))


def command_store(args):
    state = load_state(args)
    path = storage_of(state)
    with sqlite3.connect(f"file:{path}?mode=ro", uri=True) as connection:
        connection.row_factory = sqlite3.Row
        rows = [dict(row) for row in connection.execute(args.sql)]
    text = json.dumps(rows, indent=2)
    if args.save:
        target = Path(state["evidence"]) / f"{args.save}.json"
        target.write_text(text, encoding="utf-8")
        print(target)
    print(text)


def command_cleanup(args):
    state = load_state(args)
    pid = state["pid"]
    if owns(state):
        os.kill(pid, signal.SIGTERM)
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline and owns(state):
            time.sleep(0.2)
        if owns(state):
            os.kill(pid, signal.SIGKILL)
    elif process_command(pid):
        print(f"pid {pid} now belongs to {process_command(pid)}; not killing it")
    evidence = Path(state["evidence"])
    diagnostics = Path(state["data_dir"]) / "diagnostics"
    if diagnostics.is_dir():
        shutil.copytree(diagnostics, evidence / "diagnostics", dirs_exist_ok=True)
    unchanged = real_data_fingerprint() == state["real_data_before"]
    (evidence / "isolation.json").write_text(
        json.dumps({"real_data_dir": str(REAL_DATA), "unchanged": unchanged}, indent=2),
        encoding="utf-8",
    )
    shutil.rmtree(RUNS / state["run"])
    if CURRENT.is_file() and CURRENT.read_text(encoding="utf-8").strip() == state["run"]:
        CURRENT.unlink()
    print(f"stopped pid {pid}; removed {RUNS / state['run']}")
    print(f"real data dir unchanged: {unchanged}")
    print(f"evidence kept in {evidence}:")
    for item in sorted(evidence.rglob("*")):
        if item.is_file():
            print(f"  {item.relative_to(evidence)}")
    if not unchanged:
        raise SystemExit(1)


def main():
    parser = argparse.ArgumentParser(prog="verify.py")
    commands = parser.add_subparsers(dest="command", required=True)
    build = commands.add_parser("build")
    build.add_argument("--prefix", default="/opt/homebrew")
    build.add_argument("--all", action="store_true")
    build.set_defaults(handler=command_build)
    launch = commands.add_parser("launch")
    launch.add_argument("--run")
    launch.add_argument("--timeout", type=float, default=60)
    launch.set_defaults(handler=command_launch)
    for name, handler in (("doctor", command_doctor), ("cleanup", command_cleanup)):
        sub = commands.add_parser(name)
        sub.add_argument("--run")
        sub.set_defaults(handler=handler)
    drive = commands.add_parser("ax")
    drive.add_argument("--run")
    drive.add_argument("arguments", nargs=argparse.REMAINDER)
    drive.set_defaults(handler=command_ax)
    wait = commands.add_parser("wait")
    wait.add_argument("--run")
    wait.add_argument("--id")
    wait.add_argument("--contains", required=True)
    wait.add_argument("--timeout", type=float, default=15)
    wait.set_defaults(handler=command_wait)
    shot = commands.add_parser("shot")
    shot.add_argument("--run")
    shot.add_argument("name")
    shot.set_defaults(handler=command_shot)
    store = commands.add_parser("store")
    store.add_argument("--run")
    store.add_argument("--save")
    store.add_argument("sql")
    store.set_defaults(handler=command_store)
    args = parser.parse_args()
    args.handler(args)


if __name__ == "__main__":
    main()
