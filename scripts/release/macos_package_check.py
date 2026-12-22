#!/usr/bin/env python3

import argparse
import base64
import hashlib
import os
from pathlib import Path
import plistlib
import subprocess
import sys
import tempfile

from artifact_privacy import verify_payload_privacy
import macos
import stage

ROOT = Path(__file__).resolve().parents[2]
BUNDLE_ID = "com.choscor.ChoscorDB.tests.rehearsal"
FEED = "https://choscor.github.io/choscordb/updates/package-check-appcast.xml"
PUBLIC_KEY = base64.b64encode(hashlib.sha256(b"package check").digest()).decode()
AD_HOC_IDENTITY = "-"


def build(root, dependencies, output, source_manifest):
    qt = dependencies / "qt/6.12.1/macos"
    qsci = dependencies / "qscintilla"
    environment = {
        **os.environ,
        "MACOSX_DEPLOYMENT_TARGET": "26.0",
        "CARGO_BUILD_TARGET": "aarch64-apple-darwin",
    }
    macos.run(
        [
            "cmake",
            "-S",
            root,
            "-B",
            output / "build",
            "-G",
            "Ninja",
            "-DCMAKE_BUILD_TYPE=Release",
            "-DBUILD_TESTING=OFF",
            f"-DPython3_EXECUTABLE={sys.executable}",
            "-DCHOSCORDB_PRODUCTION_RELEASE=OFF",
            "-DCHOSCORDB_UPDATE_REHEARSAL=ON",
            f"-DCHOSCORDB_REHEARSAL_FEED_URL={FEED}",
            f"-DCHOSCORDB_SPARKLE_ROOT={dependencies / 'sparkle'}",
            f"-DCHOSCORDB_SPARKLE_PUBLIC_KEY={PUBLIC_KEY}",
            "-DCMAKE_OSX_DEPLOYMENT_TARGET=26.0",
            "-DCMAKE_OSX_ARCHITECTURES=arm64",
            f"-DCMAKE_PREFIX_PATH={qt};{qsci}",
        ],
        env=environment,
    )
    macos.run(
        ["cmake", "--build", output / "build", "--config", "Release"], env=environment
    )
    prefix = output / "staged"
    stage.create_stage(output / "build", prefix, qt / "bin", qsci, source_manifest)
    app = prefix / "ChoscorDB.app"
    installed = next(prefix.glob("*.app"))
    if installed != app:
        installed.rename(app)
    macos.add_sparkle(app, dependencies / "sparkle")
    return app


def check_metadata(app):
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    expected = {
        "CFBundleIdentifier": BUNDLE_ID,
        "LSMinimumSystemVersion": "26.0",
        "SUFeedURL": FEED,
        "SUPublicEDKey": PUBLIC_KEY,
    }
    for field, value in expected.items():
        if info.get(field) != value:
            raise ValueError("Package check bundle metadata mismatch: " + field)


def smoke(app):
    with tempfile.TemporaryDirectory(prefix="choscordb-package-home-") as home:
        stage.MacOSAdapter().smoke(app / "Contents/MacOS/choscordb", Path(home))


def check_signature(app):
    macos.run(["codesign", "--verify", "--deep", "--strict", "--verbose=2", app])


def check_dmg(dmg):
    macos.run(["hdiutil", "verify", dmg])
    with tempfile.TemporaryDirectory(prefix="choscordb-package-mount-") as directory:
        mount = Path(directory) / "volume"
        mount.mkdir()
        macos.run(
            [
                "hdiutil",
                "attach",
                "-readonly",
                "-nobrowse",
                "-mountpoint",
                mount,
                dmg,
            ]
        )
        try:
            installed = Path(directory) / "ChoscorDB.app"
            macos.run(["ditto", mount / "ChoscorDB.app", installed])
        finally:
            macos.run(["hdiutil", "detach", mount])
        check_signature(installed)
        smoke(installed)


def check(root, dependencies, output):
    macos.host_tools()
    logs = output / "logs"
    logs.mkdir(parents=True)
    macos.LOG_DIRECTORY = logs
    source_manifest = macos.source_output(root, output / "source")
    app = build(root, dependencies, output, source_manifest)
    macos.strip_development_payload(app)
    macos.thin_and_check(app, thin=True)
    verify_payload_privacy(app, [Path.home(), root])
    check_metadata(app)
    macos.sign(app, AD_HOC_IDENTITY, "--timestamp=none")
    check_signature(app)
    stage.MacOSAdapter().validate(app.parent)
    smoke(app)
    dmg = output / "ChoscorDB-package-check.dmg"
    macos.create_dmg(app, output / "dmg-root", dmg)
    check_dmg(dmg)
    return dmg


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Build, sign ad hoc, install and start the macOS package without release keys."
    )
    parser.add_argument(
        "--dependencies", type=Path, default=ROOT / "build/release-dependencies"
    )
    parser.add_argument("--output", type=Path, default=ROOT / "build/package-check")
    args = parser.parse_args(argv)
    try:
        dmg = check(ROOT, args.dependencies.resolve(strict=True), args.output.resolve())
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"Package check failed: {error}", file=sys.stderr)
        return 1
    print(f"Package check passed: {dmg.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
