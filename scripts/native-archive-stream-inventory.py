#!/usr/bin/env python3
"""Run on the legacy DB host; read-only, bounded-message structural inventory.

Streams node identities/keys/types, never leaf values. A separate query supplies
only tool names. No files or database objects are created on the host.
"""

import collections
import re
import subprocess


def query(sql):
    command = [
        "docker",
        "exec",
        "-i",
        "yoloforge-postgres-1",
        "sh",
        "-c",
        'PGOPTIONS="-c default_transaction_read_only=on -c statement_timeout=300000" '
        'psql -X -q -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB"',
    ]
    process = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    process.stdin.write("COPY (" + sql + ") TO STDOUT WITH (FORMAT text);\n")
    process.stdin.close()
    return process


def rows(process):
    for line in process.stdout:
        yield line.rstrip("\n").split("\t")
    if process.wait():
        raise RuntimeError("Read-only inventory query failed")


tools_process = query("""
SELECT t.sequence,t.parent_id,encode(n.text_utf8,'hex')
FROM archive_message_nodes t JOIN archive_message_nodes n
 ON n.sequence=t.sequence AND n.parent_id=t.parent_id
 AND n.key_utf8 IN (convert_to('name','UTF8'),convert_to('tool','UTF8'))
 AND n.value_kind='text'
WHERE t.key_utf8=convert_to('type','UTF8')
 AND t.text_utf8=convert_to('tool','UTF8')
ORDER BY t.sequence,t.parent_id,
 CASE WHEN n.key_utf8=convert_to('name','UTF8') THEN 0 ELSE 1 END
""")
tools = iter(rows(tools_process))
next_tool = next(tools, None)
nodes_process = query("""
SELECT sequence,node_id,parent_id,encode(key_utf8,'hex'),array_index,value_kind
FROM archive_message_nodes ORDER BY sequence,node_id
""")
counts = collections.Counter()
nodes = {}
sequence = None
messages = 0
node_count = 0
max_nodes = 0


def aggregate(seq, message):
    global next_tool, messages, node_count, max_nodes
    names = {}
    while next_tool is not None and int(next_tool[0]) <= seq:
        if int(next_tool[0]) == seq:
            names.setdefault(int(next_tool[1]), bytes.fromhex(next_tool[2]).decode("utf-8"))
        next_tool = next(tools, None)
    resolved = {}

    def resolve(node_id):
        chain = []
        current = node_id
        while current not in resolved:
            parent, key, index, kind = message[current]
            chain.append(current)
            if parent is None:
                resolved[current] = ("", names.get(current, "-"))
                break
            current = parent
        for current in reversed(chain):
            if current in resolved:
                continue
            parent, key, index, kind = message[current]
            path, tool = resolved[parent]
            segment = (
                "[]"
                if index is not None
                else (key if re.fullmatch(r"[A-Za-z_][A-Za-z_0-9]*", key) else "<map-key>")
            )
            resolved[current] = (path + ("." if path else "") + segment, names.get(current, tool))
        return resolved[node_id]

    for node_id, (_, _, _, kind) in message.items():
        path, tool = resolve(node_id)
        counts[path, tool, kind] += 1
    messages += 1
    node_count += len(message)
    max_nodes = max(max_nodes, len(message))


for seq, node_id, parent, key, index, kind in rows(nodes_process):
    seq = int(seq)
    if sequence is not None and seq != sequence:
        aggregate(sequence, nodes)
        nodes.clear()
    sequence = seq
    nodes[int(node_id)] = (
        None if parent == r"\N" else int(parent),
        "" if key == r"\N" else bytes.fromhex(key).decode("utf-8"),
        None if index == r"\N" else int(index),
        kind,
    )
if sequence is not None:
    aggregate(sequence, nodes)
for _ in tools:
    pass
print("field_path|tool_name|value_kind|occurrences")
for (path, tool, kind), count in sorted(counts.items()):
    print(f"{path}|{tool}|{kind}|{count}")
print(f"# messages={messages} nodes={node_count} max_message_nodes={max_nodes}")
