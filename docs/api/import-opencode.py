#!/usr/bin/env python3
"""Import /openapi.json exported from an OpenCode instance (no service startup).

Example: python3 docs/api/import-opencode.py /tmp/opencode/export.json \
             --source 'OpenCode 2.4.1 instance export' --date 2026-12-04
"""

import argparse
import json
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument(
        "--source", required=True, help="URL or provenance of the export; no secrets"
    )
    parser.add_argument("--date", required=True, help="Retrieval date (YYYY-MM-DD)")
    args = parser.parse_args()
    doc = json.loads(args.input.read_text())
    if not doc.get("openapi", "").startswith("3.1.") or not doc.get("paths"):
        raise SystemExit("Expected an OpenAPI 3.1 document with paths")
    doc["x-yoloforge-source"] = {"source": args.source, "retrieved": args.date}
    doc["servers"] = [
        {
            "url": "http://127.0.0.1:4096",
            "description": "OpenCode loopback; replace with the registered instance URL",
        }
    ]
    # Upstream has duplicate top-level tag declarations. Keep the first of each
    # name so validators accept the document; route tags are unchanged.
    seen = set()
    tags = []
    for tag in doc.get("tags", []):
        if tag["name"] not in seen:
            tags.append(tag)
            seen.add(tag["name"])
    if tags:
        doc["tags"] = tags
    doc.setdefault("components", {}).setdefault("securitySchemes", {})["OpenCodeBasic"] = {
        "type": "http",
        "scheme": "basic",
        "description": "Managed instance: username opencode, private instance password. Server authentication is outside the upstream route contract.",
    }
    doc["security"] = [{"OpenCodeBasic": []}]
    for item in doc["paths"].values():
        for method, operation in item.items():
            if method in ("get", "put", "post", "patch", "delete", "options", "head"):
                operation.pop("security", None)
    target = Path(__file__).resolve().parent / "opencode.openapi.json"
    target.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n")
    print(f"Imported {len(doc['paths'])} OpenCode paths")


if __name__ == "__main__":
    main()
