//! Wire measurements contain scalars and identities only. Line fingerprints
//! are local reducer state, never part of a Factory statistics request.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from="FileStateWire")]
pub struct FileState {
    pub hash:String,
    pub binary:bool,
    pub dictionary:Vec<String>,
    pub order:Vec<u32>,
}
#[derive(Deserialize)]
struct FileStateWire {
    hash:String,
    binary:bool,
    #[serde(default)]
    lines:Vec<String>,
    #[serde(default)]
    dictionary:Vec<String>,
    #[serde(default)]
    order:Vec<u32>,
}
impl TryFrom<FileStateWire> for FileState {
    type Error=&'static str;
    fn try_from(wire:FileStateWire)->Result<Self,Self::Error> {
        let valid=|hash:&str|hash.len()==64&&hash.bytes().all(|c|c.is_ascii_hexdigit());
        if !valid(&wire.hash)||wire.lines.iter().chain(&wire.dictionary).any(|line|!valid(line)) {
            return Err("Invalid local statistics fingerprint");
        }
        let (dictionary,order)=if wire.dictionary.is_empty() {
            if !wire.order.is_empty() {return Err("Missing local fingerprint dictionary");}
            let mut dictionary=Vec::new();let mut order=Vec::new();
            let mut indices=std::collections::HashMap::new();
            for line in wire.lines {
                let next=dictionary.len() as u32;
                let index=*indices.entry(line.clone()).or_insert(next);
                if index==next {dictionary.push(line);}
                order.push(index);
            }
            (dictionary,order)
        } else {
            if !wire.lines.is_empty() {return Err("Mixed local fingerprint encodings");}
            if wire.order.iter().any(|index|*index as usize>=wire.dictionary.len()) {return Err("Invalid local line index");}
            (wire.dictionary,wire.order)
        };
        if wire.binary&&(!order.is_empty()||!dictionary.is_empty()) {return Err("Binary statistics cannot contain text line fingerprints");}
        if !wire.binary && order.is_empty() && wire.hash!=format!("{:x}",Sha256::digest([])) {
            return Err("Missing local text line fingerprints");
        }
        Ok(Self {hash:wire.hash,binary:wire.binary,dictionary,order})
    }
}
impl FileState {
    pub fn from_bytes(bytes:&[u8])->Self {
        let binary=bytes.contains(&0)||std::str::from_utf8(bytes).is_err();
        let mut dictionary=Vec::new();let mut order=Vec::new();
        let mut indices=std::collections::HashMap::new();
        if !binary {for line in bytes.split_inclusive(|c|*c==b'\n') {
            let next=dictionary.len() as u32;
            let index=*indices.entry(line).or_insert(next);
            if index==next {dictionary.push(format!("{:x}",Sha256::digest(line)));}
            order.push(index);
        }}
        Self {hash:format!("{:x}",Sha256::digest(bytes)),binary,dictionary,order}
    }
    pub fn identity(&self,exists:bool)->String {format!("{}:{}",u8::from(exists),self.hash)}
    pub fn delta(&self,after:&Self)->(u64,u64) {
        if self.binary||after.binary {(0,0)} else {
            let before=self.order.iter().map(|index|&self.dictionary[*index as usize]).collect::<Vec<_>>();
            let after=after.order.iter().map(|index|&after.dictionary[*index as usize]).collect::<Vec<_>>();
            super::statistics::sequence_delta(&before,&after)
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FileMeasurement {
    pub path:String,
    pub before_hash:String,
    pub after_hash:String,
    pub before_exists:bool,
    pub after_exists:bool,
    pub complete:bool,
    pub binary:bool,
    pub added:u64,
    pub removed:u64,
}
impl FileMeasurement {
    pub fn changed(&self)->Option<bool> {
        if self.complete {Some(self.before_hash!=self.after_hash)}
        else {(self.before_exists!=self.after_exists||self.binary||self.added>0||self.removed>0).then_some(true)}
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FileSummary {
    pub path:String,
    pub revision:u64,
    pub before_hash:String,
    pub after_hash:String,
    pub binary:bool,
    pub added:u64,
    pub removed:u64,
}

#[derive(Clone,Debug)]
pub struct LocalFileLedger {
    pub initial:Option<(String,bool,FileState)>,
    pub latest:(String,bool,FileState),
    pub revision:u64,
}
impl LocalFileLedger {
    pub fn record(&mut self,order:String,before_exists:bool,after_exists:bool,before:FileState,after:FileState,final_boundary:bool)->bool {
        let mut changed=false;
        if !final_boundary && self.initial.as_ref().is_none_or(|(saved,_,_)|order<*saved) {
            self.initial=Some((order.clone(),before_exists,before));changed=true;
        }
        if order>self.latest.0 {
            self.latest=(order,after_exists,after);changed=true;
        }
        if changed {self.revision=self.revision.saturating_add(1);}
        changed
    }
    pub fn summary(&self,path:&str)->Option<FileSummary> {
        let (_,exists,before)=self.initial.as_ref()?;
        let (_,after_exists,after)=&self.latest;
        let (added,removed)=before.delta(after);
        Some(FileSummary {path:path.into(),revision:self.revision,before_hash:before.identity(*exists),
            after_hash:after.identity(*after_exists),binary:before.binary||after.binary,added,removed})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn statistics_nonempty_text_cannot_silently_lose_its_local_fingerprints() {
        let mut wire=serde_json::to_value(FileState::from_bytes(b"existing\n")).unwrap();
        wire["dictionary"]=serde_json::json!([]);
        wire["order"]=serde_json::json!([]);
        assert!(serde_json::from_value::<FileState>(wire).is_err());
        let empty=FileState::from_bytes(b"");
        assert_eq!(serde_json::from_value::<FileState>(serde_json::to_value(&empty).unwrap()).unwrap(),empty);
    }
    #[test]
    fn statistics_compact_dictionary_has_the_same_line_semantics_as_complete_local_bytes() {
        let texts=["","a","a\n","a\nb\n","b\na\n","a\na\nb","b\nb\na\n","\r\nx\n"];
        for before in texts {for after in texts {
            let a=FileState::from_bytes(before.as_bytes());
            let b=FileState::from_bytes(after.as_bytes());
            let raw=crate::statistics::file_observations(&serde_json::json!({"content":[{
                "type":"tool","id":"edit","state":{"status":"completed","metadata":{
                    "filediff":{"path":"a","before":before,"after":after}
                }}
            }]}),None);
            assert_eq!(a.delta(&b),raw[0].delta());
            assert_eq!(serde_json::from_value::<FileState>(serde_json::to_value(&a).unwrap()).unwrap(),a);
        }}
    }
    #[test]
    fn statistics_local_fingerprints_keep_reverts_reordering_and_user_baselines_without_contents() {
        let state=FileState::from_bytes;
        let user=state(b"user\n");
        let edit=state(b"user\nagent\n");
        assert_eq!(user.delta(&edit),(1,0));
        let mut ledger=LocalFileLedger {initial:None,latest:("".into(),false,state(b"")),revision:0};
        ledger.record("002".into(),true,true,edit.clone(),user.clone(),false);
        ledger.record("001".into(),true,true,user.clone(),edit.clone(),false);
        let summary=ledger.summary("a.rs").unwrap();
        assert_eq!((summary.added,summary.removed),(0,0));
        let revision=summary.revision;
        assert!(!ledger.record("001".into(),true,true,user.clone(),edit.clone(),false));
        assert_eq!(ledger.revision,revision);
        let serialized=serde_json::to_string(&summary).unwrap();
        for forbidden in ["user\\n","agent\\n","lines","before_content","after_content"] {
            assert!(!serialized.contains(forbidden));
        }
        assert_eq!(state(b"\0").delta(&state(b"binary")),(0,0));
        assert_ne!(state(b"").identity(false),state(b"").identity(true));
        assert_eq!(state(b"a\nb").delta(&state(b"a\nb\n")),(1,1));
    }
}
