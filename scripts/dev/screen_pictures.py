#!/usr/bin/env python3

import argparse
from pathlib import Path
import shutil
import sys

ROOT = Path(__file__).resolve().parents[2]
APPROVED = ROOT / "tests/desktop/screens/approved"
CHANGES = ".changes.png"


def captured(folder):
    return {
        path.stem: path
        for path in sorted(folder.glob("*.png"))
        if not path.name.endswith(CHANGES)
    }


def changed(folder):
    pictures = captured(folder)
    return [
        name
        for name in pictures
        if not (APPROVED / f"{name}.png").exists()
        or (folder / f"{name}{CHANGES}").exists()
    ]


def approve(folder, names):
    pictures = captured(folder)
    missing = [name for name in names if name not in pictures]
    if missing:
        raise SystemExit(f"No picture in {folder}: {', '.join(missing)}")
    APPROVED.mkdir(parents=True, exist_ok=True)
    for name in names:
        shutil.copyfile(pictures[name], APPROVED / f"{name}.png")
        (folder / f"{name}{CHANGES}").unlink(missing_ok=True)
        print(f"Approved {name}")


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="List or approve the pictures that the screen-pictures test made."
    )
    parser.add_argument("action", choices=["list", "approve"])
    parser.add_argument(
        "names", nargs="*", help="Picture names. Without a name: each changed picture"
    )
    parser.add_argument(
        "--from",
        dest="folder",
        type=Path,
        default=ROOT / "build/dev/screen-pictures",
        help="The folder that the test wrote",
    )
    args = parser.parse_args(argv)
    if not args.folder.is_dir():
        print(f"No pictures in {args.folder}. Run the test first.", file=sys.stderr)
        return 1
    names = args.names or changed(args.folder)
    if args.action == "approve":
        approve(args.folder, names)
    elif names:
        print("\n".join(names))
    else:
        print("No picture changed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
