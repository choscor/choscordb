import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

OVERRIDE = "CHOSCORDB_TEST_DATA_DIR"


def isolated_environment(home: Path) -> dict[str, str]:
    environment = os.environ.copy()
    environment["QT_QPA_PLATFORM"] = "offscreen"
    environment["QT_FORCE_STDERR_LOGGING"] = "1"
    environment["CFFIXED_USER_HOME"] = str(home)
    environment["HOME"] = str(home)
    environment["XDG_DATA_HOME"] = str(home / "share")
    environment["XDG_CONFIG_HOME"] = str(home / "config")
    environment.pop("CHOSCORDB_TEST_EXPORT_PATH", None)
    return environment


def platform_files(home: Path) -> list[Path]:
    return sorted(path for path in home.rglob("*") if path.is_file())


def require_no_platform_data(home: Path, mode: str) -> None:
    stored = [path for path in platform_files(home) if path.name == "choscordb.sqlite"]
    if stored:
        raise AssertionError(f"{mode} wrote the platform data folder: {stored}")


def require_override_data(data: Path, mode: str) -> None:
    if not (data / "choscordb.sqlite").is_file():
        raise AssertionError(f"{mode} did not store its data in {OVERRIDE}")
    if not (data / "diagnostics").is_dir():
        raise AssertionError(f"{mode} did not keep diagnostics in {OVERRIDE}")


def run(executable: Path, arguments: list[str], environment: dict[str, str]):
    return subprocess.run(
        [str(executable), *arguments],
        env=environment,
        text=True,
        capture_output=True,
        timeout=60,
        check=False,
    )


def check_screenshot(executable: Path, root: Path) -> None:
    home, data = root / "screenshot-home", root / "screenshot-data"
    home.mkdir()
    environment = isolated_environment(home)
    environment[OVERRIDE] = str(data)
    image = root / "screenshot.png"
    completed = run(executable, ["--screenshot", str(image)], environment)
    if completed.returncode or not image.is_file():
        raise AssertionError(
            f"screenshot exited {completed.returncode}: {completed.stderr}"
        )
    require_override_data(data, "--screenshot")
    require_no_platform_data(home, "--screenshot")


def check_smoke_test(executable: Path, root: Path) -> None:
    home, data = root / "smoke-home", root / "smoke-data"
    home.mkdir()
    environment = isolated_environment(home)
    environment[OVERRIDE] = str(data)
    completed = run(executable, ["--smoke-test"], environment)
    if completed.returncode:
        raise AssertionError(
            f"smoke test exited {completed.returncode}: {completed.stderr}"
        )
    require_override_data(data, "--smoke-test")
    require_no_platform_data(home, "--smoke-test")


def check_normal_launch(executable: Path, root: Path) -> None:
    home, data = root / "normal-home", root / "normal-data"
    home.mkdir()
    environment = isolated_environment(home)
    environment[OVERRIDE] = str(data)
    process = subprocess.Popen(
        [str(executable)],
        env=environment,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        deadline = time.monotonic() + 30
        while not (data / "choscordb.sqlite").is_file():
            if process.poll() is not None:
                raise AssertionError(f"normal launch exited {process.returncode}")
            if time.monotonic() >= deadline:
                require_no_platform_data(home, "normal launch")
                raise AssertionError(
                    f"normal launch did not store its data in {OVERRIDE}"
                )
            time.sleep(0.05)
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=10)
    require_override_data(data, "normal launch")
    require_no_platform_data(home, "normal launch")


def check_unusable_override(executable: Path, root: Path) -> None:
    blocker = root / "blocker"
    blocker.write_text("not a folder", encoding="utf-8")
    cases = {
        "file": str(blocker),
        "below-file": str(blocker / "data"),
        "relative": "relative-data",
        "empty": "",
    }
    for name, value in cases.items():
        for arguments in (
            ["--smoke-test"],
            ["--screenshot", str(root / f"{name}.png")],
        ):
            home = root / f"{name}-{arguments[0].strip('-')}-home"
            home.mkdir()
            environment = isolated_environment(home)
            environment[OVERRIDE] = value
            completed = run(executable, arguments, environment)
            mode = f"{arguments[0]} with {name} {OVERRIDE}"
            if completed.returncode == 0:
                raise AssertionError(f"{mode} did not fail")
            if OVERRIDE not in completed.stderr:
                raise AssertionError(
                    f"{mode} did not report the error: {completed.stderr}"
                )
            if (root / f"{name}.png").exists():
                raise AssertionError(f"{mode} painted a window")
            if platform_files(home):
                raise AssertionError(f"{mode} fell back to the platform data folder")


def main() -> None:
    executable = Path(sys.argv[1])
    with tempfile.TemporaryDirectory(prefix="choscordb-data-directory-") as directory:
        root = Path(directory)
        check_screenshot(executable, root)
        check_smoke_test(executable, root)
        check_normal_launch(executable, root)
        check_unusable_override(executable, root)


if __name__ == "__main__":
    main()
