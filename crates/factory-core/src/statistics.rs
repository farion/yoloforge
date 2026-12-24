//! Rebuildable observations, never productivity or billing estimates.
//! Native OpenCode tokens are already normalized: input excludes cache, output
//! excludes reasoning. Do not normalize these a second time by provider name.
use crate::TokenUsage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const STATISTICS_VERSION: u32 = 2;
pub const FILE_TYPES_VERSION: u32 = 1;
pub const STATISTIC_METRICS: &[(&str,&str)] = &[
    ("tokens","total"),("tokens","input"),("tokens","output"),("tokens","reasoning"),
    ("tokens","cache_read"),("tokens","cache_write"),
    ("workflow","executions"),("workflow","implementation_rounds"),("workflow","review_steps"),
    ("workflow","user_prompts"),("workflow","factory_prompts"),
    ("files","net_files"),("files","net_added"),("files","net_removed"),
    ("files","volume_files"),("files","volume_added"),("files","volume_removed"),
    ("tools","calls"),("tools","succeeded"),("tools","failed"),("tools","cancelled"),("tools","retries"),
    ("time","active_elapsed_ms"),("time","llm_sum_ms"),("time","llm_elapsed_ms"),
    ("time","tool_sum_ms"),("time","tool_elapsed_ms"),("time","user_wait_ms"),("time","infrastructure_wait_ms"),
    ("cost","reported_usd"),("reviews","accepted"),("reviews","rework_required"),("reviews","aborted"),("reviews","retry_required"),
    ("coverage","messages_missing_tokens"),("coverage","messages_missing_cost"),("coverage","tools_missing_duration"),
    ("coverage","tools_without_file_measurements"),("coverage","files_without_contiguous_baseline"),
    ("coverage","activity_missing_terminal"),
];

pub type MetricKey=(String,String,String);
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetricChange {
    pub key:MetricKey,
    pub before:Option<String>,
    pub after:Option<String>,
}
pub fn metric_changes(before:&BTreeMap<MetricKey,String>,after:&BTreeMap<MetricKey,String>)->Vec<MetricChange> {
    before.keys().chain(after.keys()).collect::<BTreeSet<_>>().into_iter()
        .filter(|key|before.get(*key)!=after.get(*key))
        .map(|key|MetricChange {key:key.clone(),before:before.get(key).cloned(),after:after.get(key).cloned()}).collect()
}
pub fn accepts_source(previous:Option<(u64,u64)>,incoming:(u64,u64))->bool {
    previous.is_none_or(|previous|incoming>=previous)
}
pub fn message_source(root:&str,child:Option<&str>,message:&str)->String {
    format!("message/{}",serde_json::to_string(&(child.unwrap_or(root),message)).unwrap())
}
/// Executions are not rounds. Only a recorded workflow transition can finish
/// an implementation round or review step; continuation/retry commands alone
/// never increment those counters. User prompts are counted at ingress.
pub fn observe_workflow(implementation_finished:bool,review_finished:bool,factory_prompt:Option<bool>,aborted_review:bool)->Observation {
    let mut out=Observation::default();
    out.count("workflow","executions","",1);
    out.count("workflow","implementation_rounds","",u64::from(implementation_finished));
    out.count("workflow","review_steps","",u64::from(review_finished));
    if let Some(factory)=factory_prompt {out.count("workflow","factory_prompts","",u64::from(factory));}
    if aborted_review {out.count("reviews","aborted","",1);}
    out
}
pub fn observed_activity(kind:crate::CommandKind,state:crate::CommandState,phase:Option<crate::AgentPhase>)->Option<&'static str> {
    use crate::{AgentPhase,CommandKind,CommandState};
    if kind!=CommandKind::RunAgent || matches!(state,CommandState::Succeeded|CommandState::Failed) {return None;}
    match phase {
        Some(AgentPhase::Running)=>Some("active"),
        Some(AgentPhase::WaitingInput)=>Some("user_wait"),
        Some(AgentPhase::Starting|AgentPhase::Finalizing)|None=>Some("infrastructure_wait"),
        _=>None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Statistics {
    pub version: u32,
    pub file_types_version: u32,
    pub updated_unix_ms: Option<u64>,
    /// Decimal strings preserve numeric precision through Java/JSON clients.
    pub rows: Vec<StatisticRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StatisticRow {
    pub section: String,
    pub metric: String,
    pub dimension: String,
    /// Absent is not a measured zero.
    pub value: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Observation {
    pub counts: BTreeMap<(String, String, String), u128>,
    pub reported_cost_usd: Option<f64>,
    pub intervals: Vec<Interval>,
}
impl Observation {
    pub fn count(&mut self, section: &str, metric: &str, dimension: &str, value: u64) {
        self.count_wide(section,metric,dimension,u128::from(value));
    }
    fn count_wide(&mut self, section: &str, metric: &str, dimension: &str, value: u128) {
        *self.counts.entry((section.into(), metric.into(), dimension.into())).or_default() += value;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interval {
    pub kind: String,
    pub start: u64,
    pub end: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityCursor {
    pub sequence: u64,
    pub kind: Option<String>,
    pub since: u64,
}
impl ActivityCursor {
    /// State and its source cursor are persisted atomically by the consumer.
    /// Replayed events cannot reopen intervals after a restart.
    pub fn advance(&mut self, sequence: u64, at: u64, kind: Option<&str>) -> Option<Interval> {
        if sequence <= self.sequence { return None; }
        self.sequence = sequence;
        if self.kind.as_deref() == kind { return None; }
        let at = at.max(self.since);
        let previous = self.kind.take().map(|kind| Interval {kind,start:self.since,end:at});
        self.kind = kind.map(str::to_owned);
        self.since = at;
        previous
    }
}

/// Half-open intervals: parallel executions contribute once to elapsed time,
/// but separately to summed execution duration.
pub fn interval_times(intervals: impl IntoIterator<Item = (u64, u64)>) -> (u64, u64) {
    let mut intervals: Vec<_> = intervals.into_iter().filter(|(s, e)| e >= s).collect();
    intervals.sort_unstable();
    let sum = intervals.iter().map(|(s, e)| e - s).sum();
    let mut elapsed = 0;
    let mut current: Option<(u64, u64)> = None;
    for (start, end) in intervals {
        match current {
            Some((s, e)) if start <= e => current = Some((s, e.max(end))),
            Some((s, e)) => { elapsed += e - s; current = Some((start, end)); }
            None => current = Some((start, end)),
        }
    }
    if let Some((s, e)) = current { elapsed += e - s; }
    (elapsed, sum)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoveredInterval {pub start:u64,pub end:u64,pub count:u64}
/// Incremental interval multiset. The caller supplies only intersecting
/// segments. Corrections can subtract an old observation before adding its
/// replacement; unrelated historic segments are never visited.
pub fn adjust_coverage(segments:&[CoveredInterval],start:u64,end:u64,delta:i64)
    -> Result<(Vec<CoveredInterval>,i128),&'static str> {
    if end<start || !matches!(delta,-1|1) {return Err("Invalid interval adjustment");}
    if end==start {return Ok((segments.to_vec(),0));}
    let mut points=BTreeSet::from([start,end]);
    for segment in segments {
        if segment.end<=segment.start || segment.count==0 {return Err("Invalid coverage segment");}
        points.extend([segment.start,segment.end]);
    }
    let points:Vec<_>=points.into_iter().collect();
    let mut out:Vec<CoveredInterval>=Vec::new();
    let mut duration_delta=0i128;
    let mut cursor=0;
    for pair in points.windows(2) {
        let (a,b)=(pair[0],pair[1]);
        while cursor<segments.len() && segments[cursor].end<=a {cursor+=1;}
        let previous=segments.get(cursor).filter(|s|s.start<=a&&s.end>=b).map_or(0,|s|s.count);
        let next=if a>=start && b<=end {
            if delta<0 {previous.checked_sub(1).ok_or("Coverage subtraction without source")?}
            else {previous.checked_add(1).ok_or("Coverage count overflow")?}
        } else {previous};
        duration_delta+=(i128::from(next>0)-i128::from(previous>0))*i128::from(b-a);
        if next>0 {
            if let Some(last)=out.last_mut().filter(|last|last.end==a&&last.count==next) {last.end=b;}
            else {out.push(CoveredInterval {start:a,end:b,count:next});}
        }
    }
    Ok((out,duration_delta))
}

pub fn token_total(tokens: &TokenUsage) -> u128 {
    [tokens.input, tokens.output, tokens.reasoning, tokens.cache.read, tokens.cache.write]
        .into_iter().map(u128::from).sum()
}

pub fn tool_category(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or(name) {
        "shell" | "bash" => "shell",
        "read" | "grep" | "glob" | "list" | "search" => "read_search",
        "write" | "edit" | "patch" | "apply_patch" | "multiedit" => "write_edit",
        _ => "other",
    }
}

fn duration(value: &Value) -> Option<(u64, u64)> {
    let start = timestamp(&value["created"]).or_else(|| timestamp(&value["start"]))?;
    let end = timestamp(&value["completed"]).or_else(|| timestamp(&value["end"]))?;
    (end >= start).then_some((start, end))
}

/// Only explicit native identities/results are observations. Similar commands
/// are not evidence of retries; missing duration/outcome remains missing.
pub fn observe_message(message: &Value, role: &str, factory_prompt: Option<bool>) -> Observation {
    let mut out = Observation::default();
    if message["type"] == "user" {
        if let Some(factory) = factory_prompt {
            out.count("workflow", if factory { "factory_prompts" } else { "user_prompts" }, "", 1);
        }
    }
    if message["type"] == "assistant" {
        let provider = message["model"]["providerID"].as_str().unwrap_or("");
        let model = message["model"]["id"].as_str().unwrap_or("");
        // JSON arrays avoid ambiguous separators in arbitrary provider/model IDs.
        let group = serde_json::to_string(&(role, provider, model)).unwrap();
        let t = &message["tokens"];
        let tokens = (|| Some(TokenUsage {
            input: counter(&t["input"])?, output: counter(&t["output"])?,
            reasoning: counter(&t["reasoning"])?,
            cache: crate::CacheUsage { read: counter(&t["cache"]["read"])?, write: counter(&t["cache"]["write"])? },
        }))();
        if let Some(ref tokens) = tokens {
            for dimension in ["", group.as_str()] {
                for (metric, value) in [
                    ("input", tokens.input), ("output", tokens.output), ("reasoning", tokens.reasoning),
                    ("cache_read", tokens.cache.read), ("cache_write", tokens.cache.write),
                ] { out.count("tokens", metric, dimension, value); }
                out.count_wide("tokens", "total", dimension, token_total(tokens));
            }
        }
        out.count("coverage","messages_missing_tokens","",u64::from(tokens.is_none()));
        out.reported_cost_usd = message["cost"].as_f64()
            .or_else(|| message["cost"].as_str()?.parse().ok())
            .filter(|v| v.is_finite() && *v >= 0.0);
        out.count("coverage","messages_missing_cost","",u64::from(out.reported_cost_usd.is_none()));
        let request_time = timestamp(&message["time"]["created"]).zip(
            timestamp(&message["time"]["streamed"]).or_else(|| {
                let has_tools = ["content","parts"].iter().any(|key|message[*key].as_array()
                    .is_some_and(|parts|parts.iter().any(|p|p["type"]=="tool")));
                (!has_tools).then(||timestamp(&message["time"]["completed"])).flatten()
            })).filter(|(s,e)|e>=s);
        if let Some((start, end)) = request_time {
            out.intervals.push(Interval { kind: "llm".into(), start, end });
            out.count("time", "llm_sum_ms", "", end - start);
        }
    }
    if message["type"]=="assistant" && (message["content"].is_array()||message["parts"].is_array()) {
        for metric in ["calls","succeeded","failed","cancelled"] {out.count("tools",metric,"",0);}
        for category in ["shell","read_search","write_edit","other"] {out.count("tools","calls",category,0);}
    }
    let mut seen = BTreeSet::new();
    for part in ["content", "parts"].into_iter()
        .flat_map(|key| message[key].as_array().into_iter().flatten()) {
        if part["type"] != "tool" { continue; }
        let Some(id) = part["id"].as_str() else { continue; };
        if !seen.insert(id) { continue; }
        let name = part["name"].as_str().or_else(|| part["tool"].as_str()).unwrap_or("");
        let state = &part["state"];
        let status = state["status"].as_str().or_else(|| part["status"].as_str());
        let outcome = match status {
            Some("completed" | "succeeded") => "succeeded",
            Some("error" | "failed") if matches!(state["error"]["type"].as_str(),
                Some("AbortError"|"InterruptedError"|"CancelledError"|"CanceledError")) => "cancelled",
            Some("error" | "failed") => "failed",
            Some("cancelled" | "canceled" | "aborted" | "interrupted") => "cancelled",
            _ => continue,
        };
        out.count("tools", "calls", "", 1);
        out.count("tools", "calls", tool_category(name), 1);
        out.count("tools", outcome, "", 1);
        if matches!(tool_category(name),"write_edit"|"shell") &&
            !file_observations(&serde_json::json!({"content":[part]}),None).iter().any(|f|f.complete) {
            out.count("coverage","tools_without_file_measurements","",1);
        }
        if let Some(attempt) = state["retry"]["attempt"].as_u64() {
            out.count("tools", "retries", "", attempt.saturating_sub(1));
        }
        let tool_time = timestamp(&part["time"]["ran"]).zip(timestamp(&part["time"]["completed"]))
            .filter(|(s,e)|e>=s).or_else(||duration(&state["time"]));
        if let Some((start, end)) = tool_time {
            out.count("time", "tool_sum_ms", "", end - start);
            out.intervals.push(Interval { kind: "tool".into(), start, end });
        } else { out.count("coverage", "tools_missing_duration", "", 1); }
    }
    out
}
fn counter(value:&Value)->Option<u64> {
    value.as_u64().or_else(||value.as_f64().filter(|v|v.is_finite()&&*v>=0.0&&v.fract()==0.0&&*v<18446744073709551616.0)
        .map(|v|v as u64))
}
fn timestamp(value:&Value)->Option<u64> {counter(value).filter(|value|*value<=i64::MAX as u64)}

/// Version 1, platform-independent: no MIME guessing, filesystem access or
/// locale-dependent casing. Binary classification overrides names/extensions.
pub fn file_type(path: &str, binary: bool) -> String {
    if binary { return "binary".into(); }
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name {
        "Dockerfile" | "Containerfile" => return "dockerfile".into(),
        "Makefile" | "GNUmakefile" => return "makefile".into(),
        "Cargo.lock" => return "lock".into(),
        ".gitignore" | ".gitattributes" | ".editorconfig" => return "configuration".into(),
        _ => {}
    }
    name.rsplit_once('.').filter(|(stem, ext)| !stem.is_empty() && !ext.is_empty())
        .map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_else(|| "extensionless".into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileObservation {
    pub measurement:Option<crate::statistics_measurements::FileMeasurement>,
    pub source_position:usize,
    pub tool_id: String,
    pub path: String,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
    pub before_exists:bool,
    pub after_exists:bool,
    pub at_ms: u64,
    pub complete: bool,
    pub reported_delta: Option<(u64,u64)>,
    pub reported_binary: bool,
}
impl FileObservation {
    pub fn binary(&self)->bool {self.measurement.as_ref().map_or_else(
        ||self.reported_binary||binary(&self.before)||binary(&self.after),|file|file.binary)}
    pub fn changed(&self)->Option<bool> {
        if let Some(file)=&self.measurement {return file.changed();}
        if self.complete {return Some(self.before!=self.after || self.before_exists!=self.after_exists);}
        (self.before_exists!=self.after_exists || self.reported_binary ||
            self.reported_delta.is_some_and(|(added,removed)|added>0||removed>0)).then_some(true)
    }
    pub fn delta(&self)->(u64,u64) {
        if let Some(file)=&self.measurement {return (file.added,file.removed);}
        if self.binary() {(0,0)} else if self.complete {text_delta(&self.before,&self.after)}
        else {self.reported_delta.unwrap_or((0,0))}
    }
}

/// Complete before/after metadata is evidence; snippets, tool inputs and
/// printed patch summaries are not. No filesystem or Git access is performed.
pub fn file_observations(message:&Value, root:Option<&str>)->Vec<FileObservation> {
    let mut out=Vec::new();
    let mut seen=BTreeSet::new();
    for part in ["content","parts"].iter().flat_map(|key|message[*key].as_array().into_iter().flatten()) {
        if part["type"]!="tool" || part["state"]["status"]!="completed" {continue;}
        let Some(id)=part["id"].as_str() else {continue;};
        if !seen.insert(id) {continue;}
        let metadata=&part["state"]["metadata"];
        let diffs=metadata["files"].as_array().map(|files|files.iter().collect::<Vec<_>>())
            .unwrap_or_else(||vec![&metadata["filediff"]]);
        for diff in diffs {
            let Some(path)=diff["file"].as_str().or_else(||diff["path"].as_str()) else {continue;};
            let contents=diff["before"].as_str().zip(diff["after"].as_str());
            let reported_delta=counter(&diff["additions"]).zip(counter(&diff["deletions"]));
            let reported_binary=diff["binary"].as_bool()==Some(true);
            if contents.is_none() && reported_delta.is_none() && !reported_binary {continue;}
            let path=path.replace('\\',"/");
            let root=root.map(|r|r.replace('\\',"/"));
            let path=root.as_ref().and_then(|r|path.strip_prefix(&format!("{}/",r.trim_end_matches('/'))))
                .unwrap_or(&path).to_owned();
            out.push(FileObservation {measurement:None,source_position:out.len(),tool_id:id.into(),path,
                before:contents.map_or_else(Vec::new,|(before,_)|before.as_bytes().into()),
                after:contents.map_or_else(Vec::new,|(_,after)|after.as_bytes().into()),
                before_exists:diff["status"]!="added",after_exists:diff["status"]!="deleted",
                at_ms:timestamp(&part["time"]["completed"]).unwrap_or(0),
                complete:contents.is_some(),reported_delta,reported_binary});
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileTotals {
    pub added: u64,
    pub removed: u64,
    pub files: u64,
}
/// Distinct changed files are known even if another observation of that same
/// file is incomplete. Without any observed change, unknown is not zero.
pub fn observed_file_count(values:impl IntoIterator<Item=Option<bool>>)->Option<u64> {
    let mut seen=false;
    let mut missing=false;
    for value in values {
        seen=true;
        match value {Some(true)=>return Some(1),Some(false)=>{},None=>missing=true}
    }
    (seen&&!missing).then_some(0)
}

/// Source-relative text observations start at the actual pre-agent content,
/// not HEAD. A discarded edit remains in volume, but disappears from net.
#[derive(Clone, Debug, Default)]
pub struct FileLedger {
    files: BTreeMap<String, (Vec<u8>, Vec<u8>)>,
    pub volume: BTreeMap<String, FileTotals>,
}
impl FileLedger {
    pub fn record(&mut self, path: &str, before: &[u8], after: &[u8]) {
        if before == after { return; }
        let binary = binary(before) || binary(after);
        let totals = self.volume.entry(file_type(path, binary)).or_default();
        let (added, removed) = text_delta(before, after);
        totals.added += added;
        totals.removed += removed;
        if !self.files.contains_key(path) { totals.files += 1; }
        self.files.entry(path.into()).and_modify(|(_, latest)| *latest = after.into())
            .or_insert_with(|| (before.into(), after.into()));
    }
    pub fn net(&self) -> BTreeMap<String, FileTotals> {
        let mut out = BTreeMap::<String, FileTotals>::new();
        for (path, (before, after)) in &self.files {
            if before == after { continue; }
            let totals = out.entry(file_type(path, binary(before) || binary(after))).or_default();
            let (added, removed) = text_delta(before, after);
            totals.added += added;
            totals.removed += removed;
            totals.files += 1;
        }
        out
    }
}
fn binary(value: &[u8]) -> bool { value.contains(&0) || std::str::from_utf8(value).is_err() }
fn text_delta(before: &[u8], after: &[u8]) -> (u64, u64) {
    if binary(before) || binary(after) { return (0, 0); }
    let before: Vec<_> = before.split_inclusive(|c| *c == b'\n').collect();
    let after: Vec<_> = after.split_inclusive(|c| *c == b'\n').collect();
    sequence_delta(&before,&after)
}

pub fn sequence_delta<T:Eq+std::hash::Hash>(before:&[T],after:&[T])->(u64,u64) {
    // Lines absent from the other side cannot belong to any common
    // subsequence. Remove them before Myers, keeping their exact forced cost;
    // a large complete rewrite is then linear rather than quadratic.
    let before_set:std::collections::HashSet<_>=before.iter().collect();
    let after_set:std::collections::HashSet<_>=after.iter().collect();
    let common_before:Vec<_>=before.iter().filter(|line|after_set.contains(*line)).collect();
    let common_after:Vec<_>=after.iter().filter(|line|before_set.contains(*line)).collect();
    let forced_removed=before.len()-common_before.len();
    let forced_added=after.len()-common_after.len();
    let (before,after)=(common_before,common_after);
    // Myers shortest edit path: O(N+D²) work for ordinary localized edits,
    // linear memory, without retaining an edit script or UI dependency.
    let max=before.len()+after.len();
    if max==0 {return (forced_added as u64,forced_removed as u64);}
    let offset=max as isize+1;
    let mut furthest=vec![0isize;2*max+3];
    for d in 0..=max {
        for k in (-(d as isize)..=d as isize).step_by(2) {
            let index=(k+offset) as usize;
            let mut x=if k==-(d as isize) || k!=d as isize && furthest[index-1]<furthest[index+1] {
                furthest[index+1]
            } else {furthest[index-1]+1};
            let mut y=x-k;
            while x<(before.len() as isize) && y<(after.len() as isize) && before[x as usize]==after[y as usize] {
                x+=1;y+=1;
            }
            furthest[index]=x;
            if x>=before.len() as isize && y>=after.len() as isize {
                let added=(d as isize+after.len() as isize-before.len() as isize)/2;
                return (added as u64+forced_added as u64,(d as isize-added) as u64+forced_removed as u64);
            }
        }
    }
    unreachable!("Myers path must reach the end by N+M edits")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn statistics_line_counts_match_an_independent_lcs_even_with_repeated_and_absent_lines() {
        let mut texts=vec![String::new()];
        for length in 1..=4 {
            for mut n in 0..3usize.pow(length) {
                let mut text=String::new();
                for _ in 0..length {text.push_str(["a\n","b\n","c\n"][n%3]);n/=3;}
                texts.push(text);
            }
        }
        for a in &texts {for b in &texts {
            let x=a.lines().collect::<Vec<_>>();let y=b.lines().collect::<Vec<_>>();
            let mut dp=vec![vec![0usize;y.len()+1];x.len()+1];
            for i in 0..x.len() {for j in 0..y.len() {
                dp[i+1][j+1]=if x[i]==y[j] {dp[i][j]+1}else {dp[i][j+1].max(dp[i+1][j])};
            }}
            let common=dp[x.len()][y.len()];
            assert_eq!(text_delta(a.as_bytes(),b.as_bytes()),((y.len()-common) as u64,(x.len()-common) as u64));
        }}
        assert_eq!(text_delta("old\n".repeat(20_000).as_bytes(),"new\n".repeat(20_000).as_bytes()),(20_000,20_000));
    }
    #[test]
    fn normalized_provider_tokens_are_summed_once() {
        for provider in ["openai", "anthropic", "google", "custom"] {
            let observed = observe_message(&json!({"type":"assistant","model":{"providerID":provider,"id":"m"},
                "tokens":{"input":10,"output":20,"reasoning":3,"cache":{"read":40,"write":5}}}), "work", None);
            assert_eq!(observed.counts[&("tokens".into(),"total".into(),"".into())], 78);
        }
    }
    #[test]
    fn overlapping_intervals_have_distinct_elapsed_and_sum() {
        assert_eq!(interval_times([(0, 10), (5, 15), (15, 20), (30, 40)]), (30, 35));
        assert_eq!(interval_times([(9, 1)]), (0, 0));
    }
    #[test]
    fn preexisting_user_content_is_the_baseline_and_reverts_keep_volume() {
        let mut ledger = FileLedger::default();
        ledger.record("src/a.rs", b"user change\n", b"user change\nagent\n");
        assert_eq!(ledger.net()["rs"], FileTotals { added: 1, removed: 0, files: 1 });
        ledger.record("src/a.rs", b"user change\nagent\n", b"user change\n");
        assert!(ledger.net().is_empty());
        assert_eq!(ledger.volume["rs"], FileTotals { added: 1, removed: 1, files: 1 });
    }
    #[test]
    fn deterministic_names_and_binary_files() {
        assert_eq!(file_type("C:\\src\\Dockerfile", false), "dockerfile");
        assert_eq!(file_type("foo.RS", false), "rs");
        assert_eq!(file_type(".env", false), "extensionless");
        assert_eq!(file_type("README", false), "extensionless");
        let mut ledger = FileLedger::default();
        ledger.record("image.png", b"\0old", b"\0new");
        assert_eq!(ledger.net()["binary"], FileTotals { added: 0, removed: 0, files: 1 });
    }
    #[test]
    fn full_file_metadata_is_relative_and_never_uses_snippet_inputs() {
        let message=json!({"content":[{"type":"tool","id":"edit","name":"edit","time":{"completed":20},
            "state":{"status":"completed","input":{"oldString":"not a full file","newString":"not a full file"},
            "metadata":{"filediff":{"file":"/checkout/src/a.rs","before":"user\n","after":"user\nagent\n"}}}}]});
        let files=file_observations(&message,Some("/checkout"));
        assert_eq!(files.len(),1);
        assert_eq!(files[0].path,"src/a.rs");
        assert_eq!(files[0].delta(),(1,0));
        assert_eq!(file_observations(&json!({"content":[{"type":"tool","id":"x",
            "state":{"status":"completed","input":{"oldString":"old","newString":"new"}}}]}),None),vec![]);
    }
    #[test]
    fn native_file_delta_metadata_records_volume_without_inventing_a_baseline() {
        let files=file_observations(&json!({"content":[{"type":"tool","id":"patch","name":"patch",
            "time":{"completed":20},"state":{"status":"completed","metadata":{"files":[
                {"file":"src/lib.rs","patch":"@@ -10,1 +10,2 @@\n-old\n+new\n+line","additions":2,"deletions":1}
            ]}}}]}),None);
        assert_eq!(files.len(),1);
        assert_eq!(files[0].delta(),(2,1));
        assert!(!files[0].complete);
        assert_eq!(FILE_TYPES_VERSION,1);
    }
    #[test]
    fn missing_measurements_and_tool_outcomes_are_not_invented() {
        let o = observe_message(&json!({"type":"assistant","content":[
            {"id":"a","type":"tool","name":"shell","state":{"status":"error","time":{"start":1,"end":5}}},
            {"id":"b","type":"tool","name":"read","state":{"status":"cancelled"}},
            {"id":"c","type":"tool","name":"patch","state":{"status":"running"}}
        ]}), "review", None);
        assert!(!o.counts.contains_key(&("tokens".into(),"total".into(),"".into())));
        assert_eq!(o.counts[&("tools".into(),"calls".into(),"".into())], 2);
        assert_eq!(o.counts[&("tools".into(),"failed".into(),"".into())], 1);
        assert!(!o.counts.contains_key(&("tools".into(),"retries".into(),"".into())));
        assert_eq!(o.counts[&("time".into(),"tool_sum_ms".into(),"".into())], 4);
    }
    #[test]
    fn activity_replay_and_restart_preserve_closed_intervals() {
        let mut cursor=ActivityCursor::default();
        assert_eq!(cursor.advance(1,10,Some("active")),None);
        assert_eq!(cursor.advance(2,15,Some("active")),None);
        let mut cursor:ActivityCursor=serde_json::from_str(&serde_json::to_string(&cursor).unwrap()).unwrap();
        assert_eq!(cursor.advance(2,15,Some("user_wait")),None);
        assert_eq!(cursor.kind.as_deref(),Some("active"));
        assert_eq!(cursor.advance(3,20,Some("user_wait")),Some(Interval {kind:"active".into(),start:10,end:20}));
        assert_eq!(cursor.advance(4,30,None),Some(Interval {kind:"user_wait".into(),start:20,end:30}));
        assert_eq!(cursor.advance(3,20,Some("active")),None);
        assert_eq!(cursor.kind,None);
    }
    #[test]
    fn incremental_coverage_corrections_only_change_the_overlapping_range() {
        let (a,d)=adjust_coverage(&[],0,10,1).unwrap();assert_eq!(d,10);
        let (b,d)=adjust_coverage(&a,5,15,1).unwrap();assert_eq!(d,5);
        let (c,d)=adjust_coverage(&b,0,10,-1).unwrap();assert_eq!(d,-5);
        assert_eq!(c,vec![CoveredInterval {start:5,end:15,count:1}]);
        let (d,delta)=adjust_coverage(&c,5,15,-1).unwrap();assert_eq!(delta,-10);
        assert!(d.is_empty());
        assert!(adjust_coverage(&[],5,15,-1).is_err());
    }
    #[test]
    fn duplicate_samples_corrections_and_restart_have_no_additive_replay() {
        let key=("tokens".into(),"input".into(),"".into());
        let original=BTreeMap::from([(key.clone(),"40".to_owned())]);
        assert!(metric_changes(&original,&original).is_empty());
        let correction=BTreeMap::from([(key.clone(),"7".to_owned())]);
        assert_eq!(metric_changes(&original,&correction),vec![MetricChange {
            key:key.clone(),before:Some("40".into()),after:Some("7".into())}]);
        // SQL uses the same exact decimal before/after strings and persists the
        // contribution plus its source cursor in one transaction.
        let restored:Vec<(MetricKey,String)>=serde_json::from_str(&serde_json::to_string(
            &correction.into_iter().collect::<Vec<_>>()).unwrap()).unwrap();
        let restored:BTreeMap<_,_>=restored.into_iter().collect();
        assert!(metric_changes(&restored,&restored).is_empty());
        let zero=BTreeMap::from([(key,"0".to_owned())]);
        assert_ne!(metric_changes(&restored,&zero),metric_changes(&restored,&BTreeMap::new()));
        assert!(accepts_source(Some((2,9)),(2,9)),"Equal-version corrections replace, not add");
        assert!(!accepts_source(Some((3,1)),(2,100)),"Old continuation backfill cannot overwrite a newer sample");
    }
    #[test]
    fn parent_child_and_continuation_identities_count_each_native_message_once() {
        assert_eq!(message_source("root",None,"a"),message_source("root",None,"a"));
        assert_ne!(message_source("root",None,"a"),message_source("root",Some("child"),"a"));
        assert_eq!(message_source("another-root",Some("child"),"a"),message_source("root",Some("child"),"a"));
    }
    #[test]
    fn workflow_rounds_do_not_count_continuations_or_replayed_original_prompts() {
        let runs=[observe_workflow(false,false,Some(false),false),
            observe_workflow(true,false,Some(false),false),observe_workflow(false,true,Some(true),false)];
        let sum=|metric:&str|runs.iter().map(|o|o.counts[&("workflow".into(),metric.into(),"".into())]).sum::<u128>();
        assert_eq!(sum("executions"),3);
        assert_eq!(sum("implementation_rounds"),1);
        assert_eq!(sum("review_steps"),1);
        assert_eq!(sum("factory_prompts"),1);
        assert!(runs.iter().all(|o|!o.counts.contains_key(&("workflow".into(),"user_prompts".into(),"".into()))));
    }
    #[test]
    fn activity_distinguishes_agent_work_user_wait_and_infrastructure() {
        use crate::{AgentPhase as P,CommandKind as K,CommandState as S};
        assert_eq!(observed_activity(K::RunAgent,S::Accepted,Some(P::Running)),Some("active"));
        assert_eq!(observed_activity(K::RunAgent,S::Accepted,Some(P::WaitingInput)),Some("user_wait"));
        assert_eq!(observed_activity(K::RunAgent,S::Pending,None),Some("infrastructure_wait"));
        assert_eq!(observed_activity(K::RunAgent,S::Succeeded,Some(P::Running)),None);
        assert_eq!(observed_activity(K::RunAgent,S::Accepted,Some(P::Interrupted)),None);
    }
    #[test]
    fn normalized_token_totals_preserve_precision_beyond_u64() {
        assert_eq!(token_total(&TokenUsage {input:u64::MAX,output:1,..Default::default()}),u128::from(u64::MAX)+1);
    }
    #[test]
    fn parent_child_totals_survive_replay_correction_and_serialized_restart() {
        let native=|input|json!({"type":"assistant","tokens":{"input":input,"output":2,"reasoning":1,
            "cache":{"read":3,"write":0}}});
        let parent=message_source("root",None,"message");
        let child=message_source("root",Some("child"),"message");
        let mut sources=BTreeMap::<String,BTreeMap<MetricKey,String>>::new();
        let mut totals=BTreeMap::<MetricKey,u128>::new();
        let mut apply=|sources:&mut BTreeMap<String,BTreeMap<MetricKey,String>>,key:String,value:Observation| {
            let next=value.counts.into_iter().map(|(key,value)|(key,value.to_string())).collect();
            let previous=sources.get(&key).cloned().unwrap_or_default();
            for change in metric_changes(&previous,&next) {
                let before=change.before.as_deref().unwrap_or("0").parse::<u128>().unwrap();
                let after=change.after.as_deref().unwrap_or("0").parse::<u128>().unwrap();
                let total=totals.entry(change.key).or_default();
                *total=*total-before+after;
            }
            sources.insert(key,next);
        };
        apply(&mut sources,parent.clone(),observe_message(&native(10),"work",None));
        apply(&mut sources,child.clone(),observe_message(&native(20),"reviewer",None));
        apply(&mut sources,parent.clone(),observe_message(&native(10),"work",None));
        let serialized=sources.iter().map(|(key,values)|(key,values.iter().collect::<Vec<_>>())).collect::<Vec<_>>();
        let restored:Vec<(String,Vec<(MetricKey,String)>)>=serde_json::from_str(&serde_json::to_string(&serialized).unwrap()).unwrap();
        sources=restored.into_iter().map(|(key,values)|(key,values.into_iter().collect())).collect();
        apply(&mut sources,child,observe_message(&native(7),"reviewer",None));
        assert_eq!(totals[&("tokens".into(),"input".into(),"".into())],17);
        assert_eq!(totals[&("tokens".into(),"total".into(),"".into())],29);
        assert_eq!(totals[&("tokens".into(),"input".into(),"[\"reviewer\",\"\",\"\"]".into())],7);
    }
    #[test]
    fn tool_cancellation_is_not_inferred_from_ordinary_error_text() {
        let observed=observe_message(&json!({"type":"assistant","content":[
            {"id":"a","type":"tool","name":"shell","state":{"status":"error","error":{"type":"AbortError"}}},
            {"id":"b","type":"tool","name":"shell","state":{"status":"error","error":{"type":"ExitError","message":"cancel was printed"}}}
        ]}),"work",None);
        assert_eq!(observed.counts[&("tools".into(),"cancelled".into(),"".into())],1);
        assert_eq!(observed.counts[&("tools".into(),"failed".into(),"".into())],1);
    }
    #[test]
    fn invalid_native_clock_values_do_not_create_zero_duration_measurements() {
        let observed=observe_message(&json!({"type":"assistant","time":{"created":20,"streamed":10,"completed":u64::MAX}}),"work",None);
        assert!(!observed.counts.contains_key(&("time".into(),"llm_sum_ms".into(),"".into())));
    }
}
