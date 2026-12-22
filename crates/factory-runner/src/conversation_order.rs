//! Background repair of legacy archives. No view request invokes this work.
use crate::{Args,journal::Journal};
use anyhow::{Context,Result};
use factory_core::{RegistrationId,conversation_order::{ArchiveOrderRepair as Repair,ArchiveOrderReport as Report}};
use factory_opencode::OpenCodeClient;
use factory_protocol::client::FactoryClient;
use std::collections::BTreeMap;

fn captured_positions(messages:&[serde_json::Value])->Result<(BTreeMap<String,u64>,bool)> {
    let mut positions=BTreeMap::new();
    let mut captured=false;
    for (index,message) in messages.iter().enumerate() {
        if message["type"]==factory_core::PUBLICATION_ARCHIVE_TYPE {continue;}
        let Some(id)=message["id"].as_str() else {continue;};
        let mut original=message.clone();
        let native=factory_core::conversation_order::unwrap(&mut original).map_err(anyhow::Error::msg)?;
        captured|=native.is_none();
        positions.insert(id.to_owned(),native.unwrap_or(index as u64));
    }
    // Never mix native log sequences with ordinal offsets from an old capture.
    if captured {
        positions=messages.iter().enumerate().filter(|(_,m)|m["type"]!=factory_core::PUBLICATION_ARCHIVE_TYPE)
            .filter_map(|(i,m)|m["id"].as_str().map(|id|(id.to_owned(),i as u64))).collect();
    }
    Ok((positions,captured))
}

async fn observe(path:&std::path::Path,args:&Args,job:&Repair)->Result<Report> {
    let mut positions=BTreeMap::new();
    if !job.message_ids.is_empty() {
        let client=OpenCodeClient::from_registration(args.opencode_registration.as_ref().context("Native order registration missing")?)?;
        if let Some(native)=client.message_positions(&job.session_id,&job.message_ids).await? {positions=native;}
        if positions.len()!=job.message_ids.len() {
            anyhow::ensure!(positions.is_empty(),"Native order source no longer contains every requested message");
            let captured=tokio::task::block_in_place(||->Result<_> {
                let journal=Journal::open(path,&args.server,args.id)?;
                let mut command=Some(job.command_id);
                let mut visited=std::collections::BTreeSet::new();
                while let Some(id)=command {
                    anyhow::ensure!(visited.insert(id),"Repeated ordered archive continuation");
                    if journal.has_conversation_archive(id) {
                        for session in journal.conversation_archive(id)? {
                            let Some(batch)=session.archive.pending.filter(|batch|batch.session_id==job.session_id) else {continue;};
                            let (positions,captured)=captured_positions(&batch.messages)?;
                            if job.message_ids.iter().all(|id|positions.contains_key(id)) {return Ok((positions,captured));}
                        }
                    }
                    command=journal.record(id)?.and_then(|record|record.command.agent_spec)
                        .and_then(|spec|spec.continuation).map(|previous|previous.previous_command_id);
                }
                anyhow::bail!("Complete ordered capture does not contain every requested message")
            })
                .context("Native session and complete local ordered capture are unavailable")?;
            let (mut captured,captured_order)=captured;
            positions=job.message_ids.iter().filter_map(|id|captured.remove(id).map(|pos|(id.clone(),pos))).collect();
            anyhow::ensure!(positions.len()==job.message_ids.len(),"Complete ordered capture does not contain every requested message");
            return Ok(Report {session_id:job.session_id.clone(),positions,captured_order,error:None});
        }
    }
    Ok(Report {session_id:job.session_id.clone(),positions,captured_order:false,error:None})
}

pub(crate) async fn step(factory:&FactoryClient,path:&std::path::Path,args:&Args,registration:RegistrationId)->Result<()> {
    let Some(job)=factory.pending_archive_order(args.id,registration).await? else {return Ok(());};
    let report=match observe(path,args,&job).await {
        Ok(report)=>report,
        Err(error)=>{
            eprintln!("Conversation order source unavailable for {}: {error:#}",job.session_id);
            Report {session_id:job.session_id.clone(),positions:BTreeMap::new(),
                captured_order:false,error:Some(format!("{error:#}").chars().take(4000).collect())}
        },
    };
    anyhow::ensure!(factory.report_archive_order(args.id,registration,job.command_id,&report).await?,
        "Native order receipt missing");
    Ok(())
}

#[test]
fn legacy_complete_capture_restores_order_without_consulting_clocks_or_revision_sequences() {
    let messages=vec![
        serde_json::json!({"id":"old","time":{"created":999}}),
        serde_json::json!({"id":"tool","content":[{"type":"tool","state":{"status":"completed"}}]}),
        serde_json::json!({"id":"new","time":{"created":1}}),
        serde_json::json!({"id":"answer","time":null}),
    ];
    let (positions,captured)=captured_positions(&messages).unwrap();
    assert!(captured);
    assert_eq!([positions["old"],positions["tool"],positions["new"],positions["answer"]],[0,1,2,3]);
    let mut native=messages;
    for (i,message) in native.iter_mut().enumerate() {factory_core::conversation_order::wrap(message,10+i as u64*7);}
    let (positions,captured)=captured_positions(&native).unwrap();
    assert!(!captured);
    assert_eq!(positions["new"],24);
}
