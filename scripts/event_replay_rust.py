"""Read Rust wire contracts and emit formatted historical mappings by domain."""

from collections import defaultdict
from pathlib import Path
import re
import subprocess
from tempfile import TemporaryDirectory


def split(s, delimiter=","):
    result, start, stack, string, escape = [], 0, [], False, False
    for i, c in enumerate(s):
        if string:
            if escape:
                escape = False
            elif c == "\\":
                escape = True
            elif c == '"':
                string = False
        elif c == '"':
            string = True
        elif c in "({[<":
            stack.append(c)
        elif c in ")}]>":
            if stack:
                stack.pop()
        elif c == delimiter and not stack:
            result.append(s[start:i].strip())
            start = i + 1
    result.append(s[start:].strip())
    return [x for x in result if x]


def block(s, start):
    opening = s[start]
    closing = {"{": "}", "(": ")"}[opening]
    depth = 1
    for i in range(start + 1, len(s)):
        if s[i] == opening:
            depth += 1
        elif s[i] == closing:
            depth -= 1
            if not depth:
                return s[start + 1 : i], i
    raise ValueError(s[start : start + 80])


def snake(s):
    return re.sub(r"(?<!^)(?=[A-Z])", "_", s).lower()


def fields(body):
    result = {}
    for f in split(body):
        attrs = " ".join(re.findall(r"#\[.*?\]", f, re.S))
        f = re.sub(r"#\[.*?\]", "", f, flags=re.S).strip()
        m = re.match(r"(?:pub(?:\([^)]*\))?\s+)?(\w+)\s*:\s*(.*)", f, re.S)
        if not m:
            raise ValueError(f"Unrecognized contract field: {f}")
        name, ty = m.groups()
        renamed = re.search(r'\brename\s*=\s*"([^"]+)"', attrs)
        result[
            ("@flatten:" + name) if "flatten" in attrs else (renamed[1] if renamed else name)
        ] = ty.strip()
    return result


def wire_types(root):
    types = {}
    sources = list((root / "crates/factory-core/src").glob("*.rs"))
    sources += list((root / "crates/factory-protocol/src").glob("*.rs"))
    sources += [
        root / f"crates/factoryd/src/store/{name}.rs"
        for name in [
            "routing",
            "memory",
            "question_orchestrator",
            "workspace_recovery",
            "chat_admin",
        ]
    ]
    for p in sources:
        s = re.sub(r"//[^\n]*", "", p.read_text())
        if p.stem == "project_sync":
            s = re.sub(r"\bProject\b", "ProjectSyncProject", s)
        if p.stem in ("project_sync", "releases"):
            prefix_name = "".join(w.title() for w in p.stem.split("_"))
            s = re.sub(r"\b(State|Status)\b", lambda m: prefix_name + m[1], s)
        for m in re.finditer(r"\b(?:pub(?:\([^)]*\))?\s+)?(struct|enum)\s+(\w+)\s*([({])", s):
            typ, name, opening = m.groups()
            body, end = block(s, m.end() - 1)
            if name in ("Evaluation", "Decision"):
                name = "".join(w.title() for w in p.stem.split("_")) + name
            if typ == "struct":
                types[name] = (
                    ("alias", body.replace("pub ", "").strip())
                    if opening == "("
                    else ("object", fields(body))
                )
            else:
                prefix = s[
                    max(s.rfind("}", 0, m.start()), s.rfind(";", 0, m.start())) + 1 : m.start()
                ]
                tag = re.search(r'tag\s*=\s*"([^"]+)"', prefix)
                union = {}
                scalar = False
                for v in split(body):
                    v = re.sub(r"#\[.*?\]", "", v, flags=re.S).strip()
                    vm = re.match(r"(\w+)\s*([({])?", v)
                    if not vm:
                        raise ValueError(v)
                    variant, shape = vm.groups()
                    if shape == "{":
                        f = fields(block(v, v.index("{"))[0])
                        if tag or "untagged" in prefix:
                            union.update(f)
                        else:
                            custom = name + variant
                            types[custom] = ("object", f)
                            union[snake(variant)] = custom
                    elif shape == "(":
                        ty = block(v, v.index("("))[0].strip()
                        if "untagged" in prefix:
                            union["@flatten:" + variant] = ty
                        else:
                            union[snake(variant)] = ty
                    else:
                        scalar = True
                if tag:
                    union[tag[1]] = "String"
                    scalar = False
                types[name] = (
                    ("mixed" if scalar else "object", union) if union else ("alias", "String")
                )

    return types


# Keep the fields of large embedded contracts together. References in the
# containing table preserve the wire order, including interleaved fields.
EMBEDDED = {
    "ChatAdminMutationReceipt": [
        "result.result",
        "result.roles",
        "result.binding",
        "result.profile",
        "result.setup",
        "result.proof",
    ],
    "ChatAdminMutationEvent": ["operation.body"],
    "ProjectSetupResult": [
        "command.result",
        "command.agent_spec",
        "command.workspace_spec",
        "project",
    ],
    "RunnerCommand": ["agent_spec", "workspace_spec", "result"],
    "ManualPromptReceipt": ["agent_spec", "workspace_spec", "result"],
    "Question": ["external"],
    "DiscussionEvidence": ["form"],
}


def column_reference(column, groups, constant):
    for path, declarations in groups.items():
        prefix = 'Column { path:&["' + '","'.join(path.split(".")) + '"'
        if column.startswith(prefix):
            name = re.search(r'name:"([^"]+)"', column)[1].upper()
            identifier = f"{constant}_{name}"
            declarations.append(f"pub(super) const {identifier}: Column = {column[:-1]};")
            return f"{path.replace('.', '_')}::{identifier},"
    return column


def shared_columns(tables, wire_types):
    """Keep distinct domain types separate, even when their storage looks identical."""
    layouts = defaultdict(list)
    for table, wire_type in zip(tables, wire_types, strict=True):
        layouts[wire_type].append(table[1:-1])
    return {
        wire_type: variants[0]
        for wire_type, variants in layouts.items()
        if len(variants) > 1 and all(columns == variants[0] for columns in variants)
    }


def schema_files(lines, wire_types):
    """Partition generator output without changing table order or indices."""
    tables_start = lines.index("pub(super) const TABLES: &[Table] = &[")
    schemas_start = lines.index("pub(super) const SCHEMAS: &[Schema] = &[")
    table_lines = lines[tables_start + 1 : schemas_start - 1]
    tables = []
    for line in table_lines:
        if line.startswith("Table {"):
            tables.append([])
        tables[-1].append(line)
    schemas = [
        (match[1], int(match[2]), int(match[3]))
        for line in lines[schemas_start + 1 : -1]
        if (match := re.fullmatch(r'Schema \{name:"([^"]+)",start:(\d+),end:(\d+)\},', line))
    ]
    assert schemas and schemas[0][1] == 0 and schemas[-1][2] == len(tables)
    main = lines[: tables_start + 1]
    files = {}
    common = shared_columns(tables, wire_types)
    header = ["// Generated by scripts/generate-event-replay-storage.py.", "use super::*;"]
    declarations = header.copy()
    for wire_type, columns in common.items():
        declarations.append(f"pub(super) const {snake(wire_type).upper()}: &[Column] = &[")
        declarations.extend(columns)
        declarations.append("];")
    files["schema/shared.rs"] = "\n".join(declarations) + "\n"
    previous_end = 0
    for name, start, end in schemas:
        assert start == previous_end and start < end
        previous_end = end
        module = snake(name)
        groups = {path: [] for path in EMBEDDED.get(name, [])}
        domain = header.copy()
        for index in range(start, end):
            table = tables[index]
            constant = re.search(r'name:"([^"]+)"', table[0])[1].upper()
            main.append(f"{module}::{constant},")
            declaration = f"pub(super) const {constant}: Table = " + table[0]
            wire_type = wire_types[index]
            if wire_type in common:
                assert declaration.endswith("columns:&[")
                domain.append(
                    declaration.removesuffix("&[") + f" shared::{snake(wire_type).upper()} }};"
                )
                continue
            domain.append(declaration)
            domain.extend(column_reference(line, groups, constant) for line in table[1:-1])
            assert table[-1] == "]},"
            domain.append("]};")
        for path, declarations in groups.items():
            if not declarations:
                continue
            group = path.replace(".", "_")
            filename = f"{module}/{group}.rs"
            domain.extend([f'#[path = "{filename}"]', f"mod {group};"])
            files[f"schema/{filename}"] = "\n".join([*header, *declarations]) + "\n"
        files[f"schema/{module}.rs"] = "\n".join(domain) + "\n"
    main += ["];", '#[path = "schema/ranges.rs"]', "mod ranges;", "pub(super) use ranges::SCHEMAS;"]
    main += ['#[path = "schema/shared.rs"]', "mod shared;"]
    files["schema/ranges.rs"] = (
        "\n".join(
            [
                main[0],
                "use super::Schema;",
                lines[schemas_start].replace("pub(super)", "pub(in super::super)"),
                *lines[schemas_start + 1 :],
            ]
        )
        + "\n"
    )
    for name, _, _ in schemas:
        module = snake(name)
        main += [f'#[path = "schema/{module}.rs"]', f"mod {module};"]
    files["schema.rs"] = "\n".join(main) + "\n"
    return files


def format_rust(outputs, directory):
    """Run rustfmt once on the generated module tree, also in read-only check mode."""
    with TemporaryDirectory() as tmp:
        paths = {
            path: Path(tmp) / path.relative_to(directory)
            for path in outputs
            if path.suffix == ".rs"
        }
        for path, staged in paths.items():
            staged.parent.mkdir(parents=True, exist_ok=True)
            staged.write_text(outputs[path])
        roots = [staged for staged in paths.values() if staged.parent == Path(tmp)]
        subprocess.run(["rustfmt", "--edition", "2021", *roots], check=True)
        for path, staged in paths.items():
            outputs[path] = staged.read_text()
