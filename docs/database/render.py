#!/usr/bin/env python3
"""Render the generated UML LAML source with Graphviz; never a silent LAML fallback.

The Factory graph exceeds the current LAML router's capabilities. This adapter
reads classes and associations directly from .laml, preserving that source as
the diagram definition. It intentionally accepts only our generated subset.
"""

import argparse
import html
import json
import re
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent


def parse(source):
    tables, relations = {}, []
    current = None
    for line in source.splitlines():
        line = line.strip()
        if match := re.fullmatch(
            r'class (\w+)\(label=("(?:\\.|[^"\\])*"); style-classes=(\w+)\) <<table>> \{', line
        ):
            current = {"heading": json.loads(match[2]), "style": match[3], "columns": []}
            tables[match[1]] = current
        elif match := re.fullmatch(r"@\w+\(style-classes=(\w+)\) (\w+): (\w+)", line):
            if current is None:
                raise ValueError(f"Attribute outside a class: {line}")
            current["columns"].append((match[2], match[3], match[1]))
        elif match := re.fullmatch(r'@(\w+) (\w+) "([^"]+)" -- "([^"]+)" (\w+) : (.+)', line):
            relations.append(match.groups())
        elif line == "}":
            current = None
        elif line.startswith(("class ", "@")):
            raise ValueError(f"Unsupported generated UML notation: {line}")
    if not tables or any(a not in tables or b not in tables for _, a, _, _, b, _ in relations):
        raise ValueError("Incomplete UML table/association model")
    return tables, relations


def sql_type(typ):
    flags = []
    if typ.endswith("_IMPLICIT"):
        typ = typ.removesuffix("_IMPLICIT")
        flags.append("IMPLICIT")
    nullable = typ.endswith("_NULL")
    typ = typ.removesuffix("_NULL")
    flags.insert(0, "NULL" if nullable else "NN")
    if match := re.fullmatch(r"NUMERIC_(\d+)_(\d+)", typ):
        typ = f"NUMERIC({match[1]},{match[2]})"
    return typ.replace("DOUBLE_PRECISION", "DOUBLE PRECISION"), flags


def dot(source, name):
    tables, relations = parse(source)
    quote = lambda value: json.dumps(value, ensure_ascii=False)
    esc = html.escape
    lines = [
        "digraph ERM {",
        'graph [rankdir=LR, bgcolor="#101923", pad=0.6, nodesep=0.55, ranksep=2.0, pack=80, packmode="node", '
        'fontname="DejaVu Sans", fontsize=22, fontcolor="#e5edf5", labelloc=t, '
        "splines=spline, outputorder=edgesfirst];",
        'node [shape=plain, fontname="DejaVu Sans", fontsize=12];',
        'edge [dir=none, fontname="DejaVu Sans", fontsize=10, color="#8fb9d8", '
        'fontcolor="#b7cfe0", labelfontcolor="#e5edf5", labelfontsize=11, labeldistance=2];',
        f"label={quote(f'{name} · UML-ERM · {len(tables)} Tabellen · {len(relations)} Assoziationen' + chr(10) + 'Blau: SQL-FK · Violett / LOGICAL: Anwendung, kein SQL-FK · PK/FK/NN/NULL an Attributen')};",
    ]
    for table, data in tables.items():
        border = "#b49ae8" if data["style"] == "runtime" else "#68a7da"
        heading = "<BR/>".join(esc(line) for line in data["heading"].splitlines())
        rows = [
            f'<TR><TD COLSPAN="2" BGCOLOR="#26374a"><FONT COLOR="#ffffff"><B>«table»<BR/>{heading}</B></FONT></TD></TR>'
        ]
        for col, typ, key in data["columns"]:
            typ, flags = sql_type(typ)
            keys = {"pk": ["PK"], "fk": ["FK"], "pk_fk": ["PK", "FK"]}.get(key, [])
            color = {"pk": "#76c6ff", "fk": "#ffcb77", "pk_fk": "#d5b3ff"}.get(key, "#e5edf5")
            rows.append(
                f'<TR><TD ALIGN="LEFT"><FONT COLOR="{color}">{esc(col)}</FONT></TD>'
                f'<TD ALIGN="LEFT"><FONT COLOR="{color}">{esc(typ)} [{", ".join(keys + flags)}]</FONT></TD></TR>'
            )
        label = f'<TABLE BORDER="1" CELLBORDER="0" CELLSPACING="0" CELLPADDING="5" COLOR="{border}" BGCOLOR="#172331">{"".join(rows)}</TABLE>'
        lines.append(f"{table} [id={quote('table_' + table)}, label=<{label}>];")
    for identifier, source, source_mult, target_mult, target, label in relations:
        logical = identifier.startswith("logical_")
        attrs = [
            f"id={quote(identifier)}",
            f"headlabel={quote(source_mult)}",
            f"taillabel={quote(target_mult)}",
            f"label={quote(label)}",
            f"tooltip={quote(source + ' → ' + target + ': ' + label)}",
        ]
        if logical:
            attrs += [
                'color="#b49ae8"',
                'fontcolor="#d0bce9"',
                "style=dashed",
                "constraint=true" if name == "runner" else "constraint=false",
            ]
        # Reverse only the layout direction: cardinalities stay at their classes.
        lines.append(f"{target} -> {source} [{', '.join(attrs)}];")
    lines.append("}")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("component", choices=("factory", "runner"))
    args = parser.parse_args()
    source = HERE / f"{args.component}.laml"
    rendered = subprocess.run(
        ["dot", "-Tsvg"],
        input=dot(source.read_text(), args.component),
        text=True,
        capture_output=True,
    )
    if rendered.returncode:
        raise SystemExit(rendered.stderr)
    (HERE / f"{args.component}.svg").write_text(rendered.stdout)
    print(f"{args.component}.svg: Graphviz render of {source.name}")


if __name__ == "__main__":
    main()
