"""Shared source projections for database-free architecture regression tests."""

from functools import cache
from pathlib import Path
import re
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from docs.api.rust_schema import closing, masked_literals

sys.path.pop(0)
ROOT = Path(__file__).resolve().parents[1]


@cache
def rust(path):
    text = path.read_text()
    # Find comments outside literals, including raw SQL and URLs. Keep line
    # boundaries for attributes and never join identifiers across comments.
    parts = []
    start = 0
    for comment in re.finditer(r"//[^\n]*|/\*.*?\*/", masked_literals(text), re.S):
        parts.extend((text[start : comment.start()], " "))
        start = comment.end()
    return "".join((*parts, text[start:]))


@cache
def source(path):
    return module_source((ROOT / path).resolve(), set())


def module_source(resolved, visited):
    if resolved in visited:
        return ""
    visited.add(resolved)
    if resolved.suffix != ".rs":
        return resolved.read_text()
    text = rust(resolved)
    modules = re.findall(r'#\s*\[\s*path\s*=\s*"([^"]+)"\s*\]\s*mod\s+\w+\s*;', text)
    modules.extend(re.findall(r'\binclude!\s*\(\s*"([^"]+\.rs)"\s*,?\s*\)', text))
    paths = [resolved.parent / relative for relative in modules]
    directory = resolved.parent if resolved.name == "mod.rs" else resolved.with_suffix("")
    if directory.is_dir():
        for name in re.findall(r"\bmod\s+(\w+)\s*;", masked_literals(text)):
            for candidate in (directory / f"{name}.rs", directory / name / "mod.rs"):
                if candidate.is_file():
                    paths.append(candidate)
    for module in paths:
        if "tests" not in module.parts:
            text += "\n" + module_source(module.resolve(), visited)
    return text


def block(text, pattern, label=None, *, left="{", right="}"):
    """Select a braced scope, not everything up to the next local variable."""
    masked = masked_literals(text)
    match = re.search(pattern, masked)
    if not match:
        raise AssertionError(f"Missing scope: {label or pattern}")
    opening = masked.index(left, match.start())
    return text[match.start() : closing(text, opening, left, right) + 1]


def constant(text, name):
    match = re.search(rf"\bconst\s+{name}\s*:[^=]+=", masked_literals(text))
    if not match:
        raise AssertionError(f"Missing constant: {name}")
    return text[match.end() : masked_literals(text).index(";", match.end())]


@cache
def function(path, name):
    text = source(path)
    pattern = rf"\bfn\s+{re.escape(name)}\b"
    root = ROOT / path
    # Crate entry points can delegate to sibling modules. Resolve a moved
    # handler only when exactly one declared module owns its definition.
    if root.name in ("lib.rs", "main.rs") and not re.search(pattern, masked_literals(text)):
        candidates = []
        for module in re.findall(r"\bmod\s+(\w+)\s*;", masked_literals(text)):
            sibling = root.with_name(f"{module}.rs")
            if sibling.is_file() and re.search(pattern, masked_literals(rust(sibling))):
                candidates.append(sibling)
        if len(candidates) != 1:
            raise AssertionError(f"Expected a single {name} in {path}, found {candidates}")
        text = rust(candidates[0])
    return block(text, pattern, f"{path}:{name}")


def calls(text, *, functions_only=False):
    """Direct Rust dependencies, ignoring comments, literal examples and declarations."""
    code = masked_literals(text)
    names = []
    pattern = r"(?:(\bfn)\s+|(\.)\s*)?\b(\w+)\s*(?:::\s*<[^;{}()]*>)?\s*\("
    for declaration, method, name in re.findall(pattern, code):
        if declaration or (functions_only and method):
            continue
        names.append(name)
    return names


class BoundaryCase(unittest.TestCase):
    def dependencies(self, text, *, required=(), forbidden=(), functions_only=False):
        names = set(calls(text, functions_only=functions_only))
        self.assertFalse(set(required) - names, f"Missing dependencies: {set(required) - names}")
        self.assertFalse(
            set(forbidden) & names, f"Forbidden dependencies: {set(forbidden) & names}"
        )

    def ordered(self, text, *names):
        """Only for architectural fences, e.g. authorization before a protected read."""
        remaining = iter(calls(text))
        for name in names:
            self.assertIn(name, remaining, f"Expected dependencies in order: {names}")
