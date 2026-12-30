#!/usr/bin/env python3

from pathlib import Path, PurePosixPath
import argparse
import fnmatch
import json
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
KEPT_PAGES = (
    "README.md",
    "CONTRIBUTING.md",
    "CHANGELOG.md",
    "CLAUDE.md",
    "*/CLAUDE.md",
    ".claude/skills/*",
    ".github/pull_request_template.md",
)
UNCHECKED_PAGES = ("CHANGELOG.md", ".github/pull_request_template.md")
TOOL_AND_LICENSE_FILES = (
    "CMakeLists.txt",
    "requirements.txt",
    "OFL.txt",
    "LICENSE*",
)
VENDORED_DIRECTORY = "third_party"
PAGE_SUFFIXES = frozenset(
    ".md .mdx .mkd .markdown .rst .adoc .asciidoc .txt .text .org .textile .wiki "
    ".rtf .tex .pdf .doc .docx .odt .pages .htm .html .ipynb".split()
)
PAGE_NAMES = frozenset(
    "README NOTES TODO CHANGES CHANGELOG HISTORY AUTHORS CONTRIBUTING INSTALL "
    "HACKING FAQ".split()
)
STEP_LIMIT = 20
SENTENCE_LIMIT = 25

MARKER = re.compile(r"<!--\s*docs-ok:(.*?)-->")
REVIEWED = re.compile(r"<!--\s*docs-ok:\s*\S.*?-->")
FENCE = re.compile(r"^\s*(```|~~~)")
FRONT_MATTER_KEY = re.compile(r"^[\w-]+:\s*")
LIST_ITEM = re.compile(r"^\s*(?:[-*+]|\d+[.)])\s+")
LINK = re.compile(r"!?\[([^\]]*)\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
INLINE_CODE = re.compile(r"`[^`]*`")
BARE_PATH = re.compile(r"(?<![\w./-])(docs/[\w./-]*[\w/])")
HTML_COMMENT = re.compile(r"<!--.*?--!?>", re.DOTALL)
SENTENCE_END = re.compile(r"[.!?](?=\s|$)")


def matches(name, patterns):
    return any(fnmatch.fnmatchcase(name, pattern) for pattern in patterns)


def is_page(name):
    path = PurePosixPath(name)
    if VENDORED_DIRECTORY in path.parts:
        return False
    if matches(path.name, TOOL_AND_LICENSE_FILES):
        return False
    return path.suffix.lower() in PAGE_SUFFIXES or path.name in PAGE_NAMES


def pages(root):
    return [name for name in repository_files(root) if is_page(name)]


def slug(heading):
    text = INLINE_CODE.sub(lambda match: match.group(0).strip("`"), heading)
    text = re.sub(r"[^\w\s-]", "", text.strip().lower())
    return re.sub(r"\s", "-", text)


def anchors(path):
    found, fenced = set(), False
    for line in path.read_text(encoding="utf-8").splitlines():
        if FENCE.match(line):
            fenced = not fenced
        elif not fenced and line.startswith("#"):
            found.add(slug(line.lstrip("#")))
    return found


def reviewed(lines, index):
    return any(
        0 <= candidate < len(lines) and REVIEWED.search(lines[candidate])
        for candidate in (index, index - 1)
    )


def finding(relative, line, rule, message):
    return {"path": relative, "line": line, "rule": rule, "message": message}


def link_findings(root, path, relative, lines):
    found, fenced = [], False
    for index, line in enumerate(lines):
        if FENCE.match(line):
            fenced = not fenced
            continue
        targets = []
        if not fenced:
            prose = INLINE_CODE.sub("", line)
            for match in LINK.finditer(prose):
                target = match.group(2)
                if re.match(r"^[a-z][a-z0-9+.-]*:", target, re.IGNORECASE):
                    continue
                file_part, _, anchor = target.partition("#")
                resolved = (path.parent / file_part) if file_part else path
                targets.append((target, resolved, anchor))
            for match in BARE_PATH.finditer(LINK.sub(" ", line)):
                if not any(char in match.group(1) for char in "*?["):
                    targets.append((match.group(1), root / match.group(1), ""))
        for target, resolved, anchor in targets:
            if not resolved.exists():
                message = f"{target} does not exist"
            elif anchor and resolved.is_file() and anchor not in anchors(resolved):
                message = f"{target} has no heading for #{anchor}"
            else:
                continue
            if not reviewed(lines, index):
                found.append(finding(relative, index + 1, "broken link", message))
    return found


def front_matter_end(lines):
    if not lines or lines[0].strip() != "---":
        return -1
    return next(
        (index for index in range(1, len(lines)) if lines[index].strip() == "---"),
        -1,
    )


def prose_blocks(lines):
    block, is_item, fenced = [], False, False
    front_end = front_matter_end(lines)
    for index, line in enumerate(lines):
        if index <= front_end:
            value = FRONT_MATTER_KEY.sub("", line, count=1).strip()
            if value and value != "---":
                yield index, False, [(index, value)]
            continue
        if FENCE.match(line):
            fenced = not fenced
            if block:
                yield block[0][0], is_item, block
            block = []
            continue
        stripped = line.strip()
        if (
            fenced
            or not stripped
            or stripped.startswith(("#", "|", "<!--"))
            or LIST_ITEM.match(line)
        ):
            if block:
                yield block[0][0], is_item, block
            block, is_item = [], False
            if fenced or not stripped or stripped.startswith(("#", "|")):
                continue
            if stripped.startswith("<!--") and stripped.endswith("-->"):
                continue
            is_item = bool(LIST_ITEM.match(line))
            line = LIST_ITEM.sub("", line, count=1)
        block.append((index, line))
    if block:
        yield block[0][0], is_item, block


def sentence_findings(relative, lines):
    found = []
    for _, is_item, block in prose_blocks(lines):
        text, starts = "", []
        for index, line in block:
            prose = HTML_COMMENT.sub(" ", line)
            prose = LINK.sub(r"\1", INLINE_CODE.sub("code", prose))
            starts.append((len(text), index))
            text += prose.strip() + " "
        limit = STEP_LIMIT if is_item else SENTENCE_LIMIT
        start = 0
        for sentence_end in [*SENTENCE_END.finditer(text), None]:
            end = sentence_end.end() if sentence_end else len(text)
            words = [word for word in text[start:end].split() if re.search(r"\w", word)]
            if len(words) > limit:
                offset = start + len(text[start:end]) - len(text[start:end].lstrip())
                index = max(line for position, line in starts if position <= offset)
                if not reviewed(lines, index):
                    kind = "long step" if is_item else "long sentence"
                    found.append(
                        finding(
                            relative,
                            index + 1,
                            kind,
                            f"{len(words)} words; split it to {limit} or fewer",
                        )
                    )
            start = end
    return found


def marker_findings(relative, lines):
    return [
        finding(
            relative, index + 1, "marker without reason", "add a reason after docs-ok:"
        )
        for index, line in enumerate(lines)
        for marker in MARKER.finditer(line)
        if not marker.group(1).strip()
    ]


def repository_files(root):
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=root,
        capture_output=True,
        check=True,
    ).stdout.decode("utf-8")
    return [
        name
        for name in sorted(set(filter(None, listed.split("\0"))))
        if (root / name).is_file()
    ]


def violations(root=ROOT):
    found = []
    for relative in pages(root):
        if not matches(relative, KEPT_PAGES):
            message = "the code is the source of truth; put this in names, types, tests or the commit message"
            found.append(finding(relative, 1, "loose document", message))
            continue
        if matches(relative, UNCHECKED_PAGES) or not relative.endswith(".md"):
            continue
        path = root / relative
        lines = path.read_text(encoding="utf-8").splitlines()
        found += marker_findings(relative, lines)
        found += link_findings(root, path, relative, lines)
        found += sentence_findings(relative, lines)
    return sorted(found, key=lambda item: (item["path"], item["line"], item["rule"]))


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Reject loose documents, and keep the few permitted pages linked and short."
    )
    parser.add_argument("--json", action="store_true", help="print findings as JSON")
    args = parser.parse_args(argv)
    found = violations()
    if args.json:
        print(json.dumps({"findings": found}, indent=2))
    for item in found:
        print(
            f"{item['path']}:{item['line']}: {item['rule']} ({item['message']})",
            file=sys.stderr,
        )
    if found:
        print(
            "Documentation policy: FAIL. Delete a loose document. For a permitted page, "
            "fix the text or add a reviewed `<!-- docs-ok: <reason> -->` marker on the "
            "line or the line above.",
            file=sys.stderr,
        )
        return 1
    print("Documentation policy: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
