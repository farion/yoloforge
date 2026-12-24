use super::*;
use factory_protocol::intent_history::{self, ComposerMode, Input, InputPage, InputReceipt, SubmitInput};
use base64::Engine as _;

/// All mutations share the Store's writer transaction with command admission,
/// completion and scheduler transitions. A stale UI never chooses the owner.
impl Store {
    pub fn submit_intent_input(&self, id: TicketId, body: SubmitInput, supported:&[RunnerId]) -> Result<InputReceipt> {
        let result = self.mutate::<bool>(body.request_id, &format!("intent.input/{id}"), &body, |tx| {
            let ticket = super::relational::load_ticket(tx, id)?;
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM deleted_intents WHERE ticket_id=$1)",
                [id.to_string()],|r|r.get::<_,bool>(0))? {return Err(StoreError::WorkConflict);}
            let input = PromptSession {request_id:body.request_id,prompt:body.prompt.clone(),images:body.images.clone(),files:body.files.clone()};
            super::manual_sessions::validate_prompt(&input)?;
            if !matches!(body.delivery, PromptDelivery::Steer | PromptDelivery::Interrupt) {
                return Err(StoreError::Invalid("Intent input requires next-step or explicit interrupt delivery"));
            }
            let command = ticket.execution_command.map(|c|super::command_storage::load(tx,c)).transpose()?
                .filter(|c|c.kind==CommandKind::RunAgent && is_implementer(c));
            // Even a Pending command may already be in the Runner's hands.
            // Never mutate its input snapshot after queueing: use its inbox.
            let sealed=if let Some(c)=&command {tx.query_row("SELECT EXISTS(SELECT 1 FROM session_prompt_queue_seals WHERE command_id=$1)",
                [c.id.to_string()],|r|r.get::<_,bool>(0))?}else{false};
            let plan=intent_history::admission(ticket.status,command.as_ref().map(|c|c.state),sealed);
            if plan==intent_history::Admission::Reject {return Err(StoreError::WorkConflict);}
            if body.delivery==PromptDelivery::Interrupt && (intent_history::composer_mode(ticket.status)!=ComposerMode::Interject
                || command.as_ref().is_none_or(|c|c.state!=CommandState::Accepted)) {
                return Err(StoreError::WorkConflict);
            }
            let active = command.as_ref().filter(|_|plan==intent_history::Admission::Inbox);
            if let Some(command)=active {
                if !supported.contains(&command.runner_id) {
                    return Err(StoreError::Invalid("Runner does not support next-model-step prompt delivery"));
                }
                let owner=super::work::stream(tx,command.stream_id)?;
                if owner.runner_id!=command.runner_id || owner.ownership_epoch!=command.ownership_epoch {
                    return Err(StoreError::WorkConflict);
                }
                if command.agent_spec.as_ref().is_none_or(|s|!s.discussion) {
                    super::agent_handoff::supersede_for_native_input(tx,command.session_root())?;
                }
            }
            let sequence=super::workflow_storage::insert_prompt(tx,active.map(|c|c.id),&input,None)?;
            super::statistics::user_prompt(tx,body.request_id,"intent",&id.to_string())?;
            let accepted_unix_ms=super::super::unix_ms();
            tx.execute("INSERT INTO intent_inputs(sequence,ticket_id,accepted_ms) VALUES($1,$2,$3)",
                params![sequence,id.to_string(),accepted_unix_ms])?;
            if let Some(command)=active {
                tx.execute("INSERT INTO intent_input_runs(sequence,command_id,initial_input) VALUES($1,$2,false)",
                    params![sequence,command.id.to_string()])?;
                tx.execute("INSERT INTO session_prompt_deliveries(sequence,operation_id,requested) VALUES($1,$2,$3)",
                    params![sequence,body.request_id.to_string(),if body.delivery==PromptDelivery::Interrupt {"interrupt"} else {"steer"}])?;
                tx.wake_runner_on_commit(command.runner_id);
            }
            event(tx,"intent.input_accepted",id.to_string(),&sequence.to_string())?;
            Ok(true)
        });
        result?;
        self.wake_scheduler();
        // The immutable request journal owns idempotency, while the normalized
        // inbox owns receipt data. Do not duplicate the requirement or timestamps
        // into another request document.
        let db=self.0.read().map_err(|_|StoreError::Internal)?;
        let (sequence,accepted_unix_ms)=db.query_row("SELECT i.sequence,i.accepted_ms FROM intent_inputs i
            JOIN session_prompt_queue q ON q.sequence=i.sequence WHERE i.ticket_id=$1 AND q.request_id=$2",
            params![id.to_string(),body.request_id.to_string()],|r|Ok((r.get(0)?,r.get(1)?)))?;
        Ok(InputReceipt {sequence,request_id:body.request_id,ticket_id:id,accepted_unix_ms})
    }

    pub fn intent_inputs(&self, id: TicketId, before: Option<u64>) -> Result<InputPage> {
        if before.is_some_and(|v|v>i64::MAX as u64) {return Err(StoreError::Invalid("Invalid input cursor"));}
        let mut db=self.0.read().map_err(|_|StoreError::Internal)?;
        let db=db.read_transaction()?;
        let mut query=db.prepare("SELECT i.sequence,q.request_id,q.command_id,i.accepted_ms,i.delivered_ms,i.processed_ms,q.prompt_utf8
            FROM intent_inputs i JOIN session_prompt_queue q ON q.sequence=i.sequence
            WHERE i.ticket_id=$1 AND i.sequence<$2 ORDER BY i.sequence DESC LIMIT 26")?;
        let mut entries=query.query_map(params![id.to_string(),before.unwrap_or(i64::MAX as u64)],|r| {
            let request: String=r.get(1)?;
            let command: Option<String>=r.get(2)?;
            Ok(Input {sequence:r.get(0)?,request_id:request.parse().map_err(|_|pg::Error::Conversion)?,
                command_id:command.map(|s|s.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
                accepted_unix_ms:r.get(3)?,delivered_unix_ms:r.get(4)?,processed_unix_ms:r.get(5)?,
                prompt:String::from_utf8(r.get(6)?).map_err(|_|pg::Error::Conversion)?,attachments:vec![],images:vec![]})
        })?.collect::<pg::Result<Vec<_>>>()?;
        let next_before=if entries.len()>25 {entries.pop();entries.last().map(|e|e.sequence)} else {None};
        if !entries.is_empty() {
            let sequences=entries.iter().map(|i|i.sequence.to_string()).collect::<Vec<_>>();
            let mut query=db.prepare("SELECT a.sequence,a.kind,a.name,a.mime,b.content FROM session_prompt_queue_attachments a
                LEFT JOIN input_blobs b ON b.digest=a.blob_digest AND a.kind='image'
                WHERE a.sequence=ANY($1::text[]::bigint[]) ORDER BY a.sequence,a.kind,a.position")?;
            for row in query.query_map([sequences],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,
                r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<Vec<u8>>>(4)?)))? {
                let (sequence,kind,name,mime,bytes)=row?;
                if let Some(input)=entries.iter_mut().find(|i|i.sequence==sequence) {
                    history_attachment(input,&kind,name,mime,bytes)?;
                }
            }
        }
        drop(query);
        db.commit()?;
        Ok(InputPage {entries,next_before})
    }
}

fn history_attachment(input:&mut Input,kind:&str,name:String,mime:String,bytes:Option<Vec<u8>>)->Result<()> {
    if kind=="image" {
        input.images.push(PromptImage {name,mime,data:base64::engine::general_purpose::STANDARD.encode(bytes.ok_or(StoreError::Internal)?)});
    } else {input.attachments.push(name);}
    Ok(())
}

#[test]
fn stateless_history_attachment_keeps_images_instead_of_reducing_them_to_names() {
    let mut input:Input=serde_json::from_value(serde_json::json!({"sequence":1,"request_id":RequestId::new(),
        "command_id":null,"accepted_unix_ms":1,"delivered_unix_ms":null,"processed_unix_ms":null,
        "prompt":"More candidates","attachments":[]})).unwrap();
    history_attachment(&mut input,"image","clipboard.png".into(),"image/png".into(),Some(b"image".to_vec())).unwrap();
    history_attachment(&mut input,"file","notes.txt".into(),"text/plain".into(),None).unwrap();
    assert_eq!(input.images,vec![PromptImage {name:"clipboard.png".into(),mime:"image/png".into(),data:"aW1hZ2U=".into()}]);
    assert_eq!(input.attachments,vec!["notes.txt"]);
    assert!(history_attachment(&mut input,"image","broken.png".into(),"image/png".into(),None).is_err());
}

pub(super) fn bind_initial(tx: &Transaction<'_>, ticket: TicketId, command: &mut RunnerCommand) -> Result<bool> {
    let rows=tx.prepare("SELECT q.sequence,q.request_id,q.prompt_utf8,i.accepted_ms FROM intent_inputs i
        JOIN session_prompt_queue q ON q.sequence=i.sequence LEFT JOIN commands c ON c.id=q.command_id
        WHERE i.ticket_id=$1 AND i.processed_ms IS NULL AND (q.command_id IS NULL OR c.state IN ('succeeded','failed'))
          AND NOT EXISTS(SELECT 1 FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$2)
          AND NOT EXISTS(SELECT 1 FROM session_prompt_deliveries d WHERE d.sequence=i.sequence AND d.actual='cancelled')
        ORDER BY q.sequence")?
        .query_map(params![ticket.to_string(),command.id.to_string()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,r.get::<_,Vec<u8>>(2)?,r.get::<_,u64>(3)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let changed = !rows.is_empty();
    for (sequence,request,text,at) in rows {
        let input=super::workflow_storage::load_queued_prompt(tx,Some((sequence,request,text)))?.ok_or(StoreError::Internal)?;
        let spec=command.agent_spec.as_mut().ok_or(StoreError::Internal)?;
        spec.user_prompt.get_or_insert_with(||spec.prompt.clone());
        spec.prompt.push_str(&format!("\n\nAdditional Intent requirement ({at}):\n{}",input.input.prompt));
        spec.images.extend(input.input.images);
        spec.files.extend(input.input.files);
        tx.execute("UPDATE session_prompt_queue SET command_id=$1 WHERE sequence=$2 AND command_id IS NULL",
            params![command.id.to_string(),sequence])?;
        tx.execute("INSERT INTO intent_input_runs(sequence,command_id,initial_input) VALUES($1,$2,true)",
            params![sequence,command.id.to_string()])?;
    }
    Ok(changed)
}

fn receipt_progress(command: &RunnerCommand) -> (bool, bool) {
    let completed=implementation_complete(command);
    let started=command.state!=CommandState::Pending && command.agent_progress.as_ref().is_some_and(|p|
        matches!(p.phase,AgentPhase::Running|AgentPhase::WaitingInput|AgentPhase::Succeeded));
    (started || completed,completed)
}

pub(super) fn observe(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    let (delivered,processed)=receipt_progress(command);
    if delivered {
        tx.execute("UPDATE intent_inputs i SET delivered_ms=COALESCE(delivered_ms,$2)
            FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$1 AND r.initial_input",
            params![command.id.to_string(),super::super::unix_ms()])?;
    }
    if processed {
        tx.execute("UPDATE intent_inputs i SET processed_ms=COALESCE(processed_ms,$2)
            FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$1 AND i.delivered_ms IS NOT NULL",
            params![command.id.to_string(),super::super::unix_ms()])?;
    }
    Ok(())
}

pub(super) fn review_ready(tx: &Connection, command: CommandId) -> Result<bool> {
    Ok(!tx.query_row("SELECT EXISTS(SELECT 1 FROM intent_inputs i
        WHERE (EXISTS(SELECT 1 FROM intent_input_commands own WHERE own.command_id=$1 AND own.ticket_id=i.ticket_id)
            OR EXISTS(SELECT 1 FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$1))
          AND i.processed_ms IS NULL
          AND NOT EXISTS(SELECT 1 FROM session_prompt_deliveries d WHERE d.sequence=i.sequence AND d.actual='cancelled'))",
        [command.to_string()],|r|r.get::<_,bool>(0))?)
}

pub(super) fn requirements(tx:&Connection,command:CommandId)->Result<serde_json::Value> {
    let rows=tx.prepare("SELECT i.accepted_ms,q.prompt_utf8 FROM intent_inputs i
        JOIN session_prompt_queue q ON q.sequence=i.sequence
        WHERE EXISTS(SELECT 1 FROM intent_input_commands own WHERE own.command_id=$1 AND own.ticket_id=i.ticket_id)
          AND NOT EXISTS(SELECT 1 FROM session_prompt_deliveries d WHERE d.sequence=i.sequence AND d.actual='cancelled')
        ORDER BY i.sequence")?
        .query_map([command.to_string()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,Vec<u8>>(1)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let requirements=rows.into_iter().map(|(at,bytes)|{
        let prompt=String::from_utf8(bytes).map_err(|_|StoreError::Internal)?;
        Ok(serde_json::json!({"accepted_unix_ms":at,"user":prompt}))
    }).collect::<Result<Vec<_>>>()?;
    Ok(serde_json::Value::Array(requirements))
}

#[cfg(test)]
mod tests {
    use crate::store::structured_storage::event_replay::check_original;
    #[test]
    fn stateless_intent_inputs_share_the_writer_and_never_rewrite_a_dispatched_prompt() {
        let source=include_str!("intent_inputs.rs");
        let admission=source.split("pub fn submit_intent_input(").nth(1).unwrap().split("pub fn intent_inputs(").next().unwrap();
        assert!(admission.contains("self.mutate::<bool>"));
        assert!(admission.contains("intent_history::admission("));
        assert!(!admission.contains("save_command("));
        assert!(!admission.contains("ManualHeld"));
        let schema=include_str!("../../postgres/167_intent_inputs.sql");
        assert!(schema.contains("PRIMARY KEY(sequence,command_id)"));
        assert!(schema.contains("processed_ms IS NULL OR delivered_ms IS NOT NULL"));
        assert!(!schema.contains("prompt_utf8"),"Input bytes have only one canonical owner");
    }

    #[test]
    fn stateless_initial_and_deferred_inputs_bind_after_command_insert_before_publication() {
        let work=include_str!("work.rs");
        let start=work.split("pub(super) fn queue_command(").nth(1).unwrap().split("pub fn pending(").next().unwrap();
        let insert=start.find("command_storage::insert").unwrap();
        let bind=start.find("intent_inputs::bind_initial").unwrap();
        let save=start.find("command_storage::save").unwrap();
        let publish=start.find("\"command.created\"").unwrap();
        assert!(insert<bind && bind<save && save<publish,
            "Persist the FK parent, bind requirements, save the full input, then publish the command");
        assert_eq!(work.matches("intent_inputs::bind_initial").count(),1);
        assert!(!include_str!("manual_sessions.rs").contains("intent_inputs::bind_initial"),
            "Deferred turns must use the same FK-safe command admission");
        assert!(start.contains("!s.read_only || s.discussion"),"Messages accepted before discussion startup must be consumed by that discussion");
        let deferred=include_str!("manual_sessions.rs").split("pub(super) fn advance_deferred(")
            .nth(1).unwrap().split("impl Store").next().unwrap();
        assert!(deferred.contains("Store::queue_command(tx, &mut owner, &mut command)"));
        let schema=include_str!("../../postgres/001_initial.sql");
        assert!(schema.contains("ALTER TABLE session_prompt_queue ADD FOREIGN KEY (command_id) REFERENCES commands(id) ON DELETE CASCADE DEFERRABLE INITIALLY IMMEDIATE;"),
            "The fix must respect immediate foreign keys, not weaken their enforcement");
    }

    #[test]
    fn stateless_input_receipts_do_not_mark_delivery_or_admission_as_processed() {
        let source=include_str!("intent_inputs.rs");
        let observe=source.split("pub(super) fn observe(").nth(1).unwrap().split("pub(super) fn review_ready(").next().unwrap();
        let success=observe.find("if processed {").unwrap();
        assert!(observe.find("SET processed_ms").unwrap()>success);
        assert!(observe.contains("i.delivered_ms IS NOT NULL"));
        let work=include_str!("work.rs");
        let complete=work.split("super::command_storage::save_result(tx,&value)?;").nth(1).unwrap();
        assert!(complete.find("intent_inputs::observe").unwrap()<complete.find("validation::completed").unwrap());
        let review=source.split("pub(super) fn review_ready(").nth(1).unwrap().split("pub(super) fn requirements(").next().unwrap();
        assert!(review.contains("intent_input_commands"));
        assert!(review.contains("i.processed_ms IS NULL"));
        for consumer in [include_str!("agent_handoff.rs"),include_str!("validation.rs"),include_str!("manual_sessions.rs")] {
            assert!(consumer.contains("intent_inputs::review_ready"));
        }
    }

    #[test]
    fn stateless_recovery_keeps_input_identity_and_request_replay_uses_supported_relational_contracts() {
        let source=include_str!("intent_inputs.rs");
        let bind=source.split("pub(super) fn bind_initial(").nth(1).unwrap().split("pub(super) fn observe(").next().unwrap();
        assert!(bind.contains("c.state IN ('succeeded','failed')"));
        assert!(bind.contains("q.command_id IS NULL"));
        assert!(bind.contains("INSERT INTO intent_input_runs"));
        assert!(bind.contains("WHERE sequence=$2 AND command_id IS NULL"),"Recovery must retain original source provenance");
        check_original(Some(("intent.input_accepted","ticket")),"ticket",&serde_json::json!("12")).unwrap();
        check_original(Some(("session.followup_pending","ticket")),"ticket",&serde_json::json!(true)).unwrap();
        check_original(None,"request",&serde_json::json!(true)).unwrap();
    }

    #[test]
    fn stateless_receipt_policy_requires_a_successful_turn_result_not_admission_or_snapshot() {
        use super::*;
        let mut command=RunnerCommand {
            id:CommandId::new(),stream_id:StreamId::new(),runner_id:RunnerId::new(),
            ownership_epoch:1,kind:CommandKind::RunAgent,state:CommandState::Pending,result:None,
            intent_key:None,workspace_spec:None,agent_spec:None,agent_progress:None,created_unix_ms:1,
        };
        assert_eq!(receipt_progress(&command),(false,false));
        command.state=CommandState::Accepted;
        assert_eq!(receipt_progress(&command),(false,false));
        let mut agent=AgentProgress {session_id:"native".into(),message_id:"input".into(),
            phase:AgentPhase::Running,summary:String::new()};
        command.agent_progress=Some(agent.clone());
        assert_eq!(receipt_progress(&command),(true,false));
        agent.phase=AgentPhase::WaitingInput;
        command.agent_progress=Some(agent.clone());
        assert_eq!(receipt_progress(&command),(true,false));
        for state in [CommandState::Accepted,CommandState::Failed,CommandState::Succeeded] {
            command.state=state;
            agent.phase=AgentPhase::Succeeded;
            agent.summary=format!("{PUBLICATION_PREPARED_PREFIX}\n{SESSION_STOPPED_PREFIX}");
            command.result=Some(CommandOutput::Agent {agent:agent.clone()});
            assert!(!receipt_progress(&command).1,"Interrupted snapshots must retain requirements for recovery");
        }
        command.state=CommandState::Succeeded;
        agent.summary=format!("{PUBLICATION_PREPARED_PREFIX}\nFinished");
        command.result=Some(CommandOutput::Agent {agent:agent.clone()});
        assert_eq!(receipt_progress(&command),(true,true));
        command.state=CommandState::Failed;
        assert!(!receipt_progress(&command).1);
    }
}
