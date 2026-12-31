#!/usr/bin/env python3

from pathlib import Path
import argparse
import json
import re
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
CPP_SUFFIXES = {".cc", ".cpp", ".cxx", ".h", ".hh", ".hpp", ".hxx", ".mm"}
INCLUDE = re.compile(r'^\s*#\s*include\s*[<"]([^">]+)[">]')

DESKTOP_LAYERS = ("design_system", "bridge", "models", "widgets", "tools", "app")
DESKTOP_RANK = {layer: rank for rank, layer in enumerate(DESKTOP_LAYERS)}

INCLUDE_EXCEPTIONS = {
    (
        "desktop/widgets/preferences_dialog/preferences_dialog.cpp",
        "app/appearance_controller.h",
    ): "debt: the preferences dialog drives the main-window AppearanceController directly",
}

BRIDGE_SOURCE = "crates/bridge/src/lib.rs"
BRIDGE_BLOCK = re.compile(r'extern "Rust" \{(.*?)\n    \}', re.S)
BRIDGE_FUNCTION = re.compile(r"^\s*fn (\w+_\w+)\(", re.M)
CALL = re.compile(r"(?<![\w.>])(\w+_\w+)\s*\(")
RUST_TYPE = re.compile(r"\brust::(?:Box|Vec|String|Str|Slice)\b")

CRATE_PREFIX = "choscordb-"
CONTRACTS, SERVICES, COMPOSITION, COMPOSITION_ROOT = range(4)
CRATE_LAYERS = {
    "driver-api": CONTRACTS,
    "core": COMPOSITION,
    "bridge": COMPOSITION_ROOT,
    "crash-tests": COMPOSITION_ROOT,
    "fuzz-targets": COMPOSITION_ROOT,
}
DRIVER = re.compile(r"^driver-(?!api$)")
LAYERED_SECTIONS = ("dependencies", "build-dependencies")
ALL_SECTIONS = (*LAYERED_SECTIONS, "dev-dependencies")


def finding(path, line, rule, advice):
    return {"path": path, "line": line, "rule": rule, "advice": advice}


def desktop_layer(relative):
    parts = Path(relative).parts
    return parts[1] if len(parts) > 2 and parts[0] == "desktop" else None


def include_findings(root):
    found, seen = [], set()
    desktop = root / "desktop"
    if not desktop.is_dir():
        return found
    for path in sorted(desktop.rglob("*")):
        if path.suffix not in CPP_SUFFIXES or not path.is_file():
            continue
        relative = path.relative_to(root).as_posix()
        layer = desktop_layer(relative)
        if layer not in DESKTOP_RANK:
            found.append(
                finding(
                    relative,
                    1,
                    "unranked desktop directory",
                    f"add desktop/{layer}/ to DESKTOP_LAYERS in scripts/ci/layer_policy.py",
                )
            )
            continue
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        for number, line in enumerate(lines, 1):
            match = INCLUDE.match(line)
            if not match:
                continue
            target = match.group(1)
            target_layer = target.split("/", 1)[0] if "/" in target else None
            if target_layer not in DESKTOP_RANK:
                continue
            if DESKTOP_RANK[target_layer] <= DESKTOP_RANK[layer]:
                continue
            key = (relative, target)
            if key in INCLUDE_EXCEPTIONS:
                seen.add(key)
                continue
            found.append(
                finding(
                    relative,
                    number,
                    "include of a higher desktop layer",
                    f"desktop/{layer} must not include {target}; move the shared "
                    f"type down to desktop/{layer} or below",
                )
            )
    for relative, target in sorted(set(INCLUDE_EXCEPTIONS) - seen):
        found.append(
            finding(
                relative,
                1,
                "stale layer exception",
                f"the include of {target} is gone; delete its INCLUDE_EXCEPTIONS entry",
            )
        )
    return found


def bridge_functions(root):
    source = root / BRIDGE_SOURCE
    if not source.is_file():
        return set()
    return {
        name
        for block in BRIDGE_BLOCK.findall(source.read_text(encoding="utf-8"))
        for name in BRIDGE_FUNCTION.findall(block)
    }


def adapter_findings(root):
    functions = bridge_functions(root)
    found = []
    desktop = root / "desktop"
    if not desktop.is_dir():
        return found
    for path in sorted(desktop.rglob("*")):
        if path.suffix not in CPP_SUFFIXES or not path.is_file():
            continue
        relative = path.relative_to(root).as_posix()
        if desktop_layer(relative) == "bridge":
            continue
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        for number, line in enumerate(lines, 1):
            called = [name for name in CALL.findall(line) if name in functions]
            if not called and not RUST_TYPE.search(line):
                continue
            used = called[0] if called else "a rust:: type"
            found.append(
                finding(
                    relative,
                    number,
                    "engine use outside desktop/bridge",
                    f"{used} belongs behind a wrapper in desktop/bridge; call the wrapper",
                )
            )
    return found


def workspace_manifests(root):
    manifest = root / "Cargo.toml"
    if not manifest.is_file():
        return []
    workspace = tomllib.loads(manifest.read_text(encoding="utf-8")).get("workspace", {})
    excluded = {(root / item).resolve() for item in workspace.get("exclude", [])}
    found = []
    for pattern in workspace.get("members", []):
        for member in sorted(root.glob(pattern)):
            path = member / "Cargo.toml"
            if path.is_file() and member.resolve() not in excluded:
                found.append(path)
    return found


def dependency_tables(document):
    tables = [document]
    for target in document.get("target", {}).values():
        tables.append(target)
    for table in tables:
        for section in ALL_SECTIONS:
            for key, spec in table.get(section, {}).items():
                package = spec.get("package", key) if isinstance(spec, dict) else key
                yield section, key, package


def dependency_line(text, key):
    pattern = re.compile(
        rf"^\s*(?:{re.escape(key)}\s*=|\[[^\]]*dependencies\.{re.escape(key)}\])"
    )
    for number, line in enumerate(text.splitlines(), 1):
        if pattern.match(line):
            return number
    return 1


def crate_name(package):
    return package.removeprefix(CRATE_PREFIX)


def crate_graph(root):
    crates = {}
    for path in workspace_manifests(root):
        text = path.read_text(encoding="utf-8")
        document = tomllib.loads(text)
        name = document.get("package", {}).get("name")
        if name:
            crates[name] = (path.relative_to(root).as_posix(), text, document)
    graph = {}
    for name, (relative, text, document) in crates.items():
        edges = []
        for section, key, package in dependency_tables(document):
            if package in crates:
                edges.append((section, package, dependency_line(text, key)))
        graph[name] = (relative, edges)
    return graph


def crate_findings(graph):
    found = []
    for name, (relative, edges) in sorted(graph.items()):
        crate = crate_name(name)
        rank = CRATE_LAYERS.get(crate, SERVICES)
        for section, dependency, line in edges:
            if section not in LAYERED_SECTIONS:
                continue
            target = crate_name(dependency)
            target_rank = CRATE_LAYERS.get(target, SERVICES)
            if target_rank > rank:
                found.append(
                    finding(
                        relative,
                        line,
                        "crate depends on a higher layer",
                        f"{crate} must not depend on {target}; the layers are "
                        "driver-api < drivers and services < core < bridge",
                    )
                )
            elif DRIVER.match(target) and rank != COMPOSITION_ROOT:
                found.append(
                    finding(
                        relative,
                        line,
                        "only bridge depends on a driver",
                        f"{crate} must not depend on {target}; put the contract in "
                        "driver-api and let bridge create the driver",
                    )
                )
    return found


def cycle_findings(graph):
    edges = {
        name: sorted({dependency for _, dependency, _ in graph[name][1]})
        for name in graph
    }
    index, low, stack, on_stack, components = {}, {}, [], set(), []

    def visit(node):
        index[node] = low[node] = len(index)
        stack.append(node)
        on_stack.add(node)
        for successor in edges[node]:
            if successor not in index:
                visit(successor)
                low[node] = min(low[node], low[successor])
            elif successor in on_stack:
                low[node] = min(low[node], index[successor])
        if low[node] == index[node]:
            component = []
            while True:
                member = stack.pop()
                on_stack.discard(member)
                component.append(member)
                if member == node:
                    break
            if len(component) > 1 or node in edges[node]:
                components.append(sorted(component))

    for node in sorted(edges):
        if node not in index:
            visit(node)
    return [
        finding(
            graph[component[0]][0],
            1,
            "crate dependency cycle",
            "break the cycle between "
            + ", ".join(crate_name(member) for member in component),
        )
        for component in sorted(components)
    ]


def violations(root=ROOT):
    graph = crate_graph(root)
    return (
        include_findings(root)
        + adapter_findings(root)
        + crate_findings(graph)
        + cycle_findings(graph)
    )


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Reject includes and crate dependencies that break the layer order."
    )
    parser.add_argument("--json", action="store_true", help="print findings as JSON")
    args = parser.parse_args(argv)
    found = violations()
    if args.json:
        print(json.dumps({"findings": found}, indent=2))
    for item in found:
        print(
            f"{item['path']}:{item['line']}: {item['rule']} ({item['advice']})",
            file=sys.stderr,
        )
    if found:
        print(
            "Layer policy: FAIL. Move the shared type down a layer, or add a reviewed "
            "INCLUDE_EXCEPTIONS entry with the reason.",
            file=sys.stderr,
        )
        return 1
    print("Layer policy: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
