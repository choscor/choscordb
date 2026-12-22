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


ROOT = Path(__file__).resolve().parents[2]
PYTHON = sys.executable
CPP_SUFFIXES = {".c", ".cc", ".cpp", ".cxx", ".mm", ".h", ".hh", ".hpp", ".hxx"}
QT_VERSION = "6.12.1"


class QualityError(RuntimeError):
    pass


def run_command(command, **kwargs):
    rendered = subprocess.list2cmdline([str(argument) for argument in command])
    print(f"Running: {rendered}", flush=True)
    subprocess.run(command, check=True, cwd=ROOT, **kwargs)


def require_tool(tool, *, install):
    if shutil.which(tool) is None:
        raise QualityError(
            f"Required tool '{tool}' was not found. Install it with: {install}"
        )
    return tool


def require_pinned_tool(tool, version_args, expected, *, install):
    executable = require_tool(tool, install=install)
    command = [executable, *version_args]
    print(f"Running: {subprocess.list2cmdline(command)}", flush=True)
    completed = subprocess.run(
        command,
        check=True,
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    reported = completed.stdout.strip()
    versions = re.findall(r"(?<![\d.])v?(\d+\.\d+\.\d+)(?![\d.])", reported)
    if not versions or versions[0] != expected:
        raise QualityError(
            f"{tool} must be version {expected}, but reported: {reported or '<no version>'}. "
            f"Install it with: {install}"
        )
    return executable


def clang_format_tool():
    executable = next(
        (
            candidate
            for candidate in ("clang-format-23", "clang-format")
            if shutil.which(candidate)
        ),
        None,
    )
    if executable is None:
        raise QualityError(
            "Required tool 'clang-format' was not found. Install LLVM 23 and put "
            "clang-format-23 (or its clang-format) on PATH."
        )
    command = [executable, "--version"]
    print(f"Running: {subprocess.list2cmdline(command)}", flush=True)
    completed = subprocess.run(
        command,
        check=True,
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    version = completed.stdout.strip()
    if re.search(r"\bversion\s+23(?:\.|\b)", version) is None:
        raise QualityError(
            f"C++ formatting requires LLVM 23, but '{executable} --version' reported: "
            f"{version or '<no version>'}"
        )
    return executable


def cpp_files():
    files = []
    for directory in (ROOT / "desktop", ROOT / "tests"):
        files.extend(
            path.relative_to(ROOT)
            for path in directory.rglob("*")
            if path.is_file() and path.suffix in CPP_SUFFIXES
        )
    return sorted(files)


def cpp_format():
    run_command([clang_format_tool(), "--dry-run", "--Werror", *cpp_files()])


def cpp_size():
    run_command([PYTHON, "scripts/ci/cpp_size.py"])


def qt_test_policy():
    run_command([PYTHON, "scripts/ci/qt_test_policy.py"])


def cpp_portability():
    run_command([PYTHON, "scripts/ci/cpp_portability.py"])


def cpp_ownership():
    run_command([PYTHON, "scripts/ci/cpp_ownership.py"])


def qss_lint():
    run_command([PYTHON, "scripts/ci/qss_policy.py"])


def ui_policy():
    run_command([PYTHON, "scripts/ci/ui_policy.py"])


def ui_consistency():
    run_command([PYTHON, "scripts/ci/ui_consistency.py"])


def perf_policy():
    run_command([PYTHON, "scripts/ci/perf_policy.py"])


def layer_policy():
    run_command([PYTHON, "scripts/ci/layer_policy.py"])


def drop_policy():
    run_command([PYTHON, "scripts/ci/drop_policy.py"])


def panic_policy():
    run_command([PYTHON, "scripts/ci/panic_policy.py"])


def wait_policy():
    run_command([PYTHON, "scripts/ci/wait_policy.py"])


def state_policy():
    run_command([PYTHON, "scripts/ci/state_policy.py"])


def function_policy():
    run_command([PYTHON, "scripts/ci/function_policy.py"])


def docs_policy():
    run_command([PYTHON, "scripts/ci/docs_policy.py"])


def comment_policy():
    run_command([PYTHON, "scripts/ci/comment_policy.py"])


def crash_tests():
    run_command([PYTHON, "scripts/ci/crash_tests.py", "main"])


def crash_tests_long():
    run_command([PYTHON, "scripts/ci/crash_tests.py", "release"])


def tla_check():
    run_command([PYTHON, "scripts/ci/tla.py", "check"])


def tla_faults(families=()):
    run_command([PYTHON, "scripts/ci/tla.py", "faults", *families])


def tla_traces():
    run_command([PYTHON, "scripts/ci/tla.py", "traces"])


def source_inventory():
    run_command([PYTHON, "scripts/ci/source_inventory.py"])


def python_lint():
    ruff = require_tool(
        "ruff", install=f"{PYTHON} -m pip install -r scripts/ci/requirements.txt"
    )
    run_command([ruff, "check", "scripts", "examples"])


def python_format():
    ruff = require_tool(
        "ruff", install=f"{PYTHON} -m pip install -r scripts/ci/requirements.txt"
    )
    run_command([ruff, "format", "--check", "scripts", "examples"])


def actionlint_tool():
    return require_pinned_tool(
        "actionlint",
        ["-version"],
        "1.7.7",
        install="go install github.com/rhysd/actionlint/cmd/actionlint@v1.7.7",
    )


def actionlint():
    run_command([actionlint_tool(), "-color"])


PYTHON_TESTS = (
    "scripts/ci",
    "scripts/design",
    "scripts/performance",
    "scripts/release",
)


def python_tests():
    for directory in PYTHON_TESTS:
        run_command(
            [
                PYTHON,
                "-m",
                "unittest",
                "discover",
                "-s",
                directory,
                "-p",
                "test_*.py",
            ]
        )


def cargo_tool():
    return require_tool(
        "cargo",
        install="rustup toolchain install 1.97.1 --component rustfmt --component clippy",
    )


def rust_format():
    run_command([cargo_tool(), "fmt", "--all", "--", "--check"])


def rust_check():
    run_command(
        [
            cargo_tool(),
            "check",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--locked",
        ]
    )


def package_arguments(packages):
    if packages is None:
        return ["--workspace"]
    return [part for name in packages for part in ("--package", name)]


def rust_clippy(packages=None):
    run_command(
        [
            cargo_tool(),
            "clippy",
            *package_arguments(packages),
            "--all-targets",
            "--all-features",
            "--locked",
            "--",
            "-D",
            "warnings",
        ]
    )


def rust_tests(packages=None):
    run_command(
        [
            cargo_tool(),
            "test",
            *package_arguments(packages),
            "--all-features",
            "--locked",
        ]
    )


def cargo_deny_tool():
    return require_pinned_tool(
        "cargo-deny",
        ["--version"],
        "0.20.2",
        install="cargo install cargo-deny --version 0.20.2 --locked",
    )


def cargo_deny():
    cargo_deny_tool()
    run_command([cargo_tool(), "deny", "--locked", "check"])


MUTATION_PACKAGE = "choscordb-sql-language"
MUTATION_FILES = (
    "crates/sql-language/src/reads_only.rs",
    "crates/sql-language/src/safety.rs",
)


def cargo_mutants_tool():
    return require_pinned_tool(
        "cargo-mutants",
        ["mutants", "--version"],
        "27.1.0",
        install="cargo install cargo-mutants --version 27.1.0 --locked",
    )


def mutation():
    cargo_mutants_tool()
    missing = [name for name in MUTATION_FILES if not (ROOT / name).is_file()]
    if missing:
        raise QualityError(f"The mutation stage has no file {', '.join(missing)}")
    files = [part for name in MUTATION_FILES for part in ("--file", name)]
    run_command(
        [
            cargo_tool(),
            "mutants",
            "--package",
            MUTATION_PACKAGE,
            *files,
            "--jobs",
            str(min(4, max(1, (os.cpu_count() or 1) - 1))),
            "--output",
            "target",
            "--no-shuffle",
            "--colors",
            "never",
            "--",
            "--locked",
        ]
    )


def desktop(stage):
    run_command([PYTHON, "scripts/ci/desktop.py", stage])


def performance(*command):
    run_command([PYTHON, "scripts/performance/gate.py", *command])


def qt_directory():
    return {"Windows": "msvc2022_64", "Darwin": "macos"}.get(
        platform.system(), "gcc_64"
    )


def qmake_name():
    return "qmake.exe" if platform.system() == "Windows" else "qmake"


def require_native_dependencies():
    tools = ROOT / "build/ci"
    qt = tools / "qt" / QT_VERSION / qt_directory()
    qsci = tools / "qscintilla"
    expected = {
        "Qt qmake": qt / "bin" / qmake_name(),
        "QScintilla header": qsci / "include/Qsci/qsciscintilla.h",
    }
    missing = [label for label, path in expected.items() if not path.is_file()]
    library_suffixes = {".a", ".so", ".dylib", ".lib", ".dll"}
    have_qsci_library = qsci.is_dir() and any(
        "qscintilla" in path.name.lower() and path.suffix.lower() in library_suffixes
        for path in qsci.rglob("*")
        if path.is_file()
    )
    if not have_qsci_library:
        missing.append("QScintilla library")
    if missing:
        raise QualityError(
            "Native dependencies are unavailable "
            f"({', '.join(missing)}). Provision them with: "
            f"{PYTHON} scripts/ci/quality.py native-dependencies"
        )


def native_build():
    require_native_dependencies()
    require_tool(
        "cmake", install=f"{PYTHON} -m pip install -r scripts/ci/requirements.txt"
    )
    require_tool(
        "ninja", install=f"{PYTHON} -m pip install -r scripts/ci/requirements.txt"
    )
    desktop("build")


def native_tests():
    require_native_dependencies()
    require_tool(
        "ctest", install=f"{PYTHON} -m pip install -r scripts/ci/requirements.txt"
    )
    desktop("test")


STAGES = {
    "cpp-format": cpp_format,
    "cpp-size": cpp_size,
    "qt-test-policy": qt_test_policy,
    "cpp-portability": cpp_portability,
    "cpp-ownership": cpp_ownership,
    "qss-lint": qss_lint,
    "ui-policy": ui_policy,
    "ui-consistency": ui_consistency,
    "perf-policy": perf_policy,
    "layer-policy": layer_policy,
    "drop-policy": drop_policy,
    "panic-policy": panic_policy,
    "wait-policy": wait_policy,
    "state-policy": state_policy,
    "function-policy": function_policy,
    "source-inventory": source_inventory,
    "docs-policy": docs_policy,
    "comment-policy": comment_policy,
    "python-lint": python_lint,
    "python-format": python_format,
    "actionlint": actionlint,
    "python-tests": python_tests,
    "rust-format": rust_format,
    "rust-check": rust_check,
    "rust-clippy": rust_clippy,
    "rust-tests": rust_tests,
    "crash-tests": crash_tests,
    "crash-tests-long": crash_tests_long,
    "tla-check": tla_check,
    "tla-traces": tla_traces,
    "tla-faults": tla_faults,
    "cargo-deny": cargo_deny,
    "mutation": mutation,
    "native-dependencies": lambda: desktop("dependencies"),
    "native-build": native_build,
    "native-tests": native_tests,
    "performance-app": lambda: desktop("performance"),
    "performance-app-soak": lambda: desktop("soak"),
    "performance-engine": lambda: performance("engine"),
    "performance-load": lambda: performance("load"),
    "performance-soak": lambda: performance("soak", "240"),
}

FAST_STAGES = (
    "cpp-format",
    "cpp-size",
    "qt-test-policy",
    "cpp-portability",
    "cpp-ownership",
    "qss-lint",
    "ui-policy",
    "ui-consistency",
    "perf-policy",
    "layer-policy",
    "drop-policy",
    "panic-policy",
    "wait-policy",
    "state-policy",
    "function-policy",
    "source-inventory",
    "docs-policy",
    "comment-policy",
    "python-lint",
    "python-format",
    "actionlint",
    "python-tests",
    "rust-format",
    "rust-check",
    "rust-clippy",
    "rust-tests",
    "tla-check",
    "tla-traces",
    "cargo-deny",
)
FULL_STAGES = (*FAST_STAGES, "tla-faults", "native-build", "native-tests")
BUILD_STAGES = (
    "rust-check",
    "rust-clippy",
    "rust-tests",
    "tla-check",
    "tla-traces",
    "cargo-deny",
)
STATIC_STAGES = tuple(stage for stage in FAST_STAGES if stage not in BUILD_STAGES)
STATE_MACHINE_PACKAGE = "choscordb-core"
SPEC_FILE = re.compile(r"specs/\w+/")


def changed_files(base):
    names = set()
    for command in (
        ["git", "diff", "--name-only", "--no-renames", "--merge-base", base],
        ["git", "ls-files", "--others", "--exclude-standard"],
    ):
        print(f"Running: {subprocess.list2cmdline(command)}", flush=True)
        completed = subprocess.run(
            command, check=True, cwd=ROOT, text=True, stdout=subprocess.PIPE
        )
        names.update(completed.stdout.splitlines())
    return names


def workspace_packages():
    command = [
        cargo_tool(),
        "metadata",
        "--no-deps",
        "--format-version",
        "1",
        "--locked",
    ]
    print(f"Running: {subprocess.list2cmdline(command)}", flush=True)
    completed = subprocess.run(
        command, check=True, cwd=ROOT, text=True, stdout=subprocess.PIPE
    )
    return {
        package["name"]: {
            "directory": Path(package["manifest_path"])
            .parent.relative_to(ROOT)
            .as_posix(),
            "dependencies": {item["name"] for item in package["dependencies"]},
        }
        for package in json.loads(completed.stdout)["packages"]
    }


def affected_packages(names, packages):
    if any(
        re.fullmatch(
            r"Cargo\.(toml|lock)|rust-toolchain\.toml|clippy\.toml|\.cargo/.*", name
        )
        for name in names
    ):
        return sorted(packages), sorted(packages)
    changed = {
        package
        for package, details in packages.items()
        if any(name.startswith(details["directory"] + "/") for name in names)
    }
    if any(name.startswith("specs/") for name in names):
        changed.add(STATE_MACHINE_PACKAGE)
    dependents = set(changed)
    while True:
        found = {
            package
            for package, details in packages.items()
            if package not in dependents and details["dependencies"] & dependents
        }
        if not found:
            return sorted(changed), sorted(dependents)
        dependents |= found


def light_plan(names, packages):
    changed, dependents = affected_packages(names, packages)
    plan = [(stage, STAGES[stage]) for stage in STATIC_STAGES]
    if changed:
        plan.append(("rust-clippy", lambda: rust_clippy(dependents)))
        plan.append(("rust-tests", lambda: rust_tests(changed)))
    if STATE_MACHINE_PACKAGE in changed:
        plan += [(stage, STAGES[stage]) for stage in ("tla-check", "tla-traces")]
    families = sorted({name.split("/")[1] for name in names if SPEC_FILE.match(name)})
    if families:
        plan.append(("tla-faults", lambda: tla_faults(families)))
    if names & {"Cargo.toml", "Cargo.lock", "deny.toml"}:
        plan.append(("cargo-deny", cargo_deny))
    return plan


def touches_native(names):
    return any(
        re.match(r"desktop/|tests/|cmake/|CMake|crates/bridge/", name) for name in names
    )


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Run ChoscorDB's canonical local quality gates."
    )
    parser.add_argument("stages", nargs="+", choices=["light", "fast", "full", *STAGES])
    parser.add_argument(
        "--base",
        default="origin/next",
        help="the ref that light compares with to find the changed files",
    )
    args = parser.parse_args(argv)
    groups = {"fast": FAST_STAGES, "full": FULL_STAGES}
    names = set()
    try:
        selected = []
        for name in args.stages:
            if name == "light":
                names = changed_files(args.base)
                selected += light_plan(names, workspace_packages())
            else:
                selected += [
                    (stage, STAGES[stage]) for stage in groups.get(name, (name,))
                ]
        for stage, check in selected:
            print(f"\n== {stage} ==", flush=True)
            check()
    except QualityError as error:
        print(f"quality: {error}", file=sys.stderr)
        return 2
    except subprocess.CalledProcessError as error:
        return error.returncode or 1
    if touches_native(names):
        print(
            "\nlight: this change touches native code. "
            "Build it and run the CTest targets that it affects."
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
