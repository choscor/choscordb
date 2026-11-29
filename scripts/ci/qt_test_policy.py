#!/usr/bin/env python3

import argparse
from pathlib import Path
import re
import sys

from quality import CPP_SUFFIXES


ROOT = Path(__file__).resolve().parents[2]
PARTIAL_READ = re.compile(r"\bwaitForReadyRead\s*\(")
SPINNER_TURN = re.compile(r"\bisTurning\s*\(")
MOTION_POLICY = re.compile(r"\b(?:setReducedMotion|reducedMotion)\b")
FOCUS_REQUEST = re.compile(r"\b(\w+)\s*(?:\.|->)\s*setFocus\s*\(")
FOCUS_WAIT = re.compile(r"\bhasFocus\s*\(")
COMPLETION_REQUEST = re.compile(r"\brequestCompletion\s*\(")
FILE_CALL = re.compile(r"\b(\w+)\s*(?:\.|->)\s*(write|flush|close|setFileTime)\s*\(")
MAIN_WINDOW = re.compile(r"\bchoscordb::MainWindow\s+(\w+)\s*[({;]")
WINDOW_SHOW = re.compile(r"\b(\w+)\.show\s*\(\s*\)")
WINDOW_READY = re.compile(r"\bmainWindowReady\s*\(\s*(\w+)\s*\)")
POPUP_MENU = re.compile(r"\b(?:customContextMenuRequested|activeEmbeddedPopup)\b")
FUNCTION_START = re.compile(
    r"^\s*(?!(?:if|for|while|switch|else|return|do)\b)[\w:~<>*&]+(?:\s+[\w:~<>*&]+)*"
    r"\s*\([^;=]*\)\s*(?:const\s*)?(?:override\s*)?\{\s*$"
)


def violations(root):
    problems = []
    for path in sorted((root / "tests").rglob("*")):
        if not path.is_file() or path.suffix not in CPP_SUFFIXES:
            continue
        text = path.read_text(encoding="utf-8")
        lines = text.splitlines()
        sets_motion_policy = MOTION_POLICY.search(text) is not None
        unflushed = set()
        unfocused = None
        windows = set()
        unready = set()
        for line_number, line in enumerate(lines, 1):
            if FUNCTION_START.match(line):
                windows.clear()
                unready.clear()
            if window := MAIN_WINDOW.search(line):
                windows.add(window.group(1))
            if (shown := WINDOW_SHOW.search(line)) and shown.group(1) in windows:
                unready.add(shown.group(1))
            if ready := WINDOW_READY.search(line):
                unready.discard(ready.group(1))
            if POPUP_MENU.search(line) and unready:
                name = sorted(unready)[0]
                problems.append(
                    f"{path.relative_to(root).as_posix()}:{line_number}: a popup menu closes "
                    "when the restored layout resizes the window (wait with "
                    f"QTRY_VERIFY(mainWindowReady({name})) after show)"
                )
            if focus := FOCUS_REQUEST.search(line):
                unfocused = focus.group(1)
            elif FOCUS_WAIT.search(line):
                unfocused = None
            elif COMPLETION_REQUEST.search(line) and unfocused:
                problems.append(
                    f"{path.relative_to(root).as_posix()}:{line_number}: requestCompletion "
                    f"needs the editor focus (wait with QTRY_VERIFY({unfocused}->hasFocus()) "
                    "after setFocus)"
                )
            if SPINNER_TURN.search(line) and not sets_motion_policy:
                problems.append(
                    f"{path.relative_to(root).as_posix()}:{line_number}: isTurning depends on "
                    "the host reduced-motion setting (set ThemeManager::setReducedMotion "
                    "or the theme reducedMotion field)"
                )
            for name, call in FILE_CALL.findall(line):
                if call == "write":
                    unflushed.add(name)
                elif call == "setFileTime" and name in unflushed:
                    problems.append(
                        f"{path.relative_to(root).as_posix()}:{line_number}: setFileTime after "
                        "an unflushed write is lost when QFile flushes its buffer "
                        f"(call {name}.flush() first)"
                    )
                else:
                    unflushed.discard(name)
            if PARTIAL_READ.search(line):
                problems.append(
                    f"{path.relative_to(root).as_posix()}:{line_number}: waitForReadyRead "
                    "can return before a full line (use QTRY_VERIFY(process.canReadLine()))"
                )
    return problems


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Reject Qt test waits and assertions that depend on races or host settings."
    )
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args(argv)
    problems = violations(args.root)
    if problems:
        print("\n".join(problems), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
