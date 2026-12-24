//! Small, durable facts extracted from the native session log. No transcript
//! text, tool output, filesystem access or database is needed by this reducer.
use crate::statistics::{ActivityCursor, FileObservation, Observation, Interval};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NativeStatisticFile {
    pub path: String,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
    #[serde(default)]
    pub states:Option<(crate::statistics_measurements::FileState,crate::statistics_measurements::FileState)>,
    #[serde(default="present")]
    pub before_exists:bool,
    #[serde(default="present")]
    pub after_exists:bool,
    #[serde(default="present")]
    pub complete:bool,
}
fn present()->bool {true}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NativeStatisticEvent {
    pub sequence: u64,
    pub at_ms: u64,
    pub kind: String,
    #[serde(default)]
    pub origin:String,
    #[serde(default)]
    pub tool_id:Option<String>,
    #[serde(default)]
    pub wait_id:Option<String>,
    #[serde(default)]
    pub file_order:u64,
    #[serde(default)]
    pub message_id:Option<String>,
    #[serde(default)]
    pub files: Vec<NativeStatisticFile>,
    #[serde(default)]
    pub missing_files: bool,
}

impl NativeStatisticEvent {
    pub fn from_log(value: &Value) -> Option<Self> {
        let sequence=value.pointer("/durable/seq")?.as_u64()?;
        let at=value["created"].as_f64()?;
        if !at.is_finite() || at<0.0 || at>i64::MAX as f64 {return None;}
        let kind=value["type"].as_str()?;
        let capture=&value["metadata"]["factory_statistics"];
        let lifecycle=matches!(kind,"session.execution.started"|"session.execution.succeeded"|
            "session.execution.failed"|"session.execution.interrupted");
        if !lifecycle && capture.is_null() {return None;}
        let mut files=Vec::new();
        let mut missing_files=capture["missing"].as_bool().unwrap_or(false);
        if let Some(entries)=capture["files"].as_array() {
            for entry in entries {
                let file=(|| {
                    let states=if entry["states"].is_null() {None} else {Some(serde_json::from_value(entry["states"].clone()).ok()?)};
                    let (before,after)=if states.is_some() {(vec![],vec![])} else {
                        (decode_hex(entry["before"].as_str()?)?,decode_hex(entry["after"].as_str()?)?)
                    };
                    Some(NativeStatisticFile {
                    path:entry["path"].as_str()?.to_owned(),
                    before,after,states,
                    before_exists:entry["before_exists"].as_bool().unwrap_or(true),
                    after_exists:entry["after_exists"].as_bool().unwrap_or(true),
                    complete:entry["complete"].as_bool().unwrap_or(true),
                })})();
                if let Some(file)=file {
                    files.push(file);
                } else {missing_files=true;}
            }
        }
        Some(Self {sequence,at_ms:at as u64,kind:kind.into(),origin:String::new(),
            tool_id:(kind.starts_with("session.tool.")||kind=="session.file.boundary")
                .then(||value["data"]["id"].as_str().map(str::to_owned)).flatten(),
            wait_id:kind.starts_with("session.wait.").then(||value["data"]["id"].as_str().map(str::to_owned)).flatten(),
            file_order:capture["order"].as_u64().unwrap_or(0),
            message_id:capture["message_id"].as_str().or_else(||value["data"]["assistantMessageID"].as_str()).map(str::to_owned),
            files,missing_files})
    }

    pub fn observations(&self)->Vec<FileObservation> {
        self.files.iter().enumerate().map(|(position,file)|FileObservation {
            measurement:file.states.as_ref().map(|(before,after)| {
                let (added,removed)=if file.complete {before.delta(after)} else {(0,0)};
                crate::statistics_measurements::FileMeasurement {path:file.path.clone(),
                    before_hash:before.identity(file.before_exists),after_hash:after.identity(file.after_exists),
                    before_exists:file.before_exists,after_exists:file.after_exists,complete:file.complete,
                    binary:before.binary||after.binary,added,removed}
            }),
            source_position:position,tool_id:format!("native/{}",self.sequence),path:file.path.clone(),
            before:file.before.clone(),after:file.after.clone(),at_ms:self.at_ms,
            before_exists:file.before_exists,after_exists:file.after_exists,
            complete:file.complete,reported_delta:None,reported_binary:false,
        }).collect()
    }

    /// Only actual execution and wait transitions delimit activity. A child's
    /// creation-to-deletion lifetime is never substituted for active time.
    pub fn observe(&self,state:&mut NativeActivity)->Observation {
        if self.sequence<=state.cursor.sequence {return Observation::default();}
        let unfinished=self.kind=="session.execution.started" && state.executing;
        let closed_tail=unfinished.then(||state.cursor.kind.as_ref().map(|kind|Interval {
            kind:kind.clone(),start:state.cursor.since,
            end:state.observed_through.min(self.at_ms).max(state.cursor.since),
        })).flatten().filter(|interval|interval.end>interval.start);
        if unfinished {
            // A new execution is not evidence that the old one ran throughout
            // a crash/outage. Its unclosed tail stays missing, not elapsed time.
            state.cursor.kind=None;
            state.cursor.since=self.at_ms.max(state.cursor.since);
        }
        match self.kind.as_str() {
            "session.execution.started"=>state.executing=true,
            "session.execution.succeeded"|"session.execution.failed"|
                "session.execution.interrupted"=>state.executing=false,
            "session.wait.started"=>{if let Some(id)=&self.wait_id {state.waits.insert(id.clone());}},
            "session.wait.ended"=>{if let Some(id)=&self.wait_id {state.waits.remove(id);}},
            _=>{},
        }
        let next=if !state.waits.is_empty() {Some("user_wait")} else if state.executing {Some("active")} else {None};
        let mut out=Observation::default();
        if unfinished {out.count("coverage","activity_missing_terminal","",1);}
        if let Some(interval)=closed_tail {out.intervals.push(interval);}
        if let Some(interval)=state.cursor.advance(self.sequence,self.at_ms,next) {out.intervals.push(interval);}
        if state.cursor.kind.is_some() {state.observed_through=state.observed_through.max(self.at_ms);}
        if self.missing_files {out.count("coverage","tools_without_file_measurements","",1);}
        out
    }
}

#[derive(Clone,Debug,Default,Serialize,Deserialize)]
pub struct NativeActivity {
    pub cursor:ActivityCursor,
    pub executing:bool,
    pub waits:std::collections::BTreeSet<String>,
    #[serde(default)]
    pub observed_through:u64,
}

pub fn observed_open_interval(kind:Option<&str>,since:u64,known:u64,observed:u64,running:u64)->Option<Interval> {
    let kind=kind?;
    let through=match kind {"active"=>running,"user_wait"=>observed,_=>return None};
    Some(Interval {kind:kind.into(),start:since,end:known.max(through).max(since)})
}

fn decode_hex(text:&str)->Option<Vec<u8>> {
    if text.len()%2!=0 {return None;}
    text.as_bytes().chunks_exact(2).map(|p|{
        let a=(p[0] as char).to_digit(16)?;
        let b=(p[1] as char).to_digit(16)?;
        Some((a*16+b) as u8)
    }).collect()
}

/// One operation source replaces (rather than adds to) its legacy tool delta.
/// Historical tools with no capture keep their original reported coverage.
pub fn captured_file_coverage(message:&Value,captured:&std::collections::BTreeSet<String>,out:&mut Observation) {
    let mut seen=std::collections::BTreeSet::new();
    let mut measured=0;
    for part in ["content","parts"].iter().flat_map(|key|message[*key].as_array().into_iter().flatten()) {
        let Some(id)=part["id"].as_str() else {continue;};
        if part["type"]!="tool" || !captured.contains(id) || !seen.insert(id) {continue;}
        if !matches!(part["state"]["status"].as_str(),Some("completed"|"succeeded"|"error"|"failed"|
            "cancelled"|"canceled"|"aborted"|"interrupted")) {continue;}
        let name=part["name"].as_str().or_else(||part["tool"].as_str()).unwrap_or("");
        if matches!(crate::statistics::tool_category(name),"write_edit"|"shell") &&
            !crate::statistics::file_observations(&serde_json::json!({"content":[part]}),None).iter().any(|f|f.complete) {
            measured+=1;
        }
    }
    if let Some(value)=out.counts.get_mut(&("coverage".into(),"tools_without_file_measurements".into(),"".into())) {
        *value=value.saturating_sub(measured);
    }
}

#[derive(Clone,Debug)]
pub struct FileChainLink {
    pub before:Option<String>,
    pub after:Option<String>,
    pub final_boundary:bool,
}
pub fn file_chain_complete(files:&[FileChainLink])->bool {
    !files.is_empty() && !files[0].final_boundary &&
        files.iter().all(|f|f.before.is_some()&&f.after.is_some()) &&
        files.windows(2).all(|p|p[1].final_boundary || p[0].after==p[1].before)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::statistics::{interval_times,FileLedger,FileTotals};
    use serde_json::json;
    fn event(sequence:u64,at_ms:u64,kind:&str)->NativeStatisticEvent {
        NativeStatisticEvent {sequence,at_ms,kind:kind.into(),origin:String::new(),tool_id:None,wait_id:None,file_order:0,
            message_id:None,files:vec![],missing_files:false}
    }
    #[test]
    fn statistics_child_resumption_does_not_count_idle_lifetime_or_replay() {
        let mut state=NativeActivity::default();
        let mut intervals=Vec::new();
        for event in [event(1,10,"session.execution.started"),event(2,20,"session.execution.interrupted")] {
            intervals.extend(event.observe(&mut state).intervals);
        }
        let mut state=serde_json::from_str::<NativeActivity>(&serde_json::to_string(&state).unwrap()).unwrap();
        assert!(event(2,20,"session.execution.interrupted").observe(&mut state).intervals.is_empty());
        for event in [event(3,100,"session.execution.started"),event(4,110,"session.execution.failed")] {
            intervals.extend(event.observe(&mut state).intervals);
        }
        assert_eq!(interval_times(intervals.iter().map(|i|(i.start,i.end))),(20,20));
        // A parallel sibling overlaps, rather than adding to elapsed time.
        assert_eq!(interval_times(intervals.iter().map(|i|(i.start,i.end)).chain([(15,105)])),(100,110));
    }
    #[test]
    fn statistics_shell_revert_and_final_boundary_preserve_user_baseline() {
        let mut ledger=FileLedger::default();
        for (sequence,kind,before,after) in [
            (1,"session.tool.success",b"user\n".as_slice(),b"user\nshell\n".as_slice()),
            (2,"session.revert.staged",b"user\nshell\n".as_slice(),b"user\n".as_slice()),
            (3,"intent.final",b"user\n".as_slice(),b"user\nfinal\n".as_slice()),
        ] {
            let mut fact=event(sequence,sequence,kind);
            fact.files.push(NativeStatisticFile {states:None,path:"src/lib.rs".into(),before:before.into(),after:after.into(),
                before_exists:true,after_exists:true,complete:true});
            for file in fact.observations() {ledger.record(&file.path,&file.before,&file.after);}
        }
        assert_eq!(ledger.net()["rs"],FileTotals {added:1,removed:0,files:1});
        assert_eq!(ledger.volume["rs"],FileTotals {added:2,removed:1,files:1});
    }
    #[test]
    fn statistics_native_log_preserves_binary_and_reports_bad_capture() {
        let value=json!({"type":"session.tool.failed","created":12.5,"durable":{"seq":4},
            "metadata":{"factory_statistics":{"files":[
                {"path":"image","before":"00ff","after":"0001"},
                {"path":"invalid","before":"x","after":""}]}}});
        let event=NativeStatisticEvent::from_log(&value).unwrap();
        assert!(event.missing_files);
        assert_eq!(event.files[0].before,vec![0,255]);
        assert_eq!(event.observations()[0].delta(),(0,0));
        assert!(NativeStatisticEvent::from_log(&json!({"type":"session.execution.started",
            "created":-1,"durable":{"seq":2}})).is_none());
        let boundary=NativeStatisticEvent::from_log(&json!({"type":"session.file.boundary","created":12,
            "durable":{"seq":5},"data":{"sessionID":"ses_child","id":"nested"},
            "metadata":{"factory_statistics":{"message_id":"msg_owner","order":12001,"files":[],"missing":false}}})).unwrap();
        assert_eq!(boundary.tool_id.as_deref(),Some("nested"));
        assert_eq!(boundary.message_id.as_deref(),Some("msg_owner"));
        assert_eq!(boundary.file_order,12001);
    }
    #[test]
    fn statistics_parallel_user_requests_survive_restart_and_exclude_wait_from_activity() {
        let mut state=NativeActivity::default();
        let mut intervals=Vec::new();
        for (sequence,at,kind,id) in [
            (1,10,"session.execution.started",None),
            (2,20,"session.wait.started",Some("permission:a")),
            (3,25,"session.wait.started",Some("form:b")),
            (4,30,"session.wait.ended",Some("permission:a")),
        ] {
            let mut fact=event(sequence,at,kind);fact.wait_id=id.map(str::to_owned);
            intervals.extend(fact.observe(&mut state).intervals);
        }
        let mut state:NativeActivity=serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        assert_eq!(state.cursor.kind.as_deref(),Some("user_wait"));
        assert_eq!(state.waits,std::collections::BTreeSet::from(["form:b".into()]));
        let mut reply=event(5,40,"session.wait.ended");reply.wait_id=Some("form:b".into());
        intervals.extend(reply.observe(&mut state).intervals);
        assert!(reply.observe(&mut state).intervals.is_empty());
        intervals.extend(event(6,50,"session.execution.interrupted").observe(&mut state).intervals);
        intervals.extend(event(7,100,"session.execution.started").observe(&mut state).intervals);
        intervals.extend(event(8,110,"session.execution.succeeded").observe(&mut state).intervals);
        assert_eq!(interval_times(intervals.iter().filter(|i|i.kind=="active").map(|i|(i.start,i.end))),(30,30));
        assert_eq!(interval_times(intervals.iter().filter(|i|i.kind=="user_wait").map(|i|(i.start,i.end))),(20,20));
        // A crash cannot turn the time between two starts into active uptime.
        event(9,120,"session.execution.started").observe(&mut state);
        state.observed_through=130; // last durable source observation before the outage
        let restarted=event(10,1000,"session.execution.started").observe(&mut state);
        assert_eq!(restarted.intervals,vec![Interval {kind:"active".into(),start:120,end:130}]);
        assert_eq!(restarted.counts[&("coverage".into(),"activity_missing_terminal".into(),"".into())],1);
        assert_eq!(state.cursor.since,1000);
        assert_eq!(observed_open_interval(Some("active"),120,130,1000,0).unwrap().end,130);
        assert_eq!(observed_open_interval(Some("active"),120,130,1000,1000).unwrap().end,1000);
        assert_eq!(observed_open_interval(Some("user_wait"),120,130,1000,0).unwrap().end,1000);
        assert!(observed_open_interval(None,120,130,1000,1000).is_none());
    }
    #[test]
    fn statistics_final_snapshot_is_authoritative_but_cannot_supply_a_missing_initial_baseline() {
        let link=|before:Option<&str>,after:Option<&str>,final_boundary|FileChainLink {
            before:before.map(str::to_owned),after:after.map(str::to_owned),final_boundary,
        };
        assert!(file_chain_complete(&[link(Some("user"),Some("edited"),false),
            link(Some("not-an-initial-baseline"),Some("saved-snapshot"),true)]));
        assert!(!file_chain_complete(&[link(Some("placeholder"),Some("saved-snapshot"),true)]));
        assert!(!file_chain_complete(&[link(None,Some("edited"),false),
            link(Some("placeholder"),Some("saved-snapshot"),true)]));
        assert!(!file_chain_complete(&[link(Some("user"),Some("edited"),false),
            link(Some("different"),Some("next"),false),link(Some("placeholder"),Some("saved"),true)]));
        assert!(!file_chain_complete(&[link(Some("user"),Some("edited"),false),
            link(Some("placeholder"),Some("saved"),true),link(Some("external"),Some("later"),false)]));
        assert!(file_chain_complete(&[link(Some("user"),Some("edited"),false),
            link(Some("placeholder"),Some("saved"),true),link(Some("saved"),Some("later"),false)]));
    }
    #[test]
    fn statistics_capture_replaces_only_the_corresponding_legacy_tool_measurement() {
        let message=json!({"type":"assistant","content":[
            {"type":"tool","id":"modern","name":"shell","state":{"status":"completed"}},
            {"type":"tool","id":"legacy","name":"shell","state":{"status":"completed"}}]});
        let mut observation=crate::statistics::observe_message(&message,"work",None);
        captured_file_coverage(&message,&std::collections::BTreeSet::from(["modern".into()]),&mut observation);
        assert_eq!(observation.counts[&("coverage".into(),"tools_without_file_measurements".into(),"".into())],1);
        assert_eq!(observation.counts[&("tools".into(),"calls".into(),"".into())],2);
    }
    #[test]
    fn statistics_empty_file_presence_and_filtered_source_positions_are_preserved() {
        let fact=NativeStatisticEvent::from_log(&json!({"type":"session.tool.success","created":10,"durable":{"seq":2},
            "data":{"id":"call"},"metadata":{"factory_statistics":{"files":[
                {"path":"empty","before":"","after":"","before_exists":false,"after_exists":true}]}}})).unwrap();
        let observed=&fact.observations()[0];
        assert!(!observed.before_exists);
        assert!(observed.after_exists);
        assert_eq!(observed.delta(),(0,0));
        assert_eq!(observed.changed(),Some(true));
        let mut unknown=observed.clone();
        unknown.complete=false;unknown.before_exists=true;
        assert_eq!(unknown.changed(),None);
        let mut unchanged=unknown.clone();
        unchanged.complete=true;unchanged.reported_delta=Some((10,20));
        assert_eq!(unchanged.changed(),Some(false));
        assert_eq!(unchanged.delta(),(0,0));
        assert_eq!(crate::statistics::observed_file_count([None]),None);
        assert_eq!(crate::statistics::observed_file_count([Some(false),None]),None);
        assert_eq!(crate::statistics::observed_file_count([Some(false)]),Some(0));
        assert_eq!(crate::statistics::observed_file_count([Some(true),None]),Some(1));
        let message=json!({"content":[{"type":"tool","id":"call","state":{"status":"completed","metadata":{"files":[
            {"file":"first","before":"a","after":"b"},{"file":"second","before":"a","after":"c"}]}}}]});
        let files=crate::statistics::file_observations(&message,None).into_iter().filter(|f|f.path=="second").collect::<Vec<_>>();
        assert_eq!(files[0].source_position,1);
    }
}
