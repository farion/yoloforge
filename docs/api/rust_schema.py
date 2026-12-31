"""Index Rust sources and derive JSON schemas from wire types."""

import re
from functools import lru_cache
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
DEFS = {}
SOURCES = {}
SCHEMAS = {}
ALIASES = {}
STORE_RETURNS = {}
INCLUDED_BY = {}


def split(text, delimiter=","):
    """Split Rust lists at top level, respecting attributes and generic types."""
    parts, start, stack, quoted, escape = [], 0, [], False, False
    for i, char in enumerate(text):
        if quoted:
            if char == '"' and not escape:
                quoted = False
            escape = char == "\\" and not escape
            continue
        if char == '"':
            quoted = True
        elif char in "({[<":
            stack.append(char)
        elif char in ")}]>":
            if stack:
                stack.pop()
        elif char == delimiter and not stack:
            parts.append(text[start:i].strip())
            start = i + 1
    parts.append(text[start:].strip())
    return [p for p in parts if p]


@lru_cache(maxsize=32)
def masked_literals(text):
    # Mask Rust raw strings before counting delimiters; examples contain JSON/braces.
    # A file is scanned for many signatures/definitions. Mask it once, not once
    # per delimiter pair; bound retention independently of repository size.
    return re.sub(
        r"""r(#+)".*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])' """.strip(),
        lambda m: " " * len(m[0]),
        text,
        flags=re.S,
    )


def closing(text, start, left="{", right="}"):
    text = masked_literals(text)
    depth, quoted, escape = 0, False, False
    for i in range(start, len(text)):
        char = text[i]
        if quoted:
            if char == '"' and not escape:
                quoted = False
            escape = char == "\\" and not escape
            continue
        if char == '"':
            quoted = True
        elif char == left:
            depth += 1
        elif char == right:
            depth -= 1
            if depth == 0:
                return i
    raise ValueError(f"Unclosed {left}: {text[start : start + 100]}")


def returned_store_method(body):
    """Find the result-producing store expression, ignoring multi-statement closures."""
    for call in re.finditer(
        r"\b(?:runner_)?db_call\s*\([^;]*?move\s*\|\s*(?:store\s*)?\|\s*(\{?)\s*", body
    ):
        method = re.match(
            r"(?:(?:app\s*\.\s*)?store\s*\.|Store\s*::)\s*(\w+)\s*\(", body[call.end() :]
        )
        if not method:
            continue
        end = closing(body, call.end() + method.end() - 1, "(", ")")
        tail = body[end + 1 :].lstrip()
        if mapped := re.match(r"\.\s*map\s*\(", tail):
            tail = tail[closing(tail, mapped.end() - 1, "(", ")") + 1 :].lstrip()
        if call[1]:
            if not tail.startswith("}"):
                continue
            tail = tail[1:].lstrip()
        if re.match(r",?\s*\)", tail):
            return method[1]
    receive = re.search(r"runner_queue::receive\(.*?\bstore\s*\.\s*(\w+)\s*\(", body, re.S)
    return receive[1] if receive else None


def clean(text):
    text = re.sub(
        r"""r(#+)".*?"\1|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'|//[^\n]*""",
        lambda m: "" if m[0].startswith("//") else m[0],
        text,
        flags=re.S,
    )
    while m := re.search(r"#\[cfg\(test\)\]\s*mod \w+\s*\{", text):
        end = closing(text, m.end() - 1)
        text = text[: m.start()] + text[end + 1 :]
    return text


def module(path):
    if path in INCLUDED_BY:
        return module(INCLUDED_BY[path])
    if "factory-core" in str(path):
        return "core." + ("" if path.stem == "lib" else path.stem + ".")
    if "factory-protocol" in str(path):
        return "protocol." + ("" if path.stem == "lib" else path.stem + ".")
    rel = path.relative_to(ROOT / "crates/factoryd/src").with_suffix("")
    return "http." + ("" if rel.parts == ("lib",) else ".".join(rel.parts) + ".")


def load():
    masked_literals.cache_clear()
    wire_module.cache_clear()
    for index in (INCLUDED_BY, DEFS, SOURCES, SCHEMAS, ALIASES, STORE_RETURNS):
        index.clear()
    for crate in ("factory-core", "factory-protocol", "factoryd"):
        source_root = ROOT / "crates" / crate / "src"
        for path in source_root.rglob("*.rs"):
            for name in re.findall(
                r'include!\s*\(\s*"([^"]+\.rs)"\s*,?\s*\)', path.read_text(encoding="utf-8")
            ):
                included = (path.parent / name).resolve()
                if included.is_relative_to(source_root) and included.is_file():
                    INCLUDED_BY[included] = path
    for path in sorted((ROOT / "crates/factoryd/src").rglob("*.rs")):
        if path.name != "store.rs" and "store" not in path.parts:
            continue
        text = clean(path.read_text(encoding="utf-8"))
        code = masked_literals(text)
        store_impls = [
            (match.end(), closing(code, match.end() - 1))
            for match in re.finditer(r"\bimpl\s+Store\s*\{", code)
        ]
        for m in re.finditer(r"pub(?:\([^)]*\))?\s+fn (\w+)\s*\(", text):
            end = closing(text, m.end() - 1, "(", ")")
            signature = text[m.end() : end]
            if "&self" not in signature and not any(
                start <= m.start() < stop for start, stop in store_impls
            ):
                continue
            ret = re.match(r"\s*->\s*Result\s*<", text[end + 1 :])
            if ret:
                start = end + 1 + ret.end() - 1
                finish = closing(text, start, "<", ">")
                STORE_RETURNS[m[1]] = (split(text[start + 1 : finish])[0], path)
    for crate in ("factory-core", "factory-protocol", "factoryd"):
        for path in sorted((ROOT / "crates" / crate / "src").rglob("*.rs")):
            if crate == "factoryd" and ("store" in path.parts or "database" in path.parts):
                continue
            text = clean(path.read_text(encoding="utf-8"))
            SOURCES[path] = text
            for alias in re.finditer(r"pub type (\w+)\s*=\s*([^;]+);", text):
                ALIASES[module(path) + alias[1]] = (alias[2], path)
            for m in re.finditer(
                r"((?:#\[[^]]*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?(struct|enum)\s+(\w+)\s*([({])",
                text,
            ):
                attrs, kind, name, opening = m.groups()
                if name == "macro_rules":
                    continue
                start = m.end() - 1
                end = closing(text, start, opening, "}" if opening == "{" else ")")
                key = module(path) + name
                DEFS[key] = (kind, attrs, text[start + 1 : end], opening, path)
    for name in re.findall(
        r"id!\((\w+)\)", (ROOT / "crates/factory-core/src/lib.rs").read_text(encoding="utf-8")
    ):
        SCHEMAS["core." + name] = {"type": "string", "format": "uuid"}
    SCHEMAS["core.Revision"] = {"type": "integer", "minimum": 0}
    # TicketState is generated at build time, not independently declared in
    # Rust source. The HTTP schema must consume the very same state contract.
    states = [
        line.split("\t")
        for line in (ROOT / "shared/intent-states.tsv").read_text(encoding="utf-8").splitlines()
        if line and not line.startswith("#")
    ]
    SCHEMAS["core.TicketState"] = {
        "type": "string",
        "description": "Canonical Intent business state. routing_note is explanatory only.",
        "enum": [row[0] for row in states],
        "x-intent-state-contract": [
            {
                "code": row[0],
                "overview": row[3],
                "labels": {"de": row[4], "en": row[5]},
                "actions": row[6].split(","),
            }
            for row in states
        ],
    }


@lru_cache(maxsize=128)
def wire_module(path):
    text = path.read_text(encoding="utf-8")
    alias = re.search(r"\b(\w+)\s+as\s+wire\b", text)
    if not alias and path in INCLUDED_BY:
        return wire_module(INCLUDED_BY[path])
    if not alias and re.search(r"\buse\s+super::(?:\*|wire|\{[^}]*\bwire\b[^}]*\})\s*;", text):
        directory = path.parent.parent if path.name == "mod.rs" else path.parent
        for parent in (directory.with_suffix(".rs"), directory / "mod.rs", directory / "lib.rs"):
            if parent != path and parent.is_file():
                return wire_module(parent)
    name = alias[1] if alias else "project_sync"
    if name == "self":
        parent = re.search(r"factory_protocol::(\w+)::\{\s*self\s+as\s+wire\b", text)
        name = parent[1] if parent else "project_sync"
    return name


def resolve(name, path):
    if name.startswith(("self::", "super::")):
        scope = module(path).rstrip(".").split(".")
        # lib.rs/mod.rs represent the containing module, not a child module.
        if path.stem == "mod":
            scope.pop()
        while name.startswith("super::"):
            scope.pop()
            name = name[7:]
        name = name.removeprefix("self::")
        name = ".".join(scope) + "." + name.replace("::", ".")
    if name.startswith("crate::"):
        prefix = (
            "core."
            if "factory-core" in str(path)
            else "protocol."
            if "factory-protocol" in str(path)
            else "http."
        )
        name = prefix + name[7:].replace("::", ".")
    name = name.replace("factory_core::", "core.").replace("factory_protocol::", "protocol.")
    # `wire` is a local Rust alias, not a global alias for project_sync.
    # Project Engineer validation has its own protocol and must retain it.
    if "wire::" in name:
        name = name.replace("wire::", f"protocol.{wire_module(path)}.")
    name = name.replace("::", ".")
    if name in DEFS or name in SCHEMAS or name in ALIASES:
        return name
    local = module(path) + name
    if local in DEFS or local in SCHEMAS or local in ALIASES:
        return local
    # crate::Type can refer to a public re-export from a child module. Keep
    # qualified child-module paths strict so a misspelled module cannot match.
    if name.count(".") == 1 and name.split(".")[0] in ("protocol", "core", "http"):
        root, short = name.split(".")
        exported = [
            key
            for key in (*DEFS, *SCHEMAS, *ALIASES)
            if key.startswith(root + ".") and key.endswith("." + short)
        ]
        exported = list(dict.fromkeys(exported))
        if len(exported) == 1:
            return exported[0]
    # Common public re-exports from the protocol/core crate.
    candidates = [k for k in (*DEFS, *SCHEMAS, *ALIASES) if k.endswith("." + name)]
    candidates = list(dict.fromkeys(candidates))
    for prefix in ("protocol.", "core."):
        preferred = [k for k in candidates if k.startswith(prefix)]
        if len(preferred) == 1:
            return preferred[0]
    if len(candidates) == 1:
        return candidates[0]
    return None


def schema(typ, path):
    typ = typ.strip()
    if typ.startswith("Option<"):
        return {"anyOf": [schema(typ[7:-1], path), {"type": "null"}]}
    if typ.startswith(("Vec<", "BTreeSet<", "HashSet<")):
        return {"type": "array", "items": schema(typ[typ.index("<") + 1 : -1], path)}
    if re.match(r"(?:\w+::)*(BTreeMap|HashMap)<", typ):
        args = split(typ[typ.index("<") + 1 : -1])
        return {"type": "object", "additionalProperties": schema(args[-1], path)}
    if typ.startswith("["):
        return {"type": "array", "items": schema(typ[1:].split(";")[0], path)}
    if typ.startswith("("):
        if typ == "()":
            return {"type": "null"}
        items = [schema(t, path) for t in split(typ[1:-1])]
        return {
            "type": "array",
            "prefixItems": items,
            "minItems": len(items),
            "maxItems": len(items),
        }
    if typ in ("String", "str", "PathBuf", "IpAddr", "std::net::IpAddr", "SocketAddr", "Uuid"):
        return {"type": "string"}
    if typ in ("Value", "serde_json::Value"):
        return {}
    if typ == "bool":
        return {"type": "boolean"}
    if re.fullmatch(r"[ui](8|16|32|64|128|size)", typ):
        return {"type": "integer", **({"minimum": 0} if typ.startswith("u") else {})}
    if typ in ("f32", "f64"):
        return {"type": "number"}
    key = resolve(typ, path)
    if key:
        build_schema(key)
        return {"$ref": "#/components/schemas/" + key}
    raise ValueError(f"Unknown wire type {typ!r} in {path}; add an explicit schema mapping")


def fields(body, attrs, path):
    props, required, flattened = {}, [], []
    for field in split(body):
        m = re.search(
            r"(?:pub(?:\([^)]*\))?\s+)?(\w+)\s*:\s*(.+)$", re.sub(r"#\[[^]]*\]", "", field), re.S
        )
        if not m:
            raise ValueError(f"Unsupported field in {path}: {field}")
        name, typ = m.groups()
        rename = re.search(r'\brename\s*=\s*"([^"]+)"', field)
        if rename:
            name = rename[1]
        value = schema(typ, path)
        if re.search(r"\bserde\s*\(\s*flatten\b", field):
            flattened.append(value)
            continue
        props[name] = value
        if not typ.startswith("Option<") and "default" not in field and "default" not in attrs:
            required.append(name)
    result = {"type": "object", "properties": props}
    if required:
        result["required"] = required
    if "deny_unknown_fields" in attrs:
        result["additionalProperties"] = False
    if flattened:
        result = {"allOf": [result, *flattened]}
    return result


def build_schema(key):
    if key in SCHEMAS:
        return
    SCHEMAS[key] = {}  # recursive types
    if key in ALIASES:
        typ, path = ALIASES[key]
        SCHEMAS[key] = schema(typ, path)
        return
    kind, attrs, body, opening, path = DEFS[key]
    if kind == "struct":
        result = (
            schema(re.sub(r"^pub\s+", "", body), path)
            if opening == "("
            else fields(body, attrs, path)
        )
    else:
        variants = []
        tag = re.search(r'\btag\s*=\s*"([^"]+)"', attrs)
        content = re.search(r'\bcontent\s*=\s*"([^"]+)"', attrs)
        for variant in split(body):
            bare = re.sub(r"#\[[^]]*\]", "", variant).strip()
            m = re.match(r"(\w+)\s*(.*)", bare, re.S)
            name, payload = m.groups()
            rename = re.search(r'\brename\s*=\s*"([^"]+)"', variant)
            if rename:
                name = rename[1]
            elif re.search(r'\brename_all\s*=\s*"snake_case"', attrs):
                name = re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()
            if payload.startswith("{"):
                value = fields(payload[1:-1], "", path)
            elif payload.startswith("("):
                value = schema(payload[1:-1], path)
            else:
                value = None
            if "untagged" in attrs:
                variants.append(value or {"type": "null"})
            elif tag:
                obj = {
                    "type": "object",
                    "properties": {tag[1]: {"const": name}},
                    "required": [tag[1]],
                }
                if value:
                    if content:
                        obj["properties"][content[1]] = value
                        obj["required"].append(content[1])
                    else:
                        obj["properties"].update(value.get("properties", {}))
                        obj["required"].extend(value.get("required", []))
                variants.append(obj)
            elif value:
                variants.append(
                    {
                        "type": "object",
                        "properties": {name: value},
                        "required": [name],
                        "additionalProperties": False,
                    }
                )
            else:
                variants.append({"type": "string", "const": name})
        result = {"oneOf": variants}
        if all(v.get("type") == "string" for v in variants):
            result = {"type": "string", "enum": [v["const"] for v in variants]}
    result["x-rust-source"] = path.relative_to(ROOT).as_posix()
    SCHEMAS[key] = result
