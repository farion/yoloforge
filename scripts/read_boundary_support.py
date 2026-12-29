"""Shared source projections for database-free architecture regression tests."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]


def source(path, visited=None):
    visited = set() if visited is None else visited
    resolved = (ROOT / path).resolve()
    if resolved in visited:
        return ""
    visited.add(resolved)
    text = resolved.read_text()
    for relative in re.findall(r'#\[path\s*=\s*"([^"]+)"\]\s*mod\s+\w+\s*;', text):
        module = resolved.parent / relative
        if "tests" not in module.parts:
            text += "\n" + source(str(module), visited)
    related = {
        "crates/factory-runner/src/main.rs": ("crates/factory-runner/src", ("main_execution.rs", "main_maintenance.rs")),
        "crates/factoryd/src/lib.rs": ("crates/factoryd/src", ("http_router.rs", "runner_registration.rs")),
        "crates/factoryd/src/store.rs": ("crates/factoryd/src/store",
            ("bootstrap.rs", "bootstrap/bridge.rs", "bootstrap/current.rs", "snapshot_reads.rs")),
        "crates/factoryd/src/store/scheduler.rs": ("crates/factoryd/src/store/scheduler", ("capacity.rs", "tick.rs")),
        "crates/factory-gui/src/project_sync_view.rs": ("crates/factory-gui/src/project_sync_view", ("reads.rs", "targets.rs")),
        "crates/factoryd/src/work_routes.rs": ("crates/factoryd/src/work_routes", ("receive.rs",)),
    }
    if path in related:
        directory, modules = related[path]
        for module in modules:
            text += "\n" + (ROOT / directory / module).read_text()
    return text


def function(path, name):
    text = source(path)
    start = re.search(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn " + re.escape(name) + r"\b", text, re.M).start()
    masked = re.sub(r'"(?:\\.|[^"\\])*"|//[^\n]*|/\*.*?\*/',
                    lambda match: " " * len(match[0]), text, flags=re.S)
    opening = masked.index("{", start)
    depth = 1
    for index in range(opening + 1, len(masked)):
        depth += (masked[index] == "{") - (masked[index] == "}")
        if depth == 0:
            return text[start:index + 1]
    raise AssertionError(f"Unclosed function {path}:{name}")
