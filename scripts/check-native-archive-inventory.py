#!/usr/bin/env python3
"""Check native-archive-stream-inventory.py output against the codec.

The input contains field paths, tool names, kinds and counts, never payloads.
This complements (does not replace) the transactional migration's value checks.
"""

import argparse
import runpy
import sys
from pathlib import Path

kinds = {
    "Text": {"text", "null"},
    "Number": {"int", "uint", "float", "null"},
    "Bool": {"bool", "null"},
    "Object": {"object", "null"},
    "Array": {"array", "null"},
    "ObjectText": {"object", "text", "null"},
    "ObjectNumber": {"object", "int", "uint", "float", "null"},
    "NumberText": {"text", "int", "uint", "float", "null"},
}


def check_inventory(inventory, contract):
    expected = {"": {"object"}, "id": {"text"}}
    prefixes = []
    for name, parent, path, positions, columns in contract["tables"]:
        prefix = [] if parent is None else prefixes[parent] + path + ["[]"]
        prefixes.append(prefix)
        if parent is not None and not any(not field_path for field_path, _, _ in columns):
            expected[".".join(prefix)] = {"object"}
        for path, name, kind in columns:
            expected[".".join(prefix + path)] = kinds[kind]

    unknown = []
    total = 0
    tool_names = set()
    for line in inventory.read_text(encoding="utf-8").splitlines():
        fields = line.split("|")
        if len(fields) != 4 or not fields[3].isdigit():
            continue
        path, tool, kind, count = fields
        total += int(count)
        if tool != "-":
            tool_names.add(tool)
            parts = path.split(".")
            if (
                len(parts) > 2
                and parts[:2] in [["content", "[]"], ["parts", "[]"]]
                and parts[2] not in contract["tool_header_fields"]
            ):
                if kind not in {"object", "array", "text", "int", "uint", "float", "bool", "null"}:
                    unknown.append((path, tool, kind, count))
                continue
        # Native message metadata is an open object; only its root object/null
        # shape is fixed. Descendants share the codec's typed value contract.
        if path.startswith("metadata."):
            if kind not in {"object", "array", "text", "int", "uint", "float", "bool", "null"}:
                unknown.append((path, tool, kind, count))
            continue
        if kind not in expected.get(path, set()):
            unknown.append((path, tool, kind, count))
    print(f"Observed nodes: {total}; tools: {', '.join(sorted(tool_names))}")
    for row in unknown:
        print("UNSUPPORTED " + "|".join(row))
    if unknown:
        raise SystemExit(f"{len(unknown)} unsupported path/type combinations")
    print(
        "All observed envelope fields, open message metadata and schema-independent tool payloads are supported."
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inventory", type=Path)
    args = parser.parse_args()
    source = Path(__file__).with_name("generate-native-archive.py")
    argv = sys.argv
    try:
        sys.argv = [str(source), "--check"]
        contract = runpy.run_path(str(source), run_name="__main__")
    finally:
        sys.argv = argv
    check_inventory(args.inventory, contract)


if __name__ == "__main__":
    main()
