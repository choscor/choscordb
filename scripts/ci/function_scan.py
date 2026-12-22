from dataclasses import dataclass, replace
import re

from source_mask import blanked, block_close, item_end

RUST_ITEM = re.compile(
    r"\b(?:(?P<fn>fn)\s+(?P<name>\w+)|(?P<impl>impl)\b(?P<head>[^;{]*)\{|"
    r"trait\s+(?P<trait>\w+)[^;{]*\{|mod\s+\w+\s*\{)"
)
CPP_CONTAINER = re.compile(
    r"^(?:inline\s+)?(?:extern\s*\"[^\"]*\"|namespace\b|(?:template\s*<.*>\s*)?"
    r"(?:class|struct|union)\b|@(?:interface|implementation|protocol)\b)",
    re.S,
)
CPP_NAME = re.compile(
    r"((?:[A-Za-z_]\w*(?:<[^<>]*>)?::)*(?:operator\W+|~?[A-Za-z_]\w*))\s*$"
)
CPP_CLASS = re.compile(r"(?:class|struct|union)\s+(\w+)")
OBJC_METHOD = re.compile(r"^[-+]\s*\([^)]*\)\s*(\w+)")
DIRECTIVE = re.compile(r"^[ \t]*#(?:.*\\\n)*.*$", re.M)
ACCESS_LABEL = re.compile(
    r"^\s*(?:(?:(?:public|private|protected)(?:\s+slots)?|signals|slots)\s*:(?!:)\s*)+"
)
MEMBER_INITIALIZER = re.compile(r"\)\s*:[^:]")
CLOSURE_BEFORE = re.compile(r"(?:^|[(,={\[;&|>]|\bmove|\breturn|\belse)\s*$")
RUST_BRANCH = re.compile(r"\b(?:if|while|for)\b(?!\s*<)|&&|=>")
CPP_BRANCH = re.compile(r"\b(?:if|while|for|case|catch)\b|&&|\|\||\?")


@dataclass(frozen=True)
class Function:
    name: str
    line: int
    lines: int
    complexity: int


def rust_owner(head):
    head = re.sub(r"\bwhere\b.*", "", head, flags=re.S)
    while (shorter := re.sub(r"<[^<>]*>", "", head)) != head:
        head = shorter
    names = re.findall(r"\w+", head.split(" for ")[-1])
    return names[-1] if names else "impl"


def rust_complexity(body):
    branches = len(RUST_BRANCH.findall(body)) - len(re.findall(r"\bmatch\b", body))
    for either in re.finditer(r"\|\|", body):
        if not CLOSURE_BEFORE.search(
            body[max(0, either.start() - 12) : either.start()]
        ):
            branches += 1
    return 1 + max(0, branches)


def cpp_complexity(body):
    return 1 + len(CPP_BRANCH.findall(body))


def numbered(functions):
    seen = {}
    for function in functions:
        count = seen[function.name] = seen.get(function.name, 0) + 1
        suffix = "" if count == 1 else f"#{count}"
        yield replace(function, name=function.name + suffix)


def rust_functions(code):
    found = []

    def scan(start, end, owner):
        position = start
        while item := RUST_ITEM.search(code, position, end):
            if not item["fn"]:
                close = block_close(code, item.end() - 1)
                name = rust_owner(item["head"]) if item["impl"] else item["trait"]
                scan(item.end(), close - 1, name or owner)
                position = close
                continue
            position = item_end(code, item.end())
            body = code[item.start() : position]
            if not body.endswith("}"):
                continue
            name = f"{owner}::{item['name']}" if owner else item["name"]
            found.append(
                Function(
                    name,
                    code.count("\n", 0, item.start()) + 1,
                    body.count("\n") + 1,
                    rust_complexity(body),
                )
            )

    scan(0, len(code), "")
    return list(numbered(found))


def cpp_function_name(head):
    if method := OBJC_METHOD.match(head):
        return method[1]
    depth = 0
    for index, character in enumerate(head):
        if character == "<":
            depth += 1
        elif character == ">" and head[index - 1] != "-":
            depth -= 1
        elif character == "(" and depth <= 0:
            name = CPP_NAME.search(head[:index])
            return re.sub(r"\s+", "", name[1]) if name else None
    return None


def cpp_functions(code):
    code = DIRECTIVE.sub(lambda line: blanked(line[0], 0, len(line[0])), code)
    found = []

    def scan(start, end, owner):
        head_start = position = start
        while position < end:
            character = code[position]
            if character != "{":
                position += 1
                if character in ";}":
                    head_start = position
                continue
            head = ACCESS_LABEL.sub("", code[head_start:position]).strip()
            close = block_close(code, position)
            if CPP_CONTAINER.match(head) and not head.endswith(")"):
                named = CPP_CLASS.search(head)
                scan(position + 1, close - 1, named[1] if named else owner)
                head_start = close
            elif name := cpp_function_name(head):
                following = code[close:end].lstrip()[:1]
                if following in {",", "{"} and MEMBER_INITIALIZER.search(head):
                    position = close
                    continue
                begin = code.index(head, head_start)
                found.append(
                    Function(
                        f"{owner}::{name}" if owner else name,
                        code.count("\n", 0, begin) + 1,
                        code.count("\n", begin, close) + 1,
                        cpp_complexity(code[begin:close]),
                    )
                )
                head_start = close
            position = close

    scan(0, len(code), "")
    return list(numbered(found))
