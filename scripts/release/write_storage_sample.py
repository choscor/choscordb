#!/usr/bin/env python3

import argparse
import gzip
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
EXAMPLE = Path("crates/storage/examples/release_sample.rs")
SAMPLES = ROOT / "crates/storage/tests/released"


def write_sample(tag, source_ref, target):
    with tempfile.TemporaryDirectory() as folder:
        source, database = Path(folder) / "source", Path(folder) / "sample.sqlite"
        subprocess.run(
            ["git", "worktree", "add", "--detach", source, source_ref],
            cwd=ROOT,
            check=True,
        )
        try:
            (source / EXAMPLE).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / EXAMPLE, source / EXAMPLE)
            saved = subprocess.run(
                [
                    "cargo",
                    "run",
                    "--package",
                    "choscordb-storage",
                    "--example",
                    EXAMPLE.stem,
                    "--",
                    database,
                ],
                cwd=source,
                env={**os.environ, "CARGO_TARGET_DIR": str(target)},
                check=True,
                stdout=subprocess.PIPE,
            ).stdout
        finally:
            subprocess.run(
                ["git", "worktree", "remove", "--force", source], cwd=ROOT, check=True
            )
        SAMPLES.mkdir(parents=True, exist_ok=True)
        (SAMPLES / f"{tag}.json").write_bytes(saved)
        (SAMPLES / f"{tag}.sqlite.gz").write_bytes(
            gzip.compress(database.read_bytes(), mtime=0)
        )


def main():
    parser = argparse.ArgumentParser(
        description="Write a sample data file with the storage code of a released version."
    )
    parser.add_argument("tags", nargs="+", help="release tags, for example v0.2.1")
    parser.add_argument(
        "--ref", help="source to use before the tag exists, for example HEAD"
    )
    parser.add_argument(
        "--target",
        type=Path,
        default=ROOT / "build/release-samples",
        help="build folder",
    )
    args = parser.parse_args()
    for tag in args.tags:
        write_sample(tag, args.ref or tag, args.target.resolve())


if __name__ == "__main__":
    main()
