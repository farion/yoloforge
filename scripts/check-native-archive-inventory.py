#!/usr/bin/env python3
"""Check native-archive-stream-inventory.py output against the codec.

The input contains field paths, tool names, kinds and counts, never payloads.
This complements (does not replace) the transactional migration's value checks.
"""
import argparse
import runpy
import sys
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("inventory", type=Path)
args = parser.parse_args()
source = Path(__file__).with_name("generate-native-archive.py")
argv = sys.argv
try:
    sys.argv = [str(source), "--check"]
    contract = runpy.run_path(str(source))
finally:
    sys.argv = argv

kinds = {
    "Text": {"text", "null"}, "Number": {"int", "uint", "float", "null"},
    "Bool": {"bool", "null"}, "Object": {"object", "null"},
    "Array": {"array", "null"}, "ObjectText": {"object", "text", "null"},
    "ObjectNumber": {"object", "int", "uint", "float", "null"},
    "NumberText": {"text", "int", "uint", "float", "null"},
}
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
for line in args.inventory.read_text().splitlines():
    fields = line.split("|")
    if len(fields) != 4 or not fields[3].isdigit():
        continue
    path, tool, kind, count = fields
    total += int(count)
    if tool != "-":
        tool_names.add(tool)
        if tool not in contract["tool_inputs"]:
            unknown.append((path, tool, "missing-tool-adapter", count))
        else:
            parts=path.split(".")
            for prefix in [("content","[]","state","input"),("parts","[]","state","input"),
                           ("content","[]","input"),("parts","[]","input")]:
                if tuple(parts[:len(prefix)])==prefix and len(parts)>len(prefix):
                    field=parts[len(prefix)]
                    if field!="[]" and field not in contract["tool_inputs"][tool]:
                        unknown.append((path, tool, "missing-tool-input-field", count))
    if kind not in expected.get(path, set()):
        unknown.append((path, tool, kind, count))
print(f"Observed nodes: {total}; tools: {', '.join(sorted(tool_names))}")
for row in unknown:
    print("UNSUPPORTED " + "|".join(row))
if unknown:
    raise SystemExit(f"{len(unknown)} unsupported path/type combinations")
print("All observed structural paths and value kinds have fixed adapters.")
