from comment_policy import (
    CPP,
    RUST,
    block_end,
    content_end,
    quote_end,
    raw_string_end,
)
import re

TEST_ITEM = re.compile(r"#\[cfg\((?:test|all\(test\b[^\]]*)\)\]")


def blanked(text, start, end):
    return "".join(
        character if character == "\n" else " " for character in text[start:end]
    )


def masked(text, syntax):
    parts = []
    index = 0
    while index < len(text):
        character = text[index]
        end = None
        if character in "bcruULR":
            end = raw_string_end(text, index, syntax.dialect)
        if end is None:
            if text.startswith("/*", index):
                end = block_end(text, index, "/*", "*/", syntax.dialect == "rust")
            elif text.startswith("//", index):
                end = content_end(text, index)
            elif character in syntax.quotes:
                end = quote_end(text, index, syntax)
        if end is None or end == index + 1:
            parts.append(character)
            index += 1
            continue
        literal = character in syntax.quotes
        if literal:
            parts.append(character)
        parts.append(blanked(text, index + literal, end - literal))
        if literal:
            parts.append(character)
        index = end
    return "".join(parts)


def block_close(code, opening):
    depth = 0
    for index in range(opening, len(code)):
        if code[index] == "{":
            depth += 1
        elif code[index] == "}":
            depth -= 1
            if depth == 0:
                return index + 1
    raise ValueError(f"unterminated block at offset {opening}")


def item_end(code, start):
    depth = 0
    for index in range(start, len(code)):
        character = code[index]
        if character in "([":
            depth += 1
        elif character in ")]":
            depth -= 1
        elif depth == 0 and character == ";":
            return index + 1
        elif depth == 0 and character == "{":
            return block_close(code, index)
    return len(code)


def without_test_items(code):
    position = 0
    while match := TEST_ITEM.search(code, position):
        end = item_end(code, match.end())
        code = code[: match.start()] + blanked(code, match.start(), end) + code[end:]
        position = end
    return code


def rust_library_files(root):
    for path in sorted((root / "crates").glob("*/src/**/*.rs")):
        if path.name == "tests.rs" or "tests" in path.relative_to(root).parts[3:-1]:
            continue
        text = path.read_text(encoding="utf-8")
        yield (
            path.relative_to(root).as_posix(),
            without_test_items(masked(text, RUST)),
        )


def desktop_files(root):
    for path in sorted((root / "desktop").rglob("*")):
        if path.is_file() and path.suffix in {".cpp", ".h", ".mm"}:
            text = path.read_text(encoding="utf-8")
            yield path.relative_to(root).as_posix(), masked(text, CPP)
