#!/usr/bin/env python3
"""Generate native envelope and schema-independent relational tool payloads.

Contract: OpenCode V2 Session.Message.Info / Tool.Content (2026-12-05),
plus explicitly named legacy Factory transport fields.
Tool payloads are normalized typed value rows, independent of tool schemas.
Historical typed columns remain readable; new tool data is stored only once.
"""
from pathlib import Path
import argparse
import re

ROOT = Path(__file__).resolve().parents[1]
T, N, B = "Text", "Number", "Bool"
def obj(**kw): return kw
def texts(*names): return {n:T for n in names}
def nums(*names): return {n:N for n in names}
def arr(item): return [item]
def mixed(fields): return ("ObjectText", fields)
def object_number(fields): return ("ObjectNumber", fields)
time = nums("created","completed","firstToken","streamed","ran")
model = texts("id","providerID","variant")
error = dict(texts("type","message"), **nums("status","retryAfterMs"), response=texts("body"))
mention = dict(nums("start","end"),text=T)
file = dict(texts("type","uri","mime","name","data","description","url","filename","status","sha256","mimeType","mediaType"),
            source=texts("type","uri"), mention=mention)
# Closed provider-native attributes confirmed by the read-only rs9tm schema-72
# archive census: itemId 53681, responseId/serviceTier 28740 each, phase 13466,
# reasoningEncryptedContent 11337; every observed value_kind was text.
# No values (especially encrypted reasoning) are needed to define this adapter.
native = texts("itemId","responseId","serviceTier","phase","reasoningEncryptedContent")
metadata = {"instruction":{"paths":arr(T)}, "factory_command":T,
            "factory_images":T,"factory_files":T,
            **texts("jobID","keepID","notice","shellID","signal","source","state"),
            **nums("exit"), "timeout":B,"truncated":B,"instructionSources":arr(T)}
tool_input = dict(texts("command","workdir","description","filePath","path","pattern","include",
    "query","url","format","content","oldString","newString","patchText","patch","code",
    "language","prompt","subagent_type","session_id","task_id","skill","name","topic",
    "recipient_name","model","start","end","aspect","resolution","id","title","glob","mode","historyId","x"),
    **nums("offset","limit","timeout","duration","max","timeoutSeconds"), replaceAll=B, recursive=B,
    params=texts("background","aspectRatio","prompt"),
    caseSensitive=B, ignoreCase=B, literal=B, hidden=B, background=B, sound=B, enqueue=B,
    paths=arr(T), images=arr(T), references=arr(T),
    questions=arr(dict(texts("header","question"), multiple=B,custom=B,
        options=arr(texts("label","description")))),
    todos=arr(texts("id","content","status","priority")))
# Closed fields additionally evidenced by the complete rs9tm schema-72 census:
# 60,166 messages / 2,018,233 nodes; no scalar payloads were retrieved.
# Nested execute input is deliberately finite (method/query/url/limit/namespace), never
# an arbitrary input map; new shapes must fail the adapter before persistence.
tool_metadata = dict(texts("title","output","description","preview","sessionID","taskId","formID",
    "filepath","filePath","directory","diff","contentType","name","outputPath","shellID","status","provider"),
    **nums("exit","exitCode","count","matches","total","duration","truncatedLines","pid"),
    truncated=B, error=B, answers=arr(arr(T)),
    toolCalls=arr(dict(texts("tool","status"),
        input=dict(texts("method","query","url","namespace"),**nums("limit")))),
    files=arr(dict(texts("file","path","patch","type","movePath","status"),**nums("additions","deletions"))))
result = texts("type","text","uri","mime","name","data","status","sha256")
state = dict(status=T,input=mixed(tool_input),content=arr(result),metadata=tool_metadata,
             error=error,data=T,output=T,title=T)
tool_header_fields=("type","id","name","tool","executed","native","time")
part = dict(texts("type","id","name","text","tool","output","uri","mime","data","status","sha256"), executed=B,
            native=native,time=time,state=state,input=mixed(tool_input),
            tool_payload=arr(dict(kind=T,parent=N,key=T,text=T,boolean=B,number=N)))
root = dict(texts("id","sessionID","type","role","agent","text","description","title","note",
    "projectID","subpath","finish","rawFinish","status","reason","summary","outcome",
    "shellID","command","skill","name","providerState"),
    time=time, metadata=metadata, model=model, content=arr(part), parts=arr(part),
    files=arr(file),agents=arr(dict(name=T,mention=mention)),
    skills=arr(dict(texts("id","name","text"),mention=mention)),
    snapshot=dict(texts("start","end"),files=arr(T)), native=native,
    cost="NumberText",tokens=object_number(dict(nums("input","output","reasoning"),cache=nums("read","write"))),
    error=error,retry=dict(nums("attempt","at"),error=error),
    location=texts("directory"),
    previous=mixed(dict(model,location=texts("directory"),projectID=T,subpath=T)),
    exit="NumberText",output=dict(output=T,**nums("cursor","size"),truncated=B))
root["__yoloforge_files_v1"]=arr(texts("uri","name","mime","status","sha256","data"))
root["__yoloforge_deleted_inputs_v1"]=arr(dict(texts("name","mime","status","sha256"),bytes=N))
root["images"]=arr(file)
root["publication"]=dict(outcome=T,unix_ms=N)

tables=[]
def snake(s): return re.sub(r"([a-z0-9])([A-Z])",r"\1_\2",s).lower()
def build(name,parent,path,positions,shape):
    idx=len(tables); columns=[]
    tables.append((name,parent,path,positions,columns))
    def walk(v,p):
        cname="_".join(snake(x) for x in p) or "item"
        # PostgreSQL identifiers are limited to 63 bytes.
        assert len(cname)+10<=63,cname
        if isinstance(v,list):
            columns.append((p,cname,"Array"))
            child_name=name+"_"+"_".join(snake(x) for x in p)
            assert len(child_name)<=63,child_name
            build(child_name,idx,p,positions+[f"position_{len(positions)}"],v[0])
        elif isinstance(v,dict) or isinstance(v,tuple):
            kind=v[0] if isinstance(v,tuple) else "Object"
            columns.append((p,cname,kind))
            for key,child in (v[1] if isinstance(v,tuple) else v).items(): walk(child,p+[key])
        else: columns.append((p,cname,v))
    if isinstance(shape,dict):
        for key,v in shape.items():
            # The root message ID is the archive header's identity, not a copy.
            if parent is None and key=="id":continue
            walk(v,[key])
    else:walk(shape,[])
    return idx
build("archive_native",None,[],[],root)
def q(values):return "&["+",".join('"'+x+'"' for x in values)+"]"
def cells(name,kind):
    columns=[(name+"_state","smallint NOT NULL DEFAULT 0 CHECK ("+name+"_state BETWEEN 0 AND 3)")]
    if kind in ["Text","ObjectText","NumberText"]:columns.append((name+"_utf8","bytea"))
    if kind=="Bool":columns.append((name+"_value","boolean"))
    if kind in ["Number","NumberText","ObjectNumber"]:
        columns.extend([(name+"_signed","bigint"),
            (name+"_unsigned",f"numeric(20,0) CHECK({name}_unsigned BETWEEN 0 AND 18446744073709551615)"),
            (name+"_real",f"double precision CHECK({name}_real NOT IN ('Infinity'::double precision,'-Infinity'::double precision,'NaN'::double precision))"),
            (name+"_negative_zero",f"boolean CHECK({name}_negative_zero IS NULL OR ({name}_negative_zero IS TRUE AND {name}_real IS NOT NULL AND {name}_real=0))")])
    return columns
rust=['// Generated by scripts/generate-native-archive.py.',
      'use super::{ArchiveColumn as C,ArchiveKind as K,ArchiveTable as T};',
      'pub const NUMBER_SLOTS: &[&str] = &["signed","unsigned","real","negative_zero"];',
      'pub const TOOL_HEADER_FIELDS: &[&str] = '+q(tool_header_fields)+';',
      'pub const TABLES: &[T] = &[']
sql=['-- Native archive v1: fixed envelope and open relational tool payloads. UTF-8 scalars preserve NUL.',
     '-- Schema/data removal belongs to the transactional Rust migration after verification.']
for i,(name,parent,path,positions,columns) in enumerate(tables):
    rust.append(f'T {{name:"{name}",parent:{"None" if parent is None else f"Some({parent})"},path:{q(path)},positions:{q(positions)},columns:&[')
    ddl=["sequence bigint NOT NULL"]
    ddl.extend(p+" bigint NOT NULL CHECK("+p+">=0)" for p in positions)
    if parent is None:
        ddl.append("adapter_version smallint NOT NULL DEFAULT 1 CHECK(adapter_version=1)")
        ddl.append("native_id_present boolean NOT NULL")
    for p,c,k in columns:
        rust.append(f'C {{path:{q(p)},name:"{c}",kind:K::{k}}},')
        ddl.extend(n+" "+ty for n,ty in cells(c,k))
        value_cols=[n for n,_ in cells(c,k) if not n.endswith("_negative_zero")][1:]
        # Presence/null/empty are distinct. At most one typed scalar can be set.
        if value_cols:
            count="num_nonnulls("+",".join(value_cols)+")"
            ddl.append(f"CHECK(({c}_state IN (0,1) AND {count}=0) OR ({c}_state=2 AND {count}={'0' if k in ['ObjectText','ObjectNumber'] else '1'})"+
                       (f" OR ({c}_state=3 AND {count}=1)" if k in ["ObjectText","ObjectNumber"] else "")+")")
        else:ddl.append(f"CHECK({c}_state<=2)")
    for path,choices in [
        (["type"], ["agent-switched","model-switched","location-switched","user","synthetic",
          "system","skill","shell","assistant","compaction","idle","factory_publication"] if parent is None
          else (["text","reasoning","tool","file"] if name in ["archive_native_content","archive_native_parts"]
                else (["text","file"] if path==["state","content"] else []))),
        (["state","status"],["streaming","running","completed","error"]),
    ]:
        column=next((c for p,c,k in columns if p==path),None)
        if column and choices:
            values=",".join(f"convert_to('{v}','UTF8')" for v in choices)
            ddl.append(f"CHECK({column}_state<>2 OR {column}_utf8 IN ({values}))")
    keys=["sequence"]+positions
    if name.endswith("_tool_payload"):
        kinds={kind:f"convert_to('{kind}','UTF8')" for kind in ("null","string","number","boolean","array","object")}
        ddl.append("CHECK(kind_state=2 AND kind_utf8 IN ("+",".join(kinds.values())+"))")
        ddl.append(f"CHECK(parent_state=0 OR (parent_state=2 AND parent_signed IS NOT NULL AND parent_signed>=0 AND parent_signed<{positions[-1]}))")
        ddl.append("CHECK(key_state IN (0,2) AND (parent_state<>0 OR key_state=2))")
        variants=[]
        for kind in kinds:
            active={"string":"text","number":"number","boolean":"boolean"}.get(kind)
            variants.append("(kind_utf8="+kinds[kind]+" AND "+" AND ".join(
                f"{field}_state={'2' if field==active else '0'}" for field in ("text","number","boolean"))+")")
        ddl.append("CHECK("+" OR ".join(variants)+")")
        owner=["sequence"]+positions[:-1]
        ddl.append(f"FOREIGN KEY({','.join(owner+['parent_signed'])}) REFERENCES {name}({','.join(keys)}) DEFERRABLE INITIALLY DEFERRED")
    ddl.append("PRIMARY KEY("+",".join(keys)+")")
    pk=["sequence"]+(tables[parent][3] if parent is not None else [])
    ddl.append(f'FOREIGN KEY({",".join(pk)}) REFERENCES {tables[parent][0] if parent is not None else "archive_messages"}({",".join(pk)}) ON DELETE CASCADE')
    sql.append("CREATE TABLE IF NOT EXISTS "+name+" (\n    "+",\n    ".join(ddl)+"\n);")
    rust.append("]},")
rust.append("];")
def runner_ddl():
    """Same fixed contract, with SQLite's exact unsigned-decimal scalar slot."""
    out=["-- Generated by scripts/generate-native-archive.py; shared fixed native contract.",
         "-- Scalar BLOBs contain only original UTF-8 strings, never serialized records."]
    def quoted(name):return '"'+name+'"'
    for name,parent,path,positions,columns in tables:
        ddl=["command_id TEXT NOT NULL","message_ordinal INTEGER NOT NULL CHECK(message_ordinal>=0)"]
        checks=[]
        if parent is None:
            ddl.extend(["native_id_present INTEGER NOT NULL CHECK(native_id_present IN (0,1))",
                "message_id TEXT","adapter_version INTEGER NOT NULL DEFAULT 1 CHECK(adapter_version=1)"])
            checks.append("CHECK((native_id_present=0 AND message_id IS NULL) OR (native_id_present=1 AND message_id IS NOT NULL))")
        ddl.extend(f'"{p}" INTEGER NOT NULL CHECK("{p}">=0)' for p in positions)
        for _,c,k in columns:
            state=quoted(c+"_state")
            ddl.append(f"{state} INTEGER NOT NULL DEFAULT 0")
            slots=[]
            if k in ["Text","ObjectText","NumberText"]:slots.append(("utf8","BLOB"))
            if k=="Bool":slots.append(("value","INTEGER"))
            if k in ["Number","NumberText","ObjectNumber"]:
                slots.extend([("signed","INTEGER"),("unsigned","TEXT"),("real","REAL"),("negative_zero","INTEGER")])
                checks.append(f'CHECK("{c}_negative_zero" IS NULL OR ("{c}_negative_zero"=1 AND "{c}_real" IS NOT NULL AND "{c}_real"=0))')
            names=[quoted(c+"_"+suffix) for suffix,_ in slots if suffix!="negative_zero"]
            ddl.extend(f'{quoted(c+"_"+suffix)} {ty}' for suffix,ty in slots)
            if not names:
                checks.append(f"CHECK({state} BETWEEN 0 AND 2)")
                continue
            empty=" AND ".join(n+" IS NULL" for n in names)
            one=" OR ".join("("+ " AND ".join(n+(" IS NOT NULL" if n==active else " IS NULL")
                for n in names)+")" for active in names)
            variants=[f"({state} IN (0,1) AND {empty})"]
            if k in ["ObjectText","ObjectNumber"]:
                variants.extend([f"({state}=2 AND {empty})",f"({state}=3 AND ({one}))"])
            else:variants.append(f"({state}=2 AND ({one}))")
            checks.append("CHECK("+" OR ".join(variants)+")")
            if k=="Bool":
                checks.append(f'CHECK("{c}_value" IS NULL OR "{c}_value" IN (0,1))')
            if k in ["Number","NumberText","ObjectNumber"]:
                u=quoted(c+"_unsigned")
                checks.append(f"CHECK({u} IS NULL OR (length({u}) BETWEEN 1 AND 20 AND {u} NOT GLOB '*[^0-9]*' AND ({u}='0' OR substr({u},1,1)<>'0') AND (length({u})<20 OR {u}<='18446744073709551615')))")
        ddl.extend(checks)
        if name.endswith("_tool_payload"):
            kinds={kind:"X'"+kind.encode().hex()+"'" for kind in ("null","string","number","boolean","array","object")}
            ddl.append("CHECK(kind_state=2 AND kind_utf8 IN ("+",".join(kinds.values())+"))")
            ddl.append(f"CHECK(parent_state=0 OR (parent_state=2 AND parent_signed IS NOT NULL AND parent_signed>=0 AND parent_signed<{positions[-1]}))")
            ddl.append("CHECK(key_state IN (0,2) AND (parent_state<>0 OR key_state=2))")
            variants=[]
            for kind in kinds:
                active={"string":"text","number":"number","boolean":"boolean"}.get(kind)
                variants.append("(kind_utf8="+kinds[kind]+" AND "+" AND ".join(
                    f"{field}_state={'2' if field==active else '0'}" for field in ("text","number","boolean"))+")")
            ddl.append("CHECK("+" OR ".join(variants)+")")
            owner=["command_id","message_ordinal"]+positions[:-1]
            ddl.append(f"FOREIGN KEY({','.join(owner+['parent_signed'])}) REFERENCES {name}({','.join(owner+[positions[-1]])}) DEFERRABLE INITIALLY DEFERRED")
        keys=["command_id","message_ordinal"]+[quoted(p) for p in positions]
        ddl.append("PRIMARY KEY("+",".join(keys)+")")
        if parent is None:
            ddl.append("FOREIGN KEY(command_id) REFERENCES archive_outbox(command_id) ON DELETE CASCADE")
        else:
            parent_keys=["command_id","message_ordinal"]+[quoted(p) for p in tables[parent][3]]
            key=",".join(parent_keys)
            ddl.append(f"FOREIGN KEY({key}) REFERENCES {tables[parent][0]}({key}) ON DELETE CASCADE")
        out.append(f"CREATE TABLE {name} (\n    "+",\n    ".join(ddl)+"\n);")
    return "\n".join(out)+"\n"

outputs={
    ROOT/"crates/factory-core/src/native_archive/schema.rs":"\n".join(rust)+"\n",
    ROOT/"crates/factoryd/postgres/077_native_archive.sql":"\n".join(sql)+"\n",
    ROOT/"crates/factory-runner/src/journal/archive_native.sql":runner_ddl(),
}
# Additive upgrade for already installed archives. Reuse the generated scalar
# constraints so upgraded and freshly created databases have the same contract.
def shell_max_upgrade(ddl, sqlite=False, prefixes=("state_input_max","input_max"),
                      description="lossless shell max extension"):
    out=[f"-- Generated by scripts/generate-native-archive.py; {description}."]
    for table, body in re.findall(r"CREATE TABLE(?: IF NOT EXISTS)? (\w+) \(\n(.*?)\n\);",ddl,re.S):
        definitions=[line.strip().removesuffix(",") for line in body.splitlines()]
        for prefix in prefixes:
            columns=[line for line in definitions if line.startswith(('"'+prefix+'_') if sqlite else prefix+'_')]
            if not columns:continue
            checks=[line for line in definitions if line.startswith("CHECK(")
                    and re.search(r'(?<![a-z_])'+prefix+'_',line)]
            for index,column in enumerate(columns):
                if sqlite:
                    suffix=(" "+" ".join(checks)) if index==len(columns)-1 else ""
                    out.append(f"ALTER TABLE {table} ADD COLUMN {column}{suffix};")
                else:
                    out.append(f"ALTER TABLE {table} ADD COLUMN IF NOT EXISTS {column};")
            if not sqlite:
                out.extend(f"ALTER TABLE {table} ADD {check};" for check in checks)
    return "\n".join(out)+"\n"
outputs[ROOT/"crates/factoryd/postgres/093_archive_shell_max.sql"]=shell_max_upgrade("\n".join(sql))
outputs[ROOT/"crates/factory-runner/src/journal/archive_shell_max.sql"]=shell_max_upgrade(runner_ddl(),sqlite=True)
outputs[ROOT/"crates/factoryd/postgres/098_archive_tool_namespace.sql"]=shell_max_upgrade(
    "\n".join(sql),prefixes=("input_namespace",),description="lossless nested tool namespace extension")
outputs[ROOT/"crates/factory-runner/src/journal/archive_tool_namespace.sql"]=shell_max_upgrade(
    runner_ddl(),sqlite=True,prefixes=("input_namespace",),description="lossless nested tool namespace extension")
outputs[ROOT/"crates/factoryd/postgres/099_archive_search_provider.sql"]=shell_max_upgrade(
    "\n".join(sql),prefixes=("state_metadata_provider",),description="lossless search provider metadata extension")
outputs[ROOT/"crates/factory-runner/src/journal/archive_search_provider.sql"]=shell_max_upgrade(
    runner_ddl(),sqlite=True,prefixes=("state_metadata_provider",),description="lossless search provider metadata extension")
outputs[ROOT/"crates/factoryd/postgres/102_archive_grep_ignore_case.sql"]=shell_max_upgrade(
    "\n".join(sql),prefixes=("state_input_ignore_case","input_ignore_case"),description="lossless grep ignoreCase extension")
outputs[ROOT/"crates/factory-runner/src/journal/archive_grep_ignore_case.sql"]=shell_max_upgrade(
    runner_ddl(),sqlite=True,prefixes=("state_input_ignore_case","input_ignore_case"),description="lossless grep ignoreCase extension")
openart_prefixes=tuple(prefix+field for prefix in ("state_input_","input_")
                      for field in ("mode","history_id","timeout_seconds","params"))
outputs[ROOT/"crates/factoryd/postgres/103_archive_openart.sql"]=shell_max_upgrade(
    "\n".join(sql),prefixes=openart_prefixes,description="lossless OpenArt input extension")
outputs[ROOT/"crates/factory-runner/src/journal/archive_openart.sql"]=shell_max_upgrade(
    runner_ddl(),sqlite=True,prefixes=openart_prefixes,description="lossless OpenArt input extension")
outputs[ROOT/"crates/factoryd/postgres/104_archive_execute_x.sql"]=shell_max_upgrade(
    "\n".join(sql),prefixes=("state_input_x","input_x","state_metadata_error"),
    description="lossless recorded execute x argument and error metadata")
outputs[ROOT/"crates/factory-runner/src/journal/archive_execute_x.sql"]=shell_max_upgrade(
    runner_ddl(),sqlite=True,prefixes=("state_input_x","input_x","state_metadata_error"),
    description="lossless recorded execute x argument and error metadata")
def tool_payload_upgrade(ddl,sqlite=False):
    out=[shell_max_upgrade(ddl,sqlite=sqlite,prefixes=("tool_payload",),
        description="schema-independent relational tool payloads")]
    for statement in re.findall(r"CREATE TABLE(?: IF NOT EXISTS)? archive_native_(?:content|parts)_tool_payload \(\n.*?\n\);",ddl,re.S):
        out.append(statement)
    return "\n".join(out)+"\n"
outputs[ROOT/"crates/factoryd/postgres/105_archive_tool_payload.sql"]=tool_payload_upgrade("\n".join(sql))
outputs[ROOT/"crates/factory-runner/src/journal/archive_tool_payload.sql"]=tool_payload_upgrade(runner_ddl(),sqlite=True)
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("--check",action="store_true",help="Read-only: fail if any shared Rust/Factory SQL/Runner SQL output is stale")
args=parser.parse_args()
stale=[]
for path,content in outputs.items():
    if args.check:
        if not path.exists() or path.read_text()!=content:stale.append(str(path.relative_to(ROOT)))
    else:
        path.parent.mkdir(parents=True,exist_ok=True)
        path.write_text(content)
if stale:
    raise SystemExit("Stale native archive outputs; run scripts/generate-native-archive.py:\n"+"\n".join(stale))
