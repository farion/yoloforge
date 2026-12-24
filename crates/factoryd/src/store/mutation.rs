//! Database-independent ordering for authorized, replayable mutations.
use super::*;

pub(super) fn fingerprint(operation: &str, body: &impl Serialize) -> Result<String> {
    let mut hash=Sha256::new();
    hash.update(operation.as_bytes());
    hash.update([0]);
    hash.update(serde_json::to_vec(body)?);
    Ok(format!("{:x}",hash.finalize()))
}

pub(super) fn apply<T: Serialize + DeserializeOwned>(
    authorize: impl FnOnce() -> Result<()>,
    replay: impl FnOnce() -> Result<Option<serde_json::Value>>,
    change: impl FnOnce() -> Result<T>,
    remember: impl FnOnce(&T) -> Result<()>,
) -> Result<T> {
    authorize()?;
    if let Some(response)=replay()? {return Ok(serde_json::from_value(response)?);}
    let response=change()?;
    remember(&response)?;
    Ok(response)
}

pub(super) fn receipt_matches(stored: &str, expected: &str, legacy: Option<&str>, legacy_wire: bool) -> Result<()> {
    if stored!=expected && !(legacy_wire && legacy==Some(stored)) {return Err(StoreError::RequestConflict);}
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell,collections::BTreeMap,sync::{Arc,Mutex}};
    use serde_json::{json,Value};

    #[derive(Clone,Default)]
    struct State {allowed: bool, revision:u64, events:usize, receipts:BTreeMap<String,(String,Value)>}

    fn run(store: &Mutex<State>, id: &str, expected: u64, body: &Value, fail: bool) -> Result<u64> {
        let mut committed=store.lock().unwrap();
        let tx=RefCell::new(committed.clone());
        let fingerprint=fingerprint("chat.admin/project/root",body)?;
        let result=apply(
            || if tx.borrow().allowed {Ok(())} else {Err(StoreError::Forbidden("Grant revoked"))},
            || tx.borrow().receipts.get(id).map(|(stored,value)|{
                receipt_matches(stored,&fingerprint,None,false)?;
                Ok(value.clone())
            }).transpose(),
            || {
                let mut tx=tx.borrow_mut();
                if tx.revision!=expected {return Err(StoreError::RevisionConflict(Revision(tx.revision)));}
                tx.revision+=1;
                tx.events+=1;
                if fail {return Err(StoreError::WorkConflict);}
                Ok(tx.revision)
            },
            |result| {tx.borrow_mut().receipts.insert(id.into(),(fingerprint.clone(),json!(result)));Ok(())},
        );
        if result.is_ok() {*committed=tx.into_inner();}
        result
    }

    #[test]
    fn stateless_chat_admin_receipts_replay_once_reject_changed_input_and_obey_revocation() {
        let state=Mutex::new(State {allowed:true,..State::default()});
        let body=json!({"request_id":"one","expected_revision":0,"action":"retry_transition"});
        assert_eq!(run(&state,"one",0,&body,false).unwrap(),1);
        assert_eq!(run(&state,"one",0,&body,false).unwrap(),1);
        assert_eq!(state.lock().unwrap().events,1);
        assert!(matches!(run(&state,"one",0,&json!({"different":true}),false),Err(StoreError::RequestConflict)));
        state.lock().unwrap().allowed=false;
        assert!(matches!(run(&state,"one",0,&body,false),Err(StoreError::Forbidden(_))));
        assert_eq!(state.lock().unwrap().events,1);
    }

    #[test]
    fn stateless_chat_admin_concurrent_revisions_commit_exactly_one_and_failures_leave_no_partial_change() {
        let state=Arc::new(Mutex::new(State {allowed:true,..State::default()}));
        assert!(run(&state,"failed",0,&json!({"request":"failed"}),true).is_err());
        {let state=state.lock().unwrap();assert_eq!(state.revision,0);assert_eq!(state.events,0);assert!(state.receipts.is_empty());}
        let threads=(0..8).map(|id|{
            let state=state.clone();
            std::thread::spawn(move ||run(&state,&id.to_string(),0,&json!({"request":id}),false))
        }).collect::<Vec<_>>();
        let results=threads.into_iter().map(|t|t.join().unwrap()).collect::<Vec<_>>();
        assert_eq!(results.iter().filter(|r|r.is_ok()).count(),1);
        assert_eq!(results.iter().filter(|r|matches!(r,Err(StoreError::RevisionConflict(Revision(1))))).count(),7);
        let state=state.lock().unwrap();
        assert_eq!(state.revision,1);assert_eq!(state.events,1);assert_eq!(state.receipts.len(),1);
    }

    #[test]
    fn stateless_chat_admin_concurrent_duplicate_delivery_executes_only_once() {
        let state=Arc::new(Mutex::new(State {allowed:true,..State::default()}));
        let threads=(0..8).map(|_|{
            let state=state.clone();
            std::thread::spawn(move ||run(&state,"same",0,&json!({"request":"same","expected_revision":0}),false))
        }).collect::<Vec<_>>();
        for thread in threads {assert_eq!(thread.join().unwrap().unwrap(),1);}
        let state=state.lock().unwrap();
        assert_eq!(state.events,1);assert_eq!(state.receipts.len(),1);
    }
}
