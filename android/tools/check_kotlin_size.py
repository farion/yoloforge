#!/usr/bin/env python3
"""Conservative Kotlin size gate: every source file is at most 800 code lines.

The file-wide bound also bounds every nested/local/anonymous class and prevents
moving a giant class into giant top-level functions. Tests use the same limit.
Comments and blank lines do not count; multiline string content does.
"""

import argparse
import ntpath
import os
from pathlib import Path
import sys

LIMIT = 800


def io_path(path, *, windows=os.name == "nt"):
    """Keep long checkout paths usable for Windows filesystem operations."""
    path = os.fspath(path)
    if not windows:
        return path
    path = ntpath.abspath(path)
    if path.startswith(("\\\\?\\", "\\\\.\\")):
        return path
    if path.startswith("\\\\"):
        return "\\\\?\\UNC\\" + path[2:]
    return "\\\\?\\" + path


ROOT = Path(io_path(__file__)).resolve().parents[1]


def code_lines(text):
    """Remove comments lexically, preserving strings, backticks and newlines."""
    result = []
    index = 0
    block_depth = 0
    quote = None
    while index < len(text):
        pair = text[index : index + 2]
        triple = text[index : index + 3]
        char = text[index]
        if block_depth:
            if pair == "/*":
                block_depth += 1
                index += 2
            elif pair == "*/":
                block_depth -= 1
                index += 2
            else:
                if char == "\n":
                    result.append("\n")
                index += 1
        elif quote:
            if quote == '"""' and triple == quote:
                result.append(triple)
                index += 3
                quote = None
            elif quote != '"""' and char == quote:
                result.append(char)
                index += 1
                quote = None
            elif quote in ('"', "'") and char == "\\":
                result.append(text[index : index + 2])
                index += 2
            else:
                result.append(char)
                index += 1
        elif pair == "//":
            end = text.find("\n", index)
            index = len(text) if end < 0 else end
        elif pair == "/*":
            # Separate tokens on both sides of an inline comment.
            result.append(" ")
            block_depth = 1
            index += 2
        elif triple == '"""':
            quote = triple
            result.append(triple)
            index += 3
        elif char in ('"', "'", "`"):
            quote = char
            result.append(char)
            index += 1
        else:
            result.append(char)
            index += 1
    return sum(bool(line.strip()) for line in "".join(result).splitlines())


def source_roots(root):
    """Include app, shared and future Gradle modules, excluding build outputs."""
    for path in sorted(Path(io_path(root)).glob("*/src")):
        if path.is_dir():
            yield path


def violations(root):
    # Also check misplaced files directly below src/ rather than silently skipping them.
    for sources in source_roots(root):
        for path in sorted(sources.rglob("*.kt")):
            size = code_lines(path.read_text(encoding="utf-8"))
            if size > LIMIT:
                yield path, size


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=lambda path: Path(io_path(path)), default=ROOT)
    args = parser.parse_args()
    failures = list(violations(args.root))
    for path, size in failures:
        print(f"{path}: {size} Kotlin code lines (maximum {LIMIT})", file=sys.stderr)
    if failures:
        return 1
    print(f"Kotlin size check passed (maximum {LIMIT} code lines per file, including tests).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
