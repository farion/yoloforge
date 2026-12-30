#!/usr/bin/env python3
"""Generate closed historical domain relations, never a generic value tree.

The input is the checked-in Rust wire contract plus the explicitly enumerated
journal evidence contracts below. Each historical field has its own typed SQL
column; each ordered collection has a dedicated, foreign-keyed relation.
Run after changing a wire contract and review the generated additive migration.
Frozen schema-166 historical declarations remain immutable generator inputs,
not executable startup migrations or regenerated output.
"""
import re
import hashlib
import argparse
from pathlib import Path
from event_replay_rust import schema_files
from event_replay_evolution import merge_contract, migration_files

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--check", action="store_true", help="fail if checked-in generated mappings differ")
parser.add_argument("--event-inventory", type=Path,
                    help="also check a read-only psql kind|count inventory for unsupported event kinds")
args = parser.parse_args()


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
                return s[start + 1:i], i
    raise ValueError(s[start:start + 80])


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
        result[("@flatten:" + name) if "flatten" in attrs else (renamed[1] if renamed else name)] = ty.strip()
    return result


types = {}
sources = list((ROOT / "crates/factory-core/src").glob("*.rs"))
sources += list((ROOT / "crates/factory-protocol/src").glob("*.rs"))
sources += [ROOT / f"crates/factoryd/src/store/{name}.rs" for name in
            ["routing", "memory", "question_orchestrator", "workspace_recovery", "chat_admin"]]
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
            types[name] = ("alias", body.replace("pub ", "").strip()) if opening == "(" else ("object", fields(body))
        else:
            prefix = s[max(s.rfind("}", 0, m.start()), s.rfind(";", 0, m.start())) + 1:m.start()]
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
            types[name] = ("mixed" if scalar else "object", union) if union else ("alias", "String")


def obj(domain_name, **f):
    types[domain_name] = ("object", f)


# TicketState is generated by factory-core's build script, not a source enum.
types["TicketState"] = ("alias", "String")
# Adjacent-tagged union: unit waits have only kind; Retry also has detail.
obj("DirectQueueWait", kind="String", detail="String")
# Only snapshot reads join direct_result_intents. Direct events and receipts
# carry no copies of the live ticket titles or answer associations.
types["Direct"][1].pop("follow_ups")

# Native transport unions are closed here too; no Value can escape to SQL.
obj("HistoryHarness", instructions="Vec<String>", mcp="HistoryHarnessMcp")
obj("HistoryHarnessMcp", servers="HistoryEmpty")
obj("HistoryEmpty")
obj("HistoryAnswer", decision="String")  # Replaced by a named typed answer relation below.
types["HistoryAnswer"] = ("map", "HistoryAnswerValue")
types["HistoryAnswerValue"] = ("answer", None)
obj("HistoryQuestionPayload", id="String", sessionID="String", title="String",
    description="String", fields="Vec<HistoryQuestionField>", questions="Vec<HistoryLegacyQuestion>",
    state="HistoryQuestionState", metadata="HistoryQuestionMetadata", action="String",
    resources="Vec<String>", save="Vec<String>", source="HistoryQuestionSource",
    message="String", ticket_id="String", source_command_id="String", stage="String")
obj("HistoryQuestionState", status="String", message="String", answer="HistoryAnswer")
obj("HistoryQuestionMetadata", factory_handoff="HistoryHandoff", direct_intent="HistoryDirectIntent",
    kind="String", tool="HistoryQuestionTool")
obj("HistoryQuestionTool", id="String", messageID="String")
obj("HistoryHandoff", intent_id="String")
obj("HistoryDirectIntent", title="String", prompt="String", enqueue="bool")
obj("HistoryQuestionSource", type="String", id="String", messageID="String")
obj("HistoryQuestionField", key="String", type="String", title="String", description="String",
    required="bool", hidden="bool", when="Vec<HistoryCondition>", format="String",
    minLength="u64", maxLength="u64", pattern="String", placeholder="String",
    default="HistoryAnswerValue", options="Vec<HistoryOption>", custom="bool",
    minimum="HistoryNumber", maximum="HistoryNumber", minItems="u64", maxItems="u64", url="String")
obj("HistoryCondition", key="String", op="String", value="HistoryAnswerValue")
obj("HistoryOption", value="String", label="String", description="String")
obj("HistoryLegacyQuestion", header="String", question="String", multiple="bool",
    custom="bool", options="Vec<HistoryLegacyOption>")
obj("HistoryLegacyOption", label="String", description="String")
types["HistoryNumber"] = ("number", None)
types["HistoryReleaseAttribute"] = ("scalar", None)
types["Values"] = ("map", "HistoryReleaseAttribute")
types["ProjectSetup"][1]["harness"] = "HistoryHarness"
types["HistoryIdentifiedQuestionPayload"] = ("object", dict(types["HistoryQuestionPayload"][1],
    id="bool", sessionID="bool"))
types["ExternalQuestion"][1]["payload"] = "HistoryIdentifiedQuestionPayload"
types["Question"][1]["answer"] = "HistoryAnswer"
types["CheckpointSpec"][1]["context"] = "CheckpointContext"
obj("DeletedInputEvidence", name="String", mime="String", status="String", sha256="String", bytes="u64")
for domain_kind, domain_fields in list(types.values()):
    if domain_kind == "object" and ("files" in domain_fields or "images" in domain_fields):
        domain_fields["__yoloforge_deleted_inputs_v1"] = "Vec<DeletedInputEvidence>"

obj("TaskRetryEvidence", ticket="Ticket", previous_command="CommandId", command="CommandId",
    fresh_session="bool")
obj("WorkspaceRequeueEvidence", previous_command="CommandId", prompt="String", reason="String")
# Original producers: 0979f77 routing.rs (including FRESH_SESSION_EVENT).
# Verified against every corresponding rs9tm legacy node shape before rollout.
obj("LegacyWorkspaceContinuation", previous_command="CommandId", previous_session="CommandId")
obj("LegacySessionWorktree", previous="CommandId", root="CommandId", stream_id="StreamId")
obj("PublicationApprovalEvidence", command_id="CommandId", source_command_id="CommandId",
    device_id="DeviceId", request_id="RequestId", retry_of="CommandId")
obj("IntentActionEvidence", action="String", previous_command="CommandId", command_id="CommandId",
    request_id="RequestId", device_id="DeviceId")
obj("ValidationEvidence", source_command_id="CommandId", command_id="CommandId")
obj("LegacyValidationApproval", source_command_id="CommandId", reviewer_id="CommandId", limit="u64")
obj("PublicationRetryEvidence", previous_command="CommandId", command_id="CommandId",
    source_command_id="CommandId", merger="bool", checkout_recovery_source="CommandId")
obj("MergerRecoveryEvidence", previous_command="CommandId", command="CommandId", snapshot_command="CommandId")
obj("PurgeBlockedEvidence", ticket_id="TicketId", blocker="String", solution="String")
obj("PurgeEvidence", ticket_id="TicketId", commands="Vec<CommandId>")
obj("HandoffEvidence", source="CommandId")
obj("SessionReopenedEvidence", root_command_id="CommandId", ticket_id="TicketId", session_id="String")
obj("WorkspaceRecoveryEvidence", failed_command="CommandId", evaluation="WorkspaceRecoveryEvaluation")
obj("FolderRetryEvidence", previous_command="CommandId", replacement_command="CommandId")
obj("SchedulerAssignmentEvidence", ticket="TicketId", stream="StreamId", runner="RunnerId", policy_revision="Revision")
obj("RoutingDecisionEvidence", command_id="CommandId", decision="RoutingDecision")
obj("SchedulerBlockedEvidence", reason="String", missing_model="bool")
obj("RoutingRunEvidence", command_id="CommandId")
obj("StreamHandoffEvidence", request="HandoffStream", stream="Workstream")
obj("TaskReallocatedEvidence", ticket="Ticket", source_command="CommandId", source_stream="StreamId", reason="String")
obj("AccessBoundEvidence", access_id="String")
obj("DiscussionEvidence", previous_root="CommandId", previous_command="CommandId",
    turns="Vec<DiscussionTurn>", followup="PromptSession")
obj("DiscussionTurn", user="String", assistant="String", followup_prompts="Vec<String>",
    answers="Vec<DiscussionAnswer>")
obj("DiscussionAnswer", form="HistoryQuestionPayload", answer="HistoryAnswer", transport_format="u8")

# Public roots include all mutation results and all serialized event variants.
roots = [
    "Project", "Ticket", "RunnerCommand", "Workstream", "Question", "StreamControl",
    "QueuedPromptReceipt", "SteerSessionPrompt", "RuntimeTermination", "FactoryModelSettings",
    "ProjectModelSettings", "ProjectSetupResult", "HostedReview", "Direct", "Compaction",
    "DraftReset", "TaskEdit", "SessionClosure", "Release", "SchedulerPolicy", "ManualPromptReceipt",
    "TokenBudget", "ProjectSkills", "SupervisorPolicy", "LocalMcpCatalog", "ProjectLocalMcps",
    "KnowledgeNote", "FactorySkillSummary", "ProjectSyncState", "Device", "RuntimeBinding",
    "SupervisorEvaluation", "CheckpointSpec", "NativeRunnerBoot", "BundleReceipt", "ReviewJob",
    "ReportRecoveredPublication", "ReportRecoveredReviewSnapshot", "ReconcilePublication",
    "IntentProblem", "RemoteMcpRef", "ArchiveBlob", "MemoryEvaluation", "QuestionOrchestratorEvaluation",
    "TaskRetryEvidence", "WorkspaceRequeueEvidence", "LegacyWorkspaceContinuation", "LegacySessionWorktree",
    "PublicationApprovalEvidence", "IntentActionEvidence",
    "ValidationEvidence", "LegacyValidationApproval", "PublicationRetryEvidence", "MergerRecoveryEvidence", "PurgeBlockedEvidence",
    "PurgeEvidence", "HandoffEvidence", "SessionReopenedEvidence", "WorkspaceRecoveryEvidence",
    "FolderRetryEvidence", "SchedulerAssignmentEvidence", "RoutingDecisionEvidence",
    "SchedulerBlockedEvidence", "RoutingRunEvidence", "StreamHandoffEvidence", "TaskReallocatedEvidence",
    "AccessBoundEvidence", "ModelAccess", "DiscussionEvidence", "Revision", "String", "bool", "Unit",
    "DirectFollowUpRun",
    "ChatAdminGrant", "ChatAdminGrantEvent", "ChatAdminMutationEvent", "ChatAdminMutationReceipt",
    "InterruptSession",
]


def resolve(ty):
    ty = re.sub(r"\s+", "", ty)
    ty = ty.removeprefix("crate::").removeprefix("factory_core::")
    if ty.startswith("Option<"):
        return resolve(ty[7:-1])
    if ty.startswith("Vec<"):
        return ("array", ty[4:-1])
    if "BTreeMap<" in ty or "HashMap<" in ty:
        return ("map", split(ty[ty.index("<") + 1:-1])[1])
    if ty in ("String", "str") or ty.endswith("Id"):
        return ("text", None)
    if ty == "bool":
        return ("boolean", None)
    if ty in ("u8", "u16", "u32", "u64", "usize"):
        return ("unsigned", None)
    if ty in ("i8", "i16", "i32", "i64", "isize"):
        return ("signed", None)
    if ty in ("f32", "f64"):
        return ("number", None)
    if ty == "Unit":
        return ("unit", None)
    if ty not in types:
        raise ValueError(f"No closed historical adapter for {ty}")
    kind, body = types[ty]
    return resolve(body) if kind == "alias" else (kind, body)


def short(name):
    return name if len(name) <= 60 else name[:45] + "_" + hashlib.sha256(name.encode()).hexdigest()[:12]


# Existing historical column order is stable even when wire structs are reordered.
ticket_fields = types["Ticket"][1]
state_time = ticket_fields.pop("state_changed_unix_ms")
deleted_inputs = ticket_fields.pop("__yoloforge_deleted_inputs_v1")
ticket_fields["state_changed_unix_ms"] = state_time
ticket_fields["__yoloforge_deleted_inputs_v1"] = deleted_inputs
edit_fields = types["TaskEdit"][1]
types["TaskEdit"] = ("object", {
    "include_project_knowledge": edit_fields["include_project_knowledge"],
    "grill_me": edit_fields["grill_me"],
    **{key: ty for key, ty in edit_fields.items() if key not in ("include_project_knowledge", "grill_me")},
})
merge_contract(types, resolve, "HistoryChatAdminOperationBody", [
    "RunIntentAction", "SubmitTask", "RetryTask", "RevisionRequest", "ReleaseOrphan",
    "RetryControl", "SetControl", "InterruptSession", "RequestTermination", "PromptSession",
    "PauseProject", "SetSessionLimit", "SetScheduler", "SetFactoryModels", "SetGrant",
])
obj("Operation", action="String", resource="String", body="HistoryChatAdminOperationBody")
merge_contract(types, resolve, "HistoryChatAdminResult", [
    "Ticket", "StreamControl", "InterruptSession", "RuntimeTermination", "Project",
    "SchedulerPolicy", "FactoryModelSettings", "ChatAdminGrant",
])
types["ChatAdminMutationReceipt"][1]["result"] = "HistoryChatAdminResult"


def quoted(items):
    return "&[" + ",".join('"' + x + '"' for x in items) + "]"


def event_source(root, path):
    """The indexed journal context is the authority for these scalar facts.

    History rows reference that value instead of writing a second copy.
    Request-only versions retain their own original scalars.
    """
    if root == "DirectFollowUpRun":
        return None  # Request-only receipt, never an event header reference.
    direct = {
        "project_id": "project_id", "project": "project_id", "ticket_id": "ticket_id",
        "command_id": "command_id", "execution_command": "command_id",
        "source_command_id": "source_command_id", "target_command_id": "source_command_id",
        "reviewer_id": "reviewer_id", "previous_command": "previous_command_id",
        "previous_root": "previous_root_id", "retry_of": "retry_of_command_id",
        "requested_session": "requested_session_id", "key": "entity_key",
        "state": "entity_state", "status": "entity_state", "kind": "command_kind",
        "agent_spec.role": "agent_role", "agent_progress.phase": "agent_phase",
        "action": "action", "outcome": "outcome", "reason": "reason", "blocker": "reason",
        "routing_note": "reason", "result.workspace_error": "reason", "result.git_summary": "reason",
        "solution": "solution", "mcp.id": "mcp_blocker_id", "mcp.optional": "mcp_blocker_optional",
        "draft": "bool_flag", "fresh_session": "bool_flag", "merger": "bool_flag",
        "resolved": "bool_flag", "missing_model": "bool_flag", "machine": "boot_machine",
        "boot": "boot_id", "runner_id": "runner_id",
    }
    if path == ["id"]:
        if root == "RunnerCommand":
            return "command_id"
        kind, body = resolve(root)
        if kind == "object" and "project_id" in body:
            return "ticket_id"
    return direct.get(".".join(path))


tables = []


def table(root, path, parent, depth, named, ty):
    index = len(tables)
    name = short("history_" + snake(root) + ("_" + "_".join(path) if path else ""))
    t = dict(name=name, parent=parent, path=path, depth=depth, named=named, columns=[])
    tables.append(t)
    walk(t, [], ty)
    return index


def walk(t, path, ty):
    kind, body = resolve(ty)
    cname = short("_".join(path) or "record_root")
    scope_type = re.sub(r"\s+", "", ty)
    while scope_type.startswith("Option<"):
        scope_type = scope_type[7:-1]
    scope = scope_type.endswith("Id") and bool(path) and path[-1] in (
        "id", "ticket_id", "command_id", "root_command_id")
    t["columns"].append((path, cname, kind, scope))
    if kind in ("object", "mixed"):
        for key, child in body.items():
            if key.startswith("@flatten:"):
                child_kind, child_fields = resolve(child)
                assert child_kind == "object", child
                for child_key, child_type in child_fields.items():
                    walk(t, path + [child_key], child_type)
            else:
                walk(t, path + [key], child)
    elif kind in ("array", "map", "answer"):
        child_ty = body if kind != "answer" else "String"
        # A domain relation's structural key is its full lineage of ordinals.
        index = tables.index(t)
        child_path = t["path"] + path + (["selections"] if kind == "answer" else [])
        child = table(current_root, child_path, index, t["depth"] + 1, kind == "map", child_ty)
        tables[child]["relative"] = path


root_tables = []
for current_root in roots:
    root_tables.append(table(current_root, [], None, 0, False, current_root))

rust = ['// Generated by scripts/generate-event-replay-storage.py; fixed historical domain mappings.',
        'use super::{Column,Kind,Table,Schema};', 'pub(super) const TABLES: &[Table] = &[']
follow_up_sql = []
table_ddls = {}
sql = ["-- Immutable historical event and mutation-response versions.",
       "-- Every relation below has a closed domain contract; no generic document/EAV storage.",
       "ALTER TABLE events ADD COLUMN history_kind text;",
       "ALTER TABLE events ALTER COLUMN reason TYPE bytea USING convert_to(reason,'UTF8');",
       "ALTER TABLE requests ADD COLUMN history_kind text;",
       "ALTER TABLE events ADD CONSTRAINT event_history_variant UNIQUE(sequence,history_kind);",
       "ALTER TABLE requests ADD CONSTRAINT request_history_variant UNIQUE(id,history_kind);"]
for index, t in enumerate(tables):
    root = roots[max(i for i, ri in enumerate(root_tables) if ri <= index)]
    parent = "None" if t["parent"] is None else f'Some({t["parent"]})'
    rust.append(f'Table {{ name:"{t["name"]}", parent:{parent}, path:{quoted(t.get("relative", []))},'
                f'depth:{t["depth"]}, named:{str(t["named"]).lower()}, columns:&[')
    ddl = ["version_id bigint NOT NULL"]
    keys = ["version_id"]
    for i in range(t["depth"]):
        ddl.append(f"ordinal_{i} bigint NOT NULL CHECK(ordinal_{i}>=0)")
        keys.append(f"ordinal_{i}")
    if t["named"]:
        ddl.append("member_key bytea NOT NULL")
    if t["parent"] is None:
        ddl = ["version_id bigserial PRIMARY KEY", "event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE",
               'request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE',
               "CHECK((event_sequence IS NULL)<>(request_id IS NULL))",
               f"history_kind text NOT NULL DEFAULT '{root}' CHECK(history_kind='{root}')",
               "FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE",
               "FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE"]
    else:
        p = tables[t["parent"]]
        parentkeys = keys[:-1]
        ddl += [f"PRIMARY KEY({','.join(keys)})",
                f"FOREIGN KEY({','.join(parentkeys)}) REFERENCES {p['name']}({','.join(parentkeys)}) ON DELETE CASCADE"]
        if t["named"]:
            ddl.append(f"UNIQUE({','.join(parentkeys)},member_key)")
    for path, cname, kind, scope in t["columns"]:
        source = event_source(root, path) if t["parent"] is None and kind in ("text", "boolean") else None
        source_rust = f'Some("{source}")' if source else "None"
        rust.append(f'Column {{ path:{quoted(path)},name:"{cname}",kind:Kind::{kind.title()},'
                    f'source:{source_rust},scope:{str(scope).lower()} }},')
        # NULL state = absent, false = explicit null, true = a present value.
        ddl.append(f"{cname}_present boolean")
        if source:
            ddl.append(f"{cname}_event_source boolean NOT NULL DEFAULT false")
            ddl.append(f"CHECK(NOT {cname}_event_source OR (event_sequence IS NOT NULL AND {cname}_present IS TRUE))")
        scalar = {"text": "bytea", "boolean": "boolean", "unsigned": "numeric(20,0)",
                  "signed": "bigint", "real": "double precision", "mixed": "bytea"}
        if kind in scalar:
            ddl.append(f"{cname}_value {scalar[kind]}")
            ddl.append(f"CHECK({cname}_present IS TRUE OR {cname}_value IS NULL)")
            if source:
                ddl.append(f"CHECK((NOT {cname}_event_source OR {cname}_value IS NULL) AND "
                           f"({cname}_present IS NOT TRUE OR {cname}_event_source OR {cname}_value IS NOT NULL))")
            elif kind not in ("mixed",):
                ddl.append(f"CHECK({cname}_present IS NOT TRUE OR {cname}_value IS NOT NULL)")
            if kind == "unsigned":
                ddl.append(f"CHECK({cname}_value BETWEEN 0 AND 18446744073709551615)")
                if root == "DiscussionEvidence" and path == ["transport_format"]:
                    ddl.append(f"CHECK({cname}_value BETWEEN 0 AND 2)")
        if kind in ("answer", "number", "scalar"):
            ddl.extend([f"{cname}_text bytea", f"{cname}_boolean boolean", f"{cname}_signed bigint",
                        f"{cname}_unsigned numeric(20,0)", f"{cname}_real double precision",
                        f"{cname}_selections boolean"])
            cols = ",".join(f"{cname}_{s}" for s in ["text", "boolean", "signed", "unsigned", "real", "selections"])
            ddl.append(f"CHECK(num_nonnulls({cols})=CASE WHEN {cname}_present IS TRUE THEN 1 ELSE 0 END)")
            ddl.append(f"CHECK({cname}_unsigned BETWEEN 0 AND 18446744073709551615)")
            ddl.append(f"CHECK({cname}_selections IS NULL OR {cname}_selections)")
            if kind != "answer":
                ddl.append(f"CHECK({cname}_selections IS NULL)")
            if kind == "number":
                ddl.append(f"CHECK({cname}_boolean IS NULL)")
                ddl.append(f"CHECK({cname}_text IN (convert_to('NaN','UTF8'),convert_to('Infinity','UTF8'),convert_to('-Infinity','UTF8')))")
    destination = follow_up_sql if root == "DirectFollowUpRun" else sql
    table_ddls[t["name"]] = ddl
    destination.append(f"CREATE TABLE {t['name']} (\n    " + ",\n    ".join(ddl) + "\n);")
    rust.append("]},")
rust += ["];", "pub(super) const SCHEMAS: &[Schema] = &["]
for root, index in zip(roots, root_tables):
    end = next((i for i in root_tables if i > index), len(tables))
    rust.append(f'Schema {{name:"{root}",start:{index},end:{end}}},')
rust.append("];")
# This is an integrity guard, not a synchronization trigger: it never copies
# or repairs data. Authorized historical replacement removes its root first.
references = {}
source_guards = {}
for root, index in zip(roots, root_tables):
    t = tables[index]
    required = []
    flags = []
    for path, cname, kind, scope in t["columns"]:
        source = event_source(root, path) if kind in ("text", "boolean") else None
        if source:
            references.setdefault(source, []).append((t["name"], cname))
            flags.append(f"NEW.{cname}_event_source")
            required.append(f"(NOT NEW.{cname}_event_source OR e.{source} IS NOT NULL)")
    if flags:
        function = short(t["name"] + "_sources_valid")
        source_guard = f"""CREATE FUNCTION {function}() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF ({' OR '.join(flags)}) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND {' AND '.join(required)}
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for {root}', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON {t['name']}
FOR EACH ROW EXECUTE FUNCTION {function}();"""
        sql.append(source_guard)
        source_guards[t["name"]] = source_guard
guard = ["CREATE FUNCTION factory_guard_event_sources() RETURNS trigger LANGUAGE plpgsql AS $$",
         "BEGIN"]
for source, refs in sorted(references.items()):
    checks = " UNION ALL ".join(
        f"SELECT 1 FROM {table} WHERE event_sequence=OLD.sequence AND {column}_event_source"
        for table, column in refs)
    guard += [f"    IF OLD.{source} IS DISTINCT FROM NEW.{source} THEN",
              f"        IF EXISTS({checks}) THEN",
              f"            RAISE EXCEPTION 'event/%: referenced historical {source} is immutable', OLD.sequence USING ERRCODE='23514';",
              "        END IF;", "    END IF;"]
guard += ["    RETURN NEW;", "END; $$;",
          "CREATE TRIGGER events_historical_sources_immutable BEFORE UPDATE ON events",
          "FOR EACH ROW EXECUTE FUNCTION factory_guard_event_sources();"]
sql.append("\n".join(guard))
adapter = (ROOT / "crates/factoryd/src/store/event_replay/variants.rs").read_text()
dispatch = adapter.split("fn event_schema(", 1)[1].split("const REQUEST_VARIANTS", 1)[0]
known_events = set(re.findall(r'"([a-z_]+(?:\.[a-z_]+)+)"', dispatch))
if args.event_inventory:
    inventory = {}
    for line in args.event_inventory.read_text().splitlines():
        if "|" not in line:
            continue
        kind, count = line.split("|")
        inventory[kind] = int(count)
    if not inventory:
        raise SystemExit("Empty event inventory")
    missing = {kind: count for kind, count in inventory.items() if kind not in known_events}
    if missing:
        raise SystemExit(f"Missing historical event adapters: {missing}")
    print(f"Event inventory: {len(inventory)} kinds, {sum(inventory.values())} events, no unknown kinds")
producers = list((ROOT / "crates/factoryd/src/store").rglob("*.rs"))
producers.append(ROOT / "crates/factoryd/src/store.rs")
for path in producers:
    for event in re.findall(r'\b(?:append_event|event)\(\s*&?\w+\s*,\s*"([^"]+)"', path.read_text()):
        if event not in known_events:
            raise SystemExit(f"{path}: missing closed historical event adapter for {event}")
outputs = {
}
# The same closed contract emits direct-install DDL, independently of the
# temporary additive bridge. Never replay numbered migrations on an empty DB.
current_manifest = ["// Generated by scripts/generate-event-replay-storage.py.",
                    "pub(super) const SQL: &str = concat!("]
for name, definitions in table_ddls.items():
    definitions = list(definitions)
    attachment = re.fullmatch(r"history_.*_(images|files)", name) and "data_value bytea" in definitions
    if attachment:
        definitions.remove("CHECK(data_present IS TRUE OR data_value IS NULL)")
        definitions.remove("CHECK(data_present IS NOT TRUE OR data_value IS NOT NULL)")
        definitions += [
            "data_digest bytea REFERENCES history_attachment_blobs(digest)",
            "CONSTRAINT history_attachment_single_copy CHECK ((data_value IS NULL OR data_digest IS NULL) AND "
            "(data_value IS NOT NULL OR data_digest IS NOT NULL)=COALESCE(data_present,false))",
        ]
    statement = f"CREATE TABLE {name} (\n    " + ",\n    ".join(definitions) + "\n);\n"
    if attachment:
        statement += (
            f"CREATE INDEX history_attachment_{hashlib.md5(name.encode()).hexdigest()} ON {name}(data_digest);\n"
            f"CREATE INDEX history_attachment_pending_{hashlib.md5(name.encode()).hexdigest()} "
            f"ON {name}(version_id) WHERE data_value IS NOT NULL;\n"
            f"CREATE TRIGGER history_attachment_intern BEFORE INSERT OR UPDATE OF data_value,data_digest ON {name} "
            "FOR EACH ROW EXECUTE FUNCTION factory_history_attachment_intern();\n"
            f"CREATE TRIGGER history_attachment_collect AFTER DELETE OR UPDATE ON {name} "
            "FOR EACH ROW EXECUTE FUNCTION factory_history_attachment_collect();\n"
        )
    statement += source_guards.get(name, "") + "\n"
    lines = statement.splitlines(keepends=True)
    for index in range(0, len(lines), 740):
        suffix = "" if len(lines) <= 740 else f"_{index // 740 + 1}"
        filename = f"current/history/{name}{suffix}.sql"
        outputs[ROOT / "crates/factoryd/postgres" / filename] = "".join(lines[index:index + 740])
        current_manifest.append('    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), '
                                f'"/postgres/{filename}")),')
outputs[ROOT / "crates/factoryd/postgres/current/history/source_guard.sql"] = "\n".join(guard) + "\n"
current_manifest += ['    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), '
                     '"/postgres/current/history/source_guard.sql")),', ");"]
outputs[ROOT / "crates/factoryd/src/store/event_replay/current_schema.rs"] = "\n".join(current_manifest) + "\n"
evolution, manifest = migration_files(
    ROOT / "crates/factoryd/postgres", table_ddls, source_guards,
    "\n".join(guard[:-2]),
)
outputs.update({ROOT / "crates/factoryd/postgres" / name: contents
                for name, contents in evolution.items()})
outputs[ROOT / "crates/factoryd/src/store/event_replay/history_migration.rs"] = manifest
outputs.update({
    ROOT / "crates/factoryd/src/store/event_replay" / name: contents
    for name, contents in schema_files(rust).items()
})
for path, contents in outputs.items():
    if args.check:
        if not path.exists() or path.read_text() != contents:
            raise SystemExit(f"Regenerate and review historical domain mappings: {path}")
    else:
        path.parent.mkdir(exist_ok=True)
        path.write_text(contents)
print(f"{len(roots)} historical domain variants, {len(tables)} fixed relations")
