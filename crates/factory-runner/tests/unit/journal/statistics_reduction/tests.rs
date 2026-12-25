use super::*;
#[test]
fn statistics_parallel_reduction_detects_changed_endpoints_and_retries_without_losing_either_operation() {
    let directory=tempfile::tempdir().unwrap();
    let runner=RunnerId::new();
    let journal=Journal::open(&directory.path().join("journal"),"http://test",runner).unwrap();
    let command:RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1
    })).unwrap();
    let event=|sequence,before:&[u8],after:&[u8]| NativeStatisticEvent {
        sequence,at_ms:sequence,kind:"session.file.boundary".into(),origin:String::new(),
        tool_id:Some(format!("tool-{sequence}")),wait_id:None,file_order:sequence*1000,message_id:None,missing_files:false,
        files:vec![factory_core::statistics_native::NativeStatisticFile {path:"a.rs".into(),
            before:before.into(),after:after.into(),states:None,before_exists:true,after_exists:true,complete:true}],
    };
    let first=event(1,b"user\n",b"user\nfirst\n");
    let second=event(2,b"user\nfirst\n",b"user\nfirst\nsecond\n");
    let stale=prepare(&journal,&command,&[first.clone()]).unwrap();
    measure(&journal,&command,&[second]).unwrap();
    assert!(apply(&journal,&stale).unwrap_err().to_string().contains("endpoints changed"));
    let (events,summaries)=measure(&journal,&command,&[first]).unwrap();
    assert_eq!((events[0].files[0].added,events[0].files[0].removed),(1,0));
    assert_eq!((summaries[0].added,summaries[0].removed),(2,0));
}
