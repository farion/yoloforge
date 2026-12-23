//! Historical event and request results in closed, domain-specific relations.
//!
//! These are historical versions, not references to mutable current entities.
//! Field paths below are compile-time mappings only: no path, object node, type
//! tree or serialized document is ever stored in the database.
use super::*;
use std::collections::BTreeMap;
use serde_json::Value as V;

#[path = "event_replay/schema.rs"]
mod schema;
use schema::{SCHEMAS, TABLES};

#[cfg(test)]
#[path = "event_replay/tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Text, Boolean, Unsigned, Signed, Unit, Object, Mixed, Array, Map,
    Answer, Number, Scalar,
}
struct Column {
    path: &'static [&'static str],
    name: &'static str,
    kind: Kind,
    source: Option<&'static str>,
    scope: bool,
}
struct Table {
    name: &'static str,
    parent: Option<usize>,
    path: &'static [&'static str],
    depth: usize,
    named: bool,
    columns: &'static [Column],
}
struct Schema {
    name: &'static str,
    start: usize,
    end: usize,
}

thread_local! {
    static CHECK_DIAGNOSTIC: std::cell::RefCell<Option<String>> = const {std::cell::RefCell::new(None)};
}

fn invalid(identity: &str, detail: impl std::fmt::Display) -> StoreError {
    let message=format!("Historical event/replay adapter blocked {identity}: {detail}");
    CHECK_DIAGNOSTIC.with(|capture| {
        let mut capture=capture.borrow_mut();
        if capture.is_some() { *capture=Some(message); }
        else {eprintln!("{message}. Add the named closed domain adapter and retry; original records must be retained.");}
    });
    StoreError::Invalid("Unsupported historical event/replay variant; add the diagnosed typed adapter and retry")
}

pub(in crate::store) fn check_original(kind: Option<(&str,&str)>, id:&str, value:&V)
    -> std::result::Result<(),String> {
    CHECK_DIAGNOSTIC.with(|capture|*capture.borrow_mut()=Some(String::new()));
    let checked=if let Some((kind,aggregate))=kind {
        validate_event_identity(kind,aggregate,value).and_then(|_|event_variant(kind,value).map(|_|()))
    } else {request_variant(id,value,None).map(|_|())};
    let diagnostic=CHECK_DIAGNOSTIC.with(|capture|capture.borrow_mut().take().unwrap_or_default());
    checked.map_err(|_|if diagnostic.is_empty() {"historical adapter validation failed".into()}else{diagnostic})
}

fn at<'a>(value: &'a V, path: &[&str]) -> Option<&'a V> {
    let mut value = value;
    for key in path { value = value.get(*key)?; }
    Some(value)
}
fn at_mut<'a>(mut value: &'a mut V, path: &[&str]) -> Option<&'a mut V> {
    for key in path { value=value.get_mut(*key)?; }
    Some(value)
}

fn put(value: &mut V, path: &[&str], item: V) {
    if path.is_empty() { *value = item; return; }
    if !value.is_object() { *value = serde_json::json!({}); }
    let next = value.as_object_mut().unwrap().entry(path[0]).or_insert(V::Null);
    put(next, &path[1..], item);
}

fn cells(column: &Column) -> Vec<(String, &'static str)> {
    let mut cells = vec![(format!("{}_present", column.name), "boolean")];
    let ty = match column.kind {
        Kind::Text | Kind::Mixed => Some("bytea"),
        Kind::Boolean => Some("boolean"),
        Kind::Unsigned => Some("numeric"),
        Kind::Signed => Some("bigint"),
        _ => None,
    };
    if let Some(ty) = ty { cells.push((format!("{}_value", column.name), ty)); }
    if matches!(column.kind, Kind::Answer | Kind::Number | Kind::Scalar) {
        for (suffix, ty) in [("text", "bytea"), ("boolean", "boolean"), ("signed", "bigint"),
            ("unsigned", "numeric"), ("real", "double precision"), ("selections", "boolean")] {
            cells.push((format!("{}_{suffix}", column.name), ty));
        }
    }
    cells
}

fn encode(column: &Column, value: Option<&V>) -> Result<Vec<Option<String>>> {
    let mut out = vec![None; cells(column).len()];
    let Some(value) = value else { return Ok(out); };
    out[0] = Some((!value.is_null()).to_string());
    if value.is_null() { return Ok(out); }
    let bad = || invalid(column.name, format_args!("expected historical {:?}",column.kind));
    match column.kind {
        Kind::Text => out[1] = Some(value.as_str().ok_or_else(bad)?.to_owned()),
        Kind::Boolean => out[1] = Some(value.as_bool().ok_or_else(bad)?.to_string()),
        Kind::Unsigned => out[1] = Some(value.as_u64().ok_or_else(bad)?.to_string()),
        Kind::Signed => out[1] = Some(value.as_i64().ok_or_else(bad)?.to_string()),
        Kind::Object | Kind::Map if value.is_object() => {},
        Kind::Array if value.is_array() => {},
        Kind::Mixed if value.is_object() => {},
        Kind::Mixed if value.is_string() => out[1] = Some(value.as_str().unwrap().to_owned()),
        Kind::Answer | Kind::Number | Kind::Scalar => match value {
            V::String(s) if !matches!(column.kind, Kind::Number) || matches!(s.as_str(),"NaN"|"Infinity"|"-Infinity") =>
                out[1] = Some(s.to_owned()),
            V::Bool(b) if !matches!(column.kind, Kind::Number) => out[2] = Some(b.to_string()),
            V::Number(n) => {
                if let Some(n) = n.as_i64() { out[3] = Some(n.to_string()); }
                else if let Some(n) = n.as_u64() { out[4] = Some(n.to_string()); }
                else { out[5] = Some(n.to_string()); }
            },
            V::Array(a) if matches!(column.kind, Kind::Answer) && a.iter().all(V::is_string) =>
                out[6] = Some("true".into()),
            _ => return Err(bad()),
        },
        _ => return Err(bad()),
    }
    Ok(out)
}

fn decode(column: &Column, values: &[Option<String>]) -> Result<Option<V>> {
    let Some(present) = &values[0] else { return Ok(None); };
    if present == "false" || present == "f" || present == "0" { return Ok(Some(V::Null)); }
    let text = |s: &str| -> Result<V> { Ok(V::String(s.to_owned())) };
    let number = |s: &str| serde_json::from_str::<V>(s).map_err(|_|StoreError::Internal);
    let required = || values.get(1).and_then(Option::as_deref).ok_or(StoreError::Internal);
    Ok(Some(match column.kind {
        Kind::Text => text(required()?)?,
        Kind::Boolean => V::Bool(matches!(required()?, "true" | "t" | "1")),
        Kind::Unsigned | Kind::Signed => number(required()?)?,
        Kind::Object | Kind::Map => serde_json::json!({}),
        Kind::Mixed => match &values[1] { Some(s) => text(s)?, None => serde_json::json!({}) },
        Kind::Array => serde_json::json!([]),
        Kind::Unit => return Err(StoreError::Internal),
        Kind::Answer | Kind::Number | Kind::Scalar => {
            if let Some(s) = &values[1] { text(s)? }
            else if let Some(s) = &values[2] { V::Bool(matches!(s.as_str(),"true"|"t"|"1")) }
            else if let Some(s) = &values[3] { number(s)? }
            else if let Some(s) = &values[4] { number(s)? }
            else if let Some(s) = &values[5] {
                serde_json::Number::from_f64(s.parse().map_err(|_|StoreError::Internal)?)
                    .map(V::Number).ok_or(StoreError::Internal)?
            }
            else if values[6].is_some() { serde_json::json!([]) }
            else { return Err(StoreError::Internal); }
        },
    }))
}

#[derive(Clone)]
struct Record {
    version: u64,
    ordinals: Vec<i64>,
    key: Option<String>,
    value: V,
}

fn records(schema: &Schema, value: &V) -> Result<Vec<Vec<Record>>> {
    let mut groups: Vec<Vec<Record>> = vec![Vec::new(); schema.end-schema.start];
    for index in schema.start..schema.end {
        let table = &TABLES[index];
        let mut rows = Vec::new();
        if let Some(parent) = table.parent {
            for record in &mut groups[parent-schema.start] {
                let Some(items) = at_mut(&mut record.value,table.path) else { continue; };
                if items.is_null() { continue; }
                if table.named {
                    for (ordinal,(key,value)) in std::mem::take(items.as_object_mut()
                        .ok_or(StoreError::Invalid("Historical domain members must be named"))?).into_iter().enumerate() {
                        let mut ordinals = record.ordinals.clone();
                        ordinals.push(ordinal.try_into().map_err(|_|StoreError::Internal)?);
                        rows.push(Record {version:0,ordinals,key:Some(key),value});
                    }
                } else {
                    // Question answer/default values have an optional string-selection relation.
                    if !items.is_array() { continue; }
                    for (ordinal,value) in std::mem::take(items.as_array_mut().unwrap()).into_iter().enumerate() {
                        let mut ordinals=record.ordinals.clone();
                        ordinals.push(ordinal.try_into().map_err(|_|StoreError::Internal)?);
                        rows.push(Record {version:0,ordinals,key:None,value});
                    }
                }
            }
        } else {
            rows.push(Record {version:0,ordinals:vec![],key:None,value:value.clone()});
        }
        groups[index-schema.start]=rows;
    }
    Ok(groups)
}

fn reassemble(schema: &Schema, mut groups: Vec<Vec<Record>>) -> Result<BTreeMap<u64,V>> {
    for index in (schema.start+1..schema.end).rev() {
        let table=&TABLES[index];
        let parent=table.parent.ok_or(StoreError::Internal)?-schema.start;
        let children=std::mem::take(&mut groups[index-schema.start]);
        let mut by_parent:BTreeMap<(u64,Vec<i64>),Vec<Record>>=BTreeMap::new();
        for child in children {
            let mut prefix=child.ordinals.clone();
            prefix.pop().ok_or(StoreError::Internal)?;
            by_parent.entry((child.version,prefix)).or_default().push(child);
        }
        for record in &mut groups[parent] {
            let Some(children)=by_parent.remove(&(record.version,record.ordinals.clone())) else {continue};
            let mut collection=if table.named {serde_json::json!({})} else {serde_json::json!([])};
            for (position,child) in children.into_iter().enumerate() {
                if child.ordinals.last().copied()!=Some(position as i64) {return Err(StoreError::Internal);}
                if table.named {
                    collection.as_object_mut().unwrap().insert(child.key.ok_or(StoreError::Internal)?,child.value);
                } else { collection.as_array_mut().unwrap().push(child.value); }
            }
            put(&mut record.value,table.path,collection);
        }
        if !by_parent.is_empty() {return Err(StoreError::Internal);}
    }
    Ok(std::mem::take(&mut groups[0]).into_iter().map(|r|(r.version,r.value)).collect())
}

// Three closed historical serializers, not stored JSON or a generic lexical
// tree. 0=current sorted compact; 1=legacy form-first compact; 2=legacy
// native-form field order with comma/colon spaces. Validate byte-for-byte before
// accepting a profile; unmodeled escapes, orders and whitespace still block.
fn discussion_transport(value:&V,format:u64)->Result<String> {
    if format==0 {return Ok(serde_json::to_string(value)?);}
    if format>2 {return Err(StoreError::Internal);}
    fn write(value:&V,path:&str,format:u64,out:&mut String)->Result<()> {
        let separator=if format==2 {", "}else{","};
        match value {
            V::Object(fields)=>{
                let order:&[&str]=match (format,path) {
                    (_,"")=>&["form","answer"],
                    (2,"/form")=>&["id","title","fields","metadata","sessionID"],
                    (2,"/form/fields/*")=>&["key","type","title","custom","options","description"],
                    (2,"/form/fields/*/options/*")=>&["label","value","description"],
                    _=>&[],
                };
                let mut keys=order.iter().copied().filter(|key|fields.contains_key(*key)).collect::<Vec<_>>();
                let mut rest=fields.keys().map(String::as_str).filter(|key|!order.contains(key)).collect::<Vec<_>>();
                rest.sort_unstable(); keys.extend(rest);
                out.push('{');
                for (index,key) in keys.into_iter().enumerate() {
                    if index>0 {out.push_str(separator);}
                    out.push_str(&serde_json::to_string(key)?);
                    out.push_str(if format==2 {": "}else{":"});
                    write(&fields[key],&format!("{path}/{key}"),format,out)?;
                }
                out.push('}');
            },
            V::Array(items)=>{
                out.push('[');
                for (index,item) in items.iter().enumerate() {
                    if index>0 {out.push_str(separator);}
                    write(item,&format!("{path}/*"),format,out)?;
                }
                out.push(']');
            },
            _=>out.push_str(&serde_json::to_string(value)?),
        }
        Ok(())
    }
    let mut out=String::new();
    write(value,"",format,&mut out)?;
    Ok(out)
}

fn normalize(schema: &Schema, value: &V) -> Result<V> {
    let mut value=value.clone();
    if schema.name=="CheckpointSpec" {
        let context=value.get_mut("context").ok_or_else(||invalid(schema.name,"missing pinned checkpoint context"))?;
        let original=context.as_str().ok_or_else(||invalid(schema.name,"expected checkpoint context transport string"))?;
        let parsed:V=serde_json::from_str(original).map_err(|_|invalid(schema.name,"invalid pinned checkpoint context"))?;
        if serde_json::to_string(&parsed)?!=original {
            return Err(invalid(schema.name,"noncanonical pinned checkpoint context needs a lexical adapter"));
        }
        *context=parsed;
    }
    if schema.name=="Question" {
        let external=value.pointer("/external/external_id").cloned().ok_or(StoreError::Internal)?;
        let session=value.get("session_id").cloned().ok_or(StoreError::Internal)?;
        if let Some(payload)=value.pointer_mut("/external/payload").and_then(V::as_object_mut) {
            for (key,expected) in [("id",external),("sessionID",session)] {
                if let Some(actual)=payload.get_mut(key) {
                    if *actual!=expected {
                        return Err(invalid(schema.name,format_args!("native {key} conflicts with its historical identity")));
                    }
                    *actual=V::Bool(true);
                }
            }
        }
    }
    if schema.name=="DiscussionEvidence" {
        if let Some(turns)=value.get_mut("turns").and_then(V::as_array_mut) {
            for turn in turns {
                if let Some(answers)=turn.get_mut("answers").and_then(V::as_array_mut) {
                    for answer in answers {
                        let original=answer.as_str().ok_or_else(||invalid(schema.name,"discussion answer must be canonical transport text"))?;
                        let mut parsed:V=serde_json::from_str(original).map_err(|_|invalid(schema.name,"invalid historical discussion answer"))?;
                        if !parsed.is_object() || parsed.get("transport_format").is_some() {
                            return Err(invalid(schema.name,"unexpected discussion transport shape or reserved format field"));
                        }
                        let format=(0..=2).find(|format|discussion_transport(&parsed,*format).ok().as_deref()==Some(original))
                            .ok_or_else(||invalid(schema.name,"unmodeled historical discussion transport format"))?;
                        parsed["transport_format"]=V::from(format);
                        *answer=parsed;
                    }
                }
            }
        }
    }
    Ok(value)
}

fn denormalize(schema: &Schema, value: &mut V) -> Result<()> {
    if schema.name=="CheckpointSpec" {
        let context=value.get_mut("context").ok_or(StoreError::Internal)?;
        *context=V::String(serde_json::to_string(context)?);
    }
    if schema.name=="Question" {
        let external=value.pointer("/external/external_id").cloned().ok_or(StoreError::Internal)?;
        let session=value.get("session_id").cloned().ok_or(StoreError::Internal)?;
        if let Some(payload)=value.pointer_mut("/external/payload").and_then(V::as_object_mut) {
            for (key,expected) in [("id",external),("sessionID",session)] {
                if let Some(marker)=payload.get_mut(key) {
                    if *marker!=V::Bool(true) {return Err(StoreError::Internal);}
                    *marker=expected;
                }
            }
        }
    }
    if schema.name=="DiscussionEvidence" {
        if let Some(turns)=value.get_mut("turns").and_then(V::as_array_mut) {
            for turn in turns {
                if let Some(answers)=turn.get_mut("answers").and_then(V::as_array_mut) {
                    for answer in answers {
                        let format=answer.as_object_mut().and_then(|object|object.remove("transport_format"))
                            .and_then(|format|format.as_u64()).ok_or(StoreError::Internal)?;
                        *answer=V::String(discussion_transport(answer,format)?);
                    }
                }
            }
        }
    }
    Ok(())
}

fn prepare(schema: &Schema, value: &V) -> Result<Vec<Vec<Record>>> {
    if value.is_null() != (schema.name=="Unit") {
        return Err(StoreError::Invalid("Historical response has an incompatible root kind"));
    }
    let value=normalize(schema,value)?;
    let groups=records(schema,&value)?;
    let mut projected=groups.clone();
    for (offset,rows) in projected.iter_mut().enumerate() {
        for row in rows {
            let original=std::mem::replace(&mut row.value,V::Null);
            for col in TABLES[schema.start+offset].columns {
                if let Some(v)=decode(col,&encode(col,at(&original,col.path))?)? {
                    put(&mut row.value,col.path,v);
                }
            }
        }
    }
    let projected=reassemble(schema,projected)?.remove(&0).ok_or(StoreError::Internal)?;
    if !native_value_exact_eq(&projected,&value) {
        return Err(invalid(schema.name,format_args!("unmodeled original field {}",
            difference(&value,&projected,String::new()))));
    }
    Ok(groups)
}

fn difference(original: &V, decoded: &V, path: String) -> String {
    match (original,decoded) {
        (V::Object(left),V::Object(right)) => {
            for key in left.keys().chain(right.keys()) {
                if !matches!((left.get(key),right.get(key)),(Some(a),Some(b)) if native_value_exact_eq(a,b)) {
                    let path=format!("{path}/{}",key.replace('~',"~0").replace('/',"~1"));
                    return match (left.get(key),right.get(key)) {
                        (Some(a),Some(b))=>difference(a,b,path),
                        _=>path,
                    };
                }
            }
        },
        (V::Array(left),V::Array(right)) => {
            for index in 0..left.len().max(right.len()) {
                if !matches!((left.get(index),right.get(index)),(Some(a),Some(b)) if native_value_exact_eq(a,b)) {
                    let path=format!("{path}/{index}");
                    return match (left.get(index),right.get(index)) {
                        (Some(a),Some(b))=>difference(a,b,path),
                        _=>path,
                    };
                }
            }
        },
        _=>{},
    }
    if path.is_empty() {"/".into()} else {path}
}

fn find(name: &str) -> Result<&'static Schema> {
    SCHEMAS.iter().find(|schema|schema.name==name).ok_or_else(||invalid(name,"unknown domain variant"))
}

/// Selection uses an explicit event contract; variants sharing a kind must
/// match exactly one closed schema. Unknown/ambiguous histories are blocked.
fn event_schema(kind: &str, value: &V) -> Result<&'static Schema> {
    let names: &[&str] = match kind {
        "project.created"|"project.updated"|"project.mirror"|"project.deleted"|"project.session_limit"|
        "project.paused"|"project.automatic_setup"|"project.setup" => &["Project"],
        "ticket.created"|"ticket.updated"|"task.deleted"|"task.delete_stop_requested"|
        "task.edit_started"|"task.saved"|"task.routing"|"intent.returned_to_draft" => &["Ticket"],
        "command.created"|"command.updated"|"scheduler.project_return"|"scheduler.project_mirror"|
        "scheduler.started" => &["RunnerCommand"],
        "stream.created"|"stream.updated"|"scheduler.runner_failover" => &["Workstream"],
        "question.created"|"question.updated" => &["Question"],
        "models.factory_changed" => &["FactoryModelSettings"],
        "models.project_changed" => &["ProjectModelSettings"],
        "models.access_bound" if value.get("access_id").is_some() => &["AccessBoundEvidence"],
        "models.access_bound" => &["ModelAccess"],
        "intent.attention_required"|"intent.solution_accepted" => &["IntentProblem"],
        "orchestrator.question" => &["QuestionOrchestratorEvaluation"],
        "runtime.bound" => &["RuntimeBinding"],
        "runtime.termination" => &["RuntimeTermination"],
        "skills.factory.imported" => &["FactorySkillSummary"],
        "knowledge.created"|"knowledge.superseded"|"knowledge.retired" => &["KnowledgeNote"],
        "task.workspace_requeued" => &["WorkspaceRequeueEvidence"],
        "task.workspace_continuation_requeued"|"task.workspace_continuation_reprepared" =>
            &["LegacyWorkspaceContinuation"],
        "task.session_worktree" => &["LegacySessionWorktree"],
        "publication.recovered" => &["ReportRecoveredPublication"],
        "publication.recovery_failed" => &["String"],
        "validation.snapshot_recovered" => &["ReportRecoveredReviewSnapshot"],
        "publication.reconciled" => &["ReconcilePublication"],
        "task.session_recovered"|"task.retried" => &["TaskRetryEvidence"],
        "mcp.catalog"|"project.sync"|"statistics.updated" => &["Revision"],
        "project.mcp.local" => &["ProjectLocalMcps"],
        "intent.draft_reset_requested" => &["DraftReset"],
        "memory.evaluation" => &["MemoryEvaluation"],
        "supervisor.policy" => &["SupervisorPolicy"],
        "supervisor.evaluation" => &["SupervisorEvaluation"],
        "mcp.remote"|"mcp.remote.removed" => &["RemoteMcpRef"],
        "archive.file" => &["ArchiveBlob"],
        "session.compaction" => &["Compaction"],
        "project.skills" => &["ProjectSkills"],
        "scheduler.policy" => &["SchedulerPolicy"],
        "scheduler.native_reboot_recovery"|"session.manual_prompt"|"session.manual_prompt_queued"|
        "session.handoff_superseded"|"intent.input_accepted" => &["String"],
        "project.folder_retry" => &["FolderRetryEvidence"],
        "scheduler.assigned" => &["SchedulerAssignmentEvidence"],
        "publication.manually_approved" => &["PublicationApprovalEvidence"],
        "intent.action" => &["IntentActionEvidence"],
        "session.handoff_requested" => &["HandoffEvidence"],
        "session.manual"|"session.followup_pending" => &["bool"],
        "checkpoint.requested" => &["CheckpointSpec"],
        "agent.native_start_boot" => &["NativeRunnerBoot"],
        "agent.user_requested"|"agent.repair_authorized" => &["Unit"],
        "agent.policy_stopped" => &["String"],
        "checkpoint.bundle" => &["BundleReceipt"],
        "stream.handoff" => &["StreamHandoffEvidence"],
        "project.token_budget" => &["TokenBudget"],
        "device.created"|"device.revoked"|"device.enrolled" => &["Device"],
        "orchestrator.workspace_recovery" => &["WorkspaceRecoveryEvidence"],
        "direct.created"|"direct.state"|"direct.prompted"|"direct.deleted" => &["Direct"],
        "release.started"|"release.finished" => &["Release"],
        // All three events use the same normalized session follow-up storage.
        "discussion.restart"|"discussion.implement"|"implementation.restart" => &["DiscussionEvidence"],
        "discussion.state" => &["Unit"],
        "orchestrator.title_result"|"orchestrator.decision" => &["RoutingDecisionEvidence"],
        "scheduler.blocked" => &["SchedulerBlockedEvidence"],
        "task.title_run"|"task.routing_run" => &["RoutingRunEvidence"],
        "attachments.purge_blocked" => &["PurgeBlockedEvidence"],
        "session.closed" => &["SessionClosure"],
        "attachments.purged"|"attachments.scope_confirmed" => &["PurgeEvidence"],
        "stream.control"|"stream.control.retry" => &["StreamControl"],
        "review.requested" => &["ReviewJob"],
        "review.published" => &["HostedReview"],
        "publication.retry_queued" => &["PublicationRetryEvidence"],
        "task.merger_recovered" => &["MergerRecoveryEvidence"],
        "session.reopened" => &["SessionReopenedEvidence"],
        "task.reallocated" => &["TaskReallocatedEvidence"],
        "validation.pending"|"validation.retry_queued"|"validation.retry_exhausted"|"validation.rework_exhausted"|
        "validation.approved"|"validation.rework_queued"|"validation.rework_started"|
        "validation.uncertain" => if value.is_string() { &["String"] }
            else if value.is_null() { &["Unit"] } else { &["ValidationEvidence"] },
        "validation.rework_limit_reached" => &["LegacyValidationApproval"],
        _ => return Err(invalid(kind,"unknown event kind")),
    };
    let mut selected=None;
    for name in names {
        let schema=find(name)?;
        if *name=="ModelAccess" && serde_json::from_value::<factory_protocol::models::ModelAccess>(value.clone()).is_err() {
            continue;
        }
        if prepare(schema,value).is_ok() {
            if selected.is_some() {return Err(invalid(kind,"ambiguous event variants"));}
            selected=Some(schema);
        }
    }
    selected.ok_or_else(||invalid(kind,format_args!("expected one of {names:?}")))
}

const REQUEST_VARIANTS: &[&str] = &[
    "Project","Ticket","RunnerCommand","Workstream","Question","StreamControl","QueuedPromptReceipt",
    "SteerSessionPrompt","RuntimeTermination","FactoryModelSettings","ProjectModelSettings",
    "ProjectSetupResult","HostedReview","Direct","DirectFollowUpRun","Compaction","DraftReset","TaskEdit","SessionClosure",
    "Release","SchedulerPolicy","ManualPromptReceipt","TokenBudget","ProjectSkills","SupervisorPolicy",
    "LocalMcpCatalog","ProjectLocalMcps","KnowledgeNote","FactorySkillSummary","ProjectSyncState","bool","Unit",
];

fn request_wire_accepts(name: &str, value: &V) -> bool {
    fn accepts<T: serde::de::DeserializeOwned>(value: &V) -> bool {
        serde_json::from_value::<T>(value.clone()).is_ok()
    }
    match name {
        "Project"=>accepts::<Project>(value),
        "Ticket"=>accepts::<Ticket>(value),
        // A flattened ManualPromptReceipt is a distinct immutable response,
        // even though RunnerCommand's serde decoder ignores its extra field.
        "RunnerCommand"=>value.get("waiting_for_previous").is_none() && accepts::<RunnerCommand>(value),
        "Workstream"=>accepts::<Workstream>(value),
        "Question"=>accepts::<Question>(value),
        "StreamControl"=>accepts::<StreamControl>(value),
        "QueuedPromptReceipt"=>accepts::<QueuedPromptReceipt>(value),
        "SteerSessionPrompt"=>accepts::<SteerSessionPrompt>(value),
        "RuntimeTermination"=>accepts::<RuntimeTermination>(value),
        "FactoryModelSettings"=>(value.get("default_model").is_some() || value.get("accesses").is_some())
            && accepts::<factory_protocol::models::FactoryModelSettings>(value),
        "ProjectModelSettings"=>accepts::<factory_protocol::models::ProjectModelSettings>(value),
        "ProjectSetupResult"=>accepts::<ProjectSetupResult>(value),
        "HostedReview"=>accepts::<HostedReview>(value),
        "Direct"=>accepts::<factory_protocol::directs::Direct>(value),
        "DirectFollowUpRun"=>accepts::<factory_protocol::directs::DirectFollowUpRun>(value),
        "Compaction"=>accepts::<Compaction>(value),
        "DraftReset"=>accepts::<DraftReset>(value),
        "TaskEdit"=>accepts::<TaskEdit>(value),
        "SessionClosure"=>accepts::<SessionClosure>(value),
        "Release"=>accepts::<factory_protocol::releases::Release>(value),
        "SchedulerPolicy"=>accepts::<SchedulerPolicy>(value),
        // The extra receipt attribute is the only original distinction from
        // RunnerCommand. Never infer a different historical response by
        // silently supplying its default.
        "ManualPromptReceipt"=>value.get("waiting_for_previous").is_some() && accepts::<ManualPromptReceipt>(value),
        "TokenBudget"=>accepts::<TokenBudget>(value),
        "ProjectSkills"=>accepts::<ProjectSkills>(value),
        "SupervisorPolicy"=>accepts::<SupervisorPolicy>(value),
        "LocalMcpCatalog"=>accepts::<factory_protocol::mcp::LocalMcpCatalog>(value),
        "ProjectLocalMcps"=>accepts::<factory_protocol::mcp::ProjectLocalMcps>(value),
        "KnowledgeNote"=>accepts::<KnowledgeNote>(value),
        "FactorySkillSummary"=>accepts::<factory_protocol::skills::FactorySkillSummary>(value),
        "ProjectSyncState"=>accepts::<factory_protocol::project_sync::State>(value),
        "bool"=>value.is_boolean(),
        "Unit"=>value.is_null(),
        _=>false,
    }
}

fn request_schema(identity: &str, value: &V, hint: Option<&str>) -> Result<&'static Schema> {
    if let Some(hint)=hint {
        let name=hint.rsplit("::").next().unwrap_or(hint);
        let name=match name {"()"=>"Unit","State"=>"ProjectSyncState",other=>other};
        if !REQUEST_VARIANTS.contains(&name) {return Err(invalid(identity,format_args!("unknown response type {hint}")));}
        if !request_wire_accepts(name,value) {
            return Err(invalid(identity,format_args!("incompatible {name} response contract")));
        }
        let schema=find(name)?;
        prepare(schema,value)?;
        return Ok(schema);
    }
    let matches=REQUEST_VARIANTS.iter().filter_map(|name| {
        if !request_wire_accepts(name,value) {return None;}
        let schema=find(name).ok()?;
        prepare(schema,value).is_ok().then_some(schema)
    }).collect::<Vec<_>>();
    if matches.len()!=1 {
        return Err(invalid(identity,format_args!("legacy response has {} matching contracts: {:?}; supply an operation-specific migration adapter",
            matches.len(),matches.iter().map(|s|s.name).collect::<Vec<_>>())));
    }
    Ok(matches[0])
}

fn save(db: &Connection, schema: &Schema, event: Option<u64>, request: Option<&str>, value: &V,
    sources: Option<&BTreeMap<&'static str,V>>) -> Result<()> {
    let groups=prepare(schema,value)?;
    let (owner_table,key,id)=match (event,request) {
        (Some(seq),None)=>("events","sequence",seq.to_string()),
        (None,Some(id))=>("requests","id",id.to_owned()),
        _=>return Err(StoreError::Internal),
    };
    if db.execute(&format!("UPDATE {owner_table} SET history_kind=$2 WHERE {key}=$1
        AND (history_kind IS NULL OR history_kind=$2)"),params![id,schema.name])?!=1 {
        return Err(StoreError::RequestConflict);
    }
    let root=&TABLES[schema.start];
    let version:u64=db.query_row(&format!(
        "INSERT INTO {}(event_sequence,request_id) VALUES($1,$2) RETURNING version_id",root.name),
        params![event,request],|r|r.get(0))?;
    for (offset,rows) in groups.into_iter().enumerate() {
        let table=&TABLES[schema.start+offset];
        if table.parent.is_none() {
            let row=&rows[0];
            let mut values=Vec::<pg::Value>::new();
            use pg::ToValue;
            values.push(version.to_value());
            let mut assignments=Vec::new();
            for column in table.columns {
                let original=at(&row.value,column.path);
                let mut encoded=encode(column,original)?;
                if let Some(source)=column.source {
                    let linked=original.is_some_and(|v|!v.is_null() && sources.and_then(|m|m.get(source))==Some(v));
                    if linked {encoded[1]=None;}
                    assignments.push(format!("{}_event_source=${}::boolean",column.name,values.len()+1));
                    values.push(linked.to_value());
                }
                for ((name,ty),value) in cells(column).into_iter().zip(encoded) {
                    let parameter=values.len()+1;
                    assignments.push(format!("{name}=${parameter}::{ty}"));
                    values.push(if ty=="bytea" {
                        value.as_deref().map(str::as_bytes).to_value()
                    } else {value.to_value()});
                }
            }
            db.execute(&format!("UPDATE {} SET {} WHERE version_id=$1",table.name,assignments.join(",")),values)?;
            continue;
        }
        // Bound both row count and parameter bytes. A single original text is
        // never truncated; an oversized scalar gets its own batch.
        let mut start=0;
        while start<rows.len() {
            let mut end=start;
            let mut bytes=0usize;
            while end<rows.len() && end-start<128 {
                let next=serde_json::to_vec(&rows[end].value)?.len().saturating_mul(2).saturating_add(1024);
                if end>start && bytes.saturating_add(next)>1_048_576 {break;}
                bytes=bytes.saturating_add(next);end+=1;
            }
            let mut names=vec!["version_id".to_owned()];
            let mut types=vec!["bigint"];
            for n in 0..table.depth {names.push(format!("ordinal_{n}"));types.push("bigint");}
            if table.named {names.push("member_key".into());types.push("bytea");}
            for column in table.columns {
                for (name,ty) in cells(column) {names.push(name);types.push(ty);}
            }
            let mut arrays=vec![Vec::<Option<String>>::new();names.len()];
            for row in &rows[start..end] {
                let mut values=vec![Some(version.to_string())];
                values.extend(row.ordinals.iter().map(|v|Some(v.to_string())));
                if table.named {values.push(row.key.clone());}
                for column in table.columns {values.extend(encode(column,at(&row.value,column.path))?);}
                for (array,value) in arrays.iter_mut().zip(values) {array.push(value);}
            }
            let parameters=arrays.iter().zip(&types).map(|(array,ty)|if *ty=="bytea" {
                pg::bytea_array(array.iter().map(|v|v.as_deref().map(str::as_bytes)))
            } else {pg::ToValue::to_value(array)}).collect::<Vec<_>>();
            let casts=types.iter().enumerate().map(|(i,ty)|format!("${i}::{ty}[]",i=i+1)).collect::<Vec<_>>();
            let columns=(0..names.len()).map(|i|format!("c{i}")).collect::<Vec<_>>();
            let selections=columns.clone();
            db.execute(&format!("INSERT INTO {}({}) SELECT {} FROM unnest({}) AS u({})",
                table.name,names.join(","),selections.join(","),casts.join(","),columns.join(",")),parameters)?;
            start=end;
        }
    }
    Ok(())
}

pub(super) fn save_event(db: &Connection, sequence: u64, kind: &str, value: &V) -> Result<()> {
    let schema=event_schema(kind,value).map_err(|e|{invalid(&format!("event/{sequence}/{kind}"),"contract validation failed");e})?;
    let sources=write_event_metadata(db,sequence,kind,value)?;
    save(db,schema,Some(sequence),None,value,Some(&sources))
}

pub(super) fn event_variant(kind: &str, value: &V) -> Result<&'static str> {
    Ok(event_schema(kind,value)?.name)
}

fn identity_field(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "project.created"|"project.updated"|"project.mirror"|"project.deleted"|"project.session_limit"|
        "project.paused"|"project.automatic_setup"|"project.setup"|"ticket.created"|"ticket.updated"|
        "task.deleted"|"task.edit_started"|"task.saved"|"task.routing"|"intent.returned_to_draft"|
        "command.created"|"command.updated"|"stream.created"|"stream.updated"|"scheduler.runner_failover"|
        "question.created"|"question.updated"|"knowledge.created"|"knowledge.superseded"|"knowledge.retired"|
        "device.created"|"device.revoked"|"device.enrolled"|"direct.created"|"direct.state"|"direct.prompted"|"direct.deleted"|
        "release.started"|"release.finished"|"mcp.remote"|"mcp.remote.removed" => "id",
        "runtime.bound"|"runtime.termination"|"session.compaction"|"checkpoint.requested" => "command_id",
        "supervisor.policy"|"scheduler.policy"|"project.token_budget" => "project_id",
        "orchestrator.question" => "question_id",
        "intent.attention_required"|"intent.solution_accepted" => "ticket_id",
        "stream.control"|"stream.control.retry" => "stream_id",
        "session.closed" => "root_command_id",
        _=>return None,
    })
}

pub(super) fn validate_event_identity(kind: &str, aggregate: &str, value: &V) -> Result<()> {
    if let Some(field)=identity_field(kind) {
        if value.get(field).and_then(V::as_str)!=Some(aggregate) {
            return Err(invalid(&format!("event/{kind}/{aggregate}"),
                format_args!("original {field} conflicts with its aggregate identity")));
        }
    }
    Ok(())
}

pub(super) fn request_variant(id: &str, value: &V, hint: Option<&str>) -> Result<&'static str> {
    Ok(request_schema(id,value,hint)?.name)
}

pub(super) fn receipt_scopes(variant: &str, value: &V) -> Result<std::collections::BTreeSet<String>> {
    let schema=find(variant)?;
    let groups=records(schema,&normalize(schema,value)?)?;
    let mut scopes=std::collections::BTreeSet::new();
    for (offset,rows) in groups.iter().enumerate() {
        for column in TABLES[schema.start+offset].columns.iter().filter(|c|c.scope) {
            for row in rows {
                if let Some(id)=at(&row.value,column.path).and_then(V::as_str) {
                    scopes.insert(id.to_owned());
                }
            }
        }
    }
    Ok(scopes)
}

pub(super) fn save_request(db: &Connection, id: &str, value: &V, hint: Option<&str>) -> Result<()> {
    save(db,request_schema(id,value,hint)?,None,Some(id),value,None)
}

/// Historical source invariant (generated by `generate-event-replay-storage.py`):
///
/// The 24 currently referenced header fields are action, agent_phase, agent_role,
/// bool_flag, boot_id, boot_machine, command_id, command_kind, entity_key,
/// entity_state, mcp_blocker_id, mcp_blocker_optional, outcome,
/// previous_command_id, previous_root_id, project_id, reason,
/// requested_session_id, retry_of_command_id, reviewer_id, runner_id, solution,
/// source_command_id and ticket_id.
///
/// `*_event_source=true` identifies a fixed generated header column, not a
/// persisted path. CHECKs require event ownership, present=true and value=NULL.
/// Otherwise a present scalar requires its own non-NULL value. A composite FK
/// ties (event_sequence, history_kind) to the exact event owner/discriminator.
/// Integrity-only triggers reject NULL/missing referenced sources and changes
/// to any source while a referencing root exists; they never synchronize data.
/// Reads use that historical event, never current project/command/question rows.
/// Request versions have separate ownership and cannot reference event sources.
///
/// Header deletion cascades through historical children (explicit erasure),
/// rather than leaving a dangling reference. Authorized attachment replacement
/// deletes its root before updating sources, then recreates and validates it,
/// all inside atomic_journal_write. Migration verifies exact original values
/// before removing legacy nodes, inside the caller's schema transaction.
///
/// direct_merge/has_attachment are derived query flags maintained in that same
/// transaction, not independently editable copies of historical scalar fields.
/// NUL-bearing non-identity display strings stay solely in the history column;
/// reason is an exact UTF-8 scalar in bytea, including NUL.
fn write_event_metadata(db: &Connection, sequence: u64, kind: &str, value: &V)
    -> Result<BTreeMap<&'static str,V>> {
    let m=super::extract_event_meta(kind,value);
    let mut sources=BTreeMap::new();
    let mut assignments=Vec::new();
    use pg::ToValue;
    let mut values=vec![sequence.to_value()];
    for (name,item) in [
        ("project_id",m.project_id),("ticket_id",m.ticket_id),("command_id",m.command_id),
        ("source_command_id",m.source_command_id),("reviewer_id",m.reviewer_id),
        ("previous_command_id",m.previous_command_id),("previous_root_id",m.previous_root_id),
        ("retry_of_command_id",m.retry_of_command_id),("requested_session_id",m.requested_session_id),
        ("entity_key",m.entity_key),("entity_state",m.entity_state),("command_kind",m.command_kind),
        ("agent_role",m.agent_role),("agent_phase",m.agent_phase),("action",m.action),("outcome",m.outcome),
        ("solution",m.solution),("mcp_blocker_id",m.mcp_blocker_id),("boot_machine",m.boot_machine),
        ("boot_id",m.boot_id),("runner_id",value.get("runner_id").and_then(V::as_str)),
    ] {
        let item=item.filter(|s|!s.contains('\0'));
        assignments.push(format!("{name}=${}::text",values.len()+1));
        values.push(item.to_value());
        if let Some(item)=item {sources.insert(name,V::String(item.to_owned()));}
    }
    assignments.push(format!("reason=${}::bytea",values.len()+1));
    values.push(m.reason.map(str::as_bytes).to_value());
    if let Some(reason)=m.reason {sources.insert("reason",V::String(reason.to_owned()));}
    for (name,item) in [("direct_merge",m.direct_merge),("mcp_blocker_optional",m.mcp_blocker_optional),
        ("bool_flag",m.bool_flag),("has_attachment",Some(m.has_attachment))] {
        assignments.push(format!("{name}=${}::boolean",values.len()+1));
        values.push(item.to_value());
        if let Some(item)=item {sources.insert(name,V::Bool(item));}
    }
    db.execute(&format!("UPDATE events SET {} WHERE sequence=$1",assignments.join(",")),values)?;
    Ok(sources)
}

fn attachment_table(table: &Table) -> bool {
    table.name.starts_with("history_") && (table.name.ends_with("_images") || table.name.ends_with("_files"))
        && table.columns.iter().any(|column|column.name=="data" && matches!(column.kind,Kind::Text))
}

pub(super) fn normalize_attachment_step(db: &Connection) -> Result<bool> {
    for table in TABLES.iter().filter(|table|attachment_table(table)) {
        // The partial index is also the durable work queue: committing removes
        // the converted row from it. Restarts need neither a copied cursor nor
        // another table describing which original has already been migrated.
        if db.execute(&format!("UPDATE {} SET data_value=data_value WHERE ctid IN
            (SELECT ctid FROM {} WHERE data_value IS NOT NULL ORDER BY version_id LIMIT 1)",
            table.name,table.name),[])? > 0 {return Ok(true);}
    }
    Ok(false)
}

fn load(db: &Connection, schema: &Schema, predicate: &str, ids: &[String]) -> Result<BTreeMap<String,V>> {
    let root=&TABLES[schema.start];
    let mut selected=db.prepare(&format!("SELECT version_id,{} FROM {} WHERE {predicate}",
        if predicate.starts_with("event_sequence") {"event_sequence::text"}else{"request_id"},root.name))?;
    let owners=selected.query_map([ids.to_vec()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?
        .collect::<pg::Result<BTreeMap<_,_>>>()?;
    if owners.is_empty() {return Ok(BTreeMap::new());}
    let versions=owners.keys().map(ToString::to_string).collect::<Vec<_>>();
    let mut groups=Vec::new();
    for table in &TABLES[schema.start..schema.end] {
        let shared_attachment=db.normalized_history.get() && attachment_table(table);
        let mut columns=vec!["h.version_id".into()];
        for n in 0..table.depth {columns.push(format!("ordinal_{n}"));}
        if table.named {columns.push("member_key".into());}
        for col in table.columns {
            for (name,ty) in cells(col) {
                let expression=if shared_attachment && name=="data_value" {
                    "COALESCE(h.data_value,attachment.content)".to_owned()
                } else if name.ends_with("_value") && col.source.is_some() {
                    let source=col.source.unwrap();
                    let original=if source=="reason" || ty!="bytea" {format!("e.{source}")} else {
                        format!("convert_to(e.{source},'UTF8')")
                    };
                    format!("CASE WHEN h.{}_event_source THEN {original} ELSE h.{name} END",col.name)
                } else {format!("h.{name}")};
                columns.push(if ty=="bytea" {expression}else{format!("({expression})::text")});
            }
        }
        let mut order=vec!["version_id".into()];
        for n in 0..table.depth {order.push(format!("ordinal_{n}"));}
        let join=if table.parent.is_none() {" LEFT JOIN events e ON e.sequence=h.event_sequence"}
            else if shared_attachment {" LEFT JOIN history_attachment_blobs attachment ON attachment.digest=h.data_digest"}
            else{""};
        let mut stmt=db.prepare(&format!("SELECT {} FROM {} h{join} WHERE h.version_id=ANY($1::bigint[]) ORDER BY {}",
            columns.join(","),table.name,order.join(",")))?;
        let rows=stmt.query_map([versions.clone()],|r| {
            let mut offset=1;
            let mut ordinals=Vec::new();
            for _ in 0..table.depth {ordinals.push(r.get(offset)?);offset+=1;}
            let key=if table.named {
                let s=String::from_utf8(r.get::<_,Vec<u8>>(offset)?).map_err(|_|pg::Error::Conversion)?;offset+=1;
                let c=Column{path:&[],name:"key",kind:Kind::Text,source:None,scope:false};
                Some(decode(&c,&[Some("true".into()),Some(s)]).map_err(|_|pg::Error::Conversion)?
                    .and_then(|v|v.as_str().map(str::to_owned)).ok_or(pg::Error::Conversion)?)
            } else {None};
            let mut value=V::Null;
            for col in table.columns {
                let count=cells(col).len();
                let values=cells(col).iter().enumerate().map(|(i,(_,ty))|if *ty=="bytea" {
                    r.get::<_,Option<Vec<u8>>>(offset+i)?.map(|bytes|String::from_utf8(bytes)
                        .map_err(|_|pg::Error::Conversion)).transpose()
                } else {r.get::<_,Option<String>>(offset+i)}).collect::<pg::Result<Vec<_>>>()?;
                offset+=count;
                if let Some(v)=decode(col,&values).map_err(|_|pg::Error::Conversion)? {put(&mut value,col.path,v);}
            }
            Ok(Record{version:r.get(0)?,ordinals,key,value})
        })?.collect::<pg::Result<Vec<_>>>()?;
        groups.push(rows);
    }
    let mut out=BTreeMap::new();
    for (version,mut value) in reassemble(schema,groups)? {
        denormalize(schema,&mut value)?;
        out.insert(owners.get(&version).ok_or(StoreError::Internal)?.clone(),value);
    }
    Ok(out)
}

pub(super) fn event_payloads(db: &Connection, sequences: &[u64]) -> Result<BTreeMap<u64,V>> {
    if sequences.is_empty() {return Ok(BTreeMap::new());}
    let ids=sequences.iter().map(ToString::to_string).collect::<Vec<_>>();
    let mut stmt=db.prepare("SELECT sequence,history_kind FROM events WHERE sequence=ANY($1::bigint[]) ORDER BY sequence")?;
    let headers=stmt.query_map([ids],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut groups:BTreeMap<String,Vec<String>>=BTreeMap::new();
    for (seq,kind) in headers {groups.entry(kind).or_default().push(seq.to_string());}
    let mut result=BTreeMap::new();
    for (kind,ids) in groups {
        for (id,value) in load(db,find(&kind)?,"event_sequence=ANY($1::bigint[])",&ids)? {
            result.insert(id.parse().map_err(|_|StoreError::Internal)?,value);
        }
    }
    if result.len()!=sequences.iter().collect::<std::collections::BTreeSet<_>>().len() {
        return Err(StoreError::Internal);
    }
    Ok(result)
}

pub(super) fn request_value(db: &Connection, id: &str) -> Result<V> {
    request_values(db,&[id.to_owned()])?.remove(id).ok_or(StoreError::Internal)
}

fn request_values(db: &Connection, ids: &[String]) -> Result<BTreeMap<String,V>> {
    let mut stmt=db.prepare("SELECT id,history_kind FROM requests WHERE id=ANY($1::text[]) ORDER BY id")?;
    let headers=stmt.query_map([ids.to_vec()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut groups:BTreeMap<String,Vec<String>>=BTreeMap::new();
    for (id,kind) in headers {groups.entry(kind).or_default().push(id);}
    let mut result=BTreeMap::new();
    for (kind,ids) in groups {
        result.extend(load(db,find(&kind)?,"request_id=ANY($1::text[])",&ids)?);
    }
    if result.len()!=ids.iter().collect::<std::collections::BTreeSet<_>>().len() {
        return Err(StoreError::Internal);
    }
    Ok(result)
}

/// Attachment purge is an explicit, authorized historical erasure. It is the
/// sole replacement path; normal event/receipt insertion never overwrites.
pub(super) fn replace_event(db: &Connection, sequence: u64, kind: &str, value: &V) -> Result<()> {
    let old:String=db.query_row("SELECT history_kind FROM events WHERE sequence=$1",[sequence],|r|r.get(0))?;
    let schema=event_schema(kind,value)?;
    prepare(schema,value)?;
    db.execute(&format!("DELETE FROM {} WHERE event_sequence=$1",TABLES[find(&old)?.start].name),[sequence])?;
    let sources=write_event_metadata(db,sequence,kind,value)?;
    save(db,schema,Some(sequence),None,value,Some(&sources))
}

pub(super) fn replace_request(db: &Connection, id: &str, value: &V) -> Result<()> {
    let old:String=db.query_row("SELECT history_kind FROM requests WHERE id=$1",[id],|r|r.get(0))?;
    let schema=find(&old)?;
    prepare(schema,value)?;
    db.execute(&format!("DELETE FROM {} WHERE request_id=$1",TABLES[schema.start].name),[id])?;
    save(db,schema,None,Some(id),value,None)
}

fn legacy_value(identity: &str, nodes: &[super::FlatNode]) -> anyhow::Result<V> {
    let value=super::unflatten_nodes(nodes).map_err(|e|anyhow::anyhow!(
        "{identity}: invalid legacy values ({e:?}); add a lossless legacy adapter before retrying"))?;
    // The old decoder ignored array ordinals and collapsed duplicate object
    // keys. Verify the complete normalized legacy representation, not merely
    // the already-collapsed JSON value, before discarding any original node.
    let normalized=super::flatten_value(&value);
    let exact_floats=normalized.iter().zip(nodes).all(|(a,b)| {
        a.float_value.map(f64::to_bits)==b.float_value.map(f64::to_bits)
    });
    anyhow::ensure!(normalized==nodes && exact_floats,
        "{identity}: ambiguous or noncanonical legacy node identity/order; add an explicit lossless node adapter before retrying");
    Ok(value)
}

/// One transaction covers DDL, every historical version, verification and
/// removal of both legacy trees. The caller commits the schema version only
/// after this succeeds. An error names the original identity and leaves it
/// available for an explicit adapter on the next attempt.
pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/078_event_replay.sql"))?;
    tx.execute_batch(include_str!("../../postgres/128_queued_prompt_continuation.sql"))?;
    tx.execute_batch(include_str!("../../postgres/136_queued_prompt_receipt_cells.sql"))?;
    tx.execute_batch(include_str!("../../postgres/156_release_duration_history.sql"))?;
    tx.execute_batch(include_str!("../../postgres/137_direct_decision_history.sql"))?;
    tx.execute_batch(include_str!("../../postgres/144_direct_queue_wait_history.sql"))?;
    tx.execute_batch(include_str!("../../postgres/095_intent_runner_history.sql"))?;
    tx.execute_batch(include_str!("../../postgres/086_intent_state_time.sql"))?;
    tx.execute_batch(include_str!("../../postgres/112_intent_grill_me_history.sql"))?;
    let negative:Option<String>=tx.query_row("SELECT sequence::text FROM events WHERE sequence<0 ORDER BY sequence LIMIT 1",
        [],|r|r.get(0)).optional()?;
    anyhow::ensure!(negative.is_none(),
        "event/{}: negative historical identity; add an explicit identity adapter before retrying",
        negative.as_deref().unwrap_or_default());
    let mut after=None::<u64>;
    loop {
        let mut stmt=tx.prepare("SELECT sequence,kind,aggregate_id FROM events WHERE $1::bigint IS NULL OR sequence>$1 ORDER BY sequence LIMIT 32")?;
        let headers=stmt.query_map([after],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        if headers.is_empty() {break;}
        let ids=headers.iter().map(|(seq,_,_)|seq.to_string()).collect::<Vec<_>>();
        let mut stmt=tx.prepare(&format!("SELECT sequence,{} FROM event_nodes
            WHERE sequence=ANY($1::bigint[]) ORDER BY sequence,node_id",super::NODE_SELECT))?;
        let mut groups:BTreeMap<u64,Vec<super::FlatNode>>=BTreeMap::new();
        for row in stmt.query_map([ids],|r|Ok((r.get::<_,u64>(0)?,super::read_node(r,1)?)))? {
            let (seq,node)=row?;groups.entry(seq).or_default().push(node);
        }
        let mut originals=BTreeMap::new();
        for (sequence,kind,aggregate) in &headers {
            let nodes=groups.remove(sequence).ok_or_else(||anyhow::anyhow!(
                "event/{sequence}/{kind}: missing legacy nodes; restore the original event before migration"))?;
            let value=legacy_value(&format!("event/{sequence}/{kind}"),&nodes)?;
            validate_event_identity(kind,aggregate,&value).map_err(|e|anyhow::anyhow!(
                "event/{sequence}/{kind}/{aggregate}: conflicting historical identity ({e:?}); add an explicit identity adapter before retrying"))?;
            save_event(tx,*sequence,kind,&value).map_err(|e|anyhow::anyhow!(
                "event/{sequence}/{kind}: {e:?}; add the closed historical {kind} adapter and retry; all originals are retained"))?;
            originals.insert(*sequence,value);
        }
        let read=event_payloads(tx,&headers.iter().map(|(s,_,_)|*s).collect::<Vec<_>>())
            .map_err(|e|anyhow::anyhow!("event/{after:?}: historical verification read failed: {e:?}"))?;
        for (seq,original) in originals {
            anyhow::ensure!(read.get(&seq).is_some_and(|value|native_value_exact_eq(value,&original)),
                "event/{seq}: historical roundtrip differs; repair the named typed adapter before retrying");
        }
        after=Some(headers.last().unwrap().0);
    }
    let mut after=None::<String>;
    loop {
        let mut stmt=tx.prepare("SELECT id FROM requests WHERE $1::text IS NULL OR id COLLATE \"C\">$1 COLLATE \"C\" ORDER BY id COLLATE \"C\" LIMIT 32")?;
        let ids=stmt.query_map([&after],|r|r.get::<_,String>(0))?.collect::<pg::Result<Vec<_>>>()?;
        if ids.is_empty() {break;}
        let mut stmt=tx.prepare(&format!("SELECT request_id,{} FROM request_nodes
            WHERE request_id=ANY($1::text[]) ORDER BY request_id,node_id",super::NODE_SELECT))?;
        let mut groups:BTreeMap<String,Vec<super::FlatNode>>=BTreeMap::new();
        for row in stmt.query_map([ids.clone()],|r|Ok((r.get::<_,String>(0)?,super::read_node(r,1)?)))? {
            let (id,node)=row?;groups.entry(id).or_default().push(node);
        }
        let mut originals=BTreeMap::new();
        for id in &ids {
            let nodes=groups.remove(id).ok_or_else(||anyhow::anyhow!(
                "request/{id}: missing legacy receipt; restore the original receipt before migration"))?;
            let original=legacy_value(&format!("request/{id}"),&nodes)?;
            save_request(tx,id,&original,None).map_err(|e|anyhow::anyhow!(
                "request/{id}: {e:?}; add an unambiguous operation-specific historical adapter before retrying"))?;
            originals.insert(id.clone(),original);
        }
        let read=request_values(tx,&ids).map_err(|e|anyhow::anyhow!(
            "requests/{after:?}: historical verification read failed: {e:?}"))?;
        for (id,original) in originals {
            anyhow::ensure!(read.get(&id).is_some_and(|value|native_value_exact_eq(value,&original)),
                "request/{id}: historical roundtrip differs; repair the typed adapter before retrying");
        }
        after=Some(ids.last().unwrap().clone());
    }
    tx.execute_batch("ALTER TABLE events ALTER COLUMN history_kind SET NOT NULL;
        ALTER TABLE requests ALTER COLUMN history_kind SET NOT NULL;
        DROP TABLE event_nodes; DROP TABLE request_nodes;")?;
    Ok(())
}
