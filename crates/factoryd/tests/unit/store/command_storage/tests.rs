use super::*;

fn example(id: CommandId,project: ProjectId,ticket: TicketId,stream: StreamId,runner: RunnerId) -> RunnerCommand {
    RunnerCommand {
        id,stream_id:stream,runner_id:runner,ownership_epoch:u64::MAX,kind:CommandKind::RunAgent,
        state:CommandState::Accepted,intent_key:Some("INT-42".into()),created_unix_ms:u64::MAX,
        workspace_spec:Some(WorkspaceSpec {
            project_id:project,branch:"work/original".into(),base_branch:"main".into(),
            checkpoint:Some(CheckpointImport {command_id:id,commit:"a".repeat(40),
                bundle_sha256:"b".repeat(64),bundle_bytes:u64::MAX}),
            setup:Some(ProjectSetup {runner_id:runner,repository_source:"factory:managed".into(),
                repository_path:"C:\\source\\λ".into(),service_registration:String::new(),
                harness:Some(serde_json::json!({"instructions":["AGENTS.md","原始\u{0}路径","AGENTS.md"],"mcp":{"servers":{}}}))}),
            target_git:Some(TargetGitPlan {resume:true,commit:true,commit_message:Some("Original\ncommit".into()),
                tag:Some(TargetTag::Named {name:"v1.2.3".into()}),push:true,remote:Some("origin".into())}),
        }),
        agent_spec:Some(AgentSpec {
            factory_handoff:true,user_prompt:Some(String::new()),discussion:true,manual_turn:true,defer_publication:true,
            repo_skills:Some(vec!["same".into(),"same".into(),"other".into()]),
            factory_skills:vec![FactorySkillRef {id:"skill".into(),version:u32::MAX}],
            local_mcps:vec![LocalMcp {id:"mcp".into(),name:"Original MCP".into(),
                command:vec!["tool".into(),"--literal".into(),"{\"original\":true}".into(),String::new()],
                runners:vec![runner,runner],all_runners:true,excluded_runners:vec![runner]}],
            remote_mcps:vec![RemoteMcpRef {id:"remote".into(),name:"Remote MCP".into(),revision:Revision(u64::MAX)}],
            files:vec![PromptFile {name:"original.bin".into(),mime:"application/octet-stream".into(),data:"AP9B".into()}],
            images:vec![PromptImage {name:"original.png".into(),mime:"image/png".into(),data:"AP9B".into()}],
            role:String::new(),review_of:Some(ticket),review_source:Some(id),read_only:false,
            continuation:Some(SessionContinuation {root_command_id:id,previous_command_id:id}),
            prompt:"Original\0λ\\u0000".into(),
            profile:ExecutionProfile {toolchain:"Rust".into(),start_command:"cargo run".into(),
                test_command:"cargo test".into(),provider_id:"provider".into(),model_id:"model".into(),
                context_planning:Some(ContextPlanning {tokenizer:ContextTokenizer::O200kBase,knowledge_tokens:16384})},
        }),
        agent_progress:Some(AgentProgress {session_id:"session".into(),message_id:"message".into(),
            phase:AgentPhase::Finalizing,summary:"Current\0progress λ".into()}),
        result:Some(CommandOutput::Agent {agent:AgentProgress {session_id:"result-session".into(),message_id:"result-message".into(),
            phase:AgentPhase::Succeeded,summary:"Distinct\0result λ".into()}}),
    }
}

fn result_variants(id: CommandId) -> Vec<CommandOutput> {
    vec![
        CommandOutput::TargetGit {git_summary:"Git\0λ".into(),git_succeeded:false},
        CommandOutput::Review {review:ReviewResult {checkpoint:id,target_commit:"a".repeat(40),
            candidate_commit:"b".repeat(40),tree:"c".repeat(40),image:"image".into(),test_exit_code:-3,
            removal:RemovalProof {runtime:RuntimeRef {container_id:"d".repeat(64),started_at:"original".into()},
                daemon_id:"daemon".into(),observed_unix_ms:u64::MAX},log_path:"original.log".into()}},
        CommandOutput::Integration {integration:IntegrationResult {review_command:id,target_branch:"main".into(),
            previous_commit:"a".repeat(40),commit:"b".repeat(40)}},
        CommandOutput::ReviewError {review_error:"Review\0λ".into()},
        CommandOutput::Checkpoint {checkpoint:GitCheckpoint {commit:"a".repeat(40),parent:"b".repeat(40),
            tree:"c".repeat(40),bundle_path:"original.bundle".into(),bundle_sha256:"d".repeat(64),
            bundle_bytes:u64::MAX,manifest_path:"original.manifest".into()}},
        CommandOutput::CheckpointError {checkpoint_error:"Checkpoint\0λ".into()},
        CommandOutput::OpenCode(OpenCodeStatus::NotConfigured),
        CommandOutput::OpenCode(OpenCodeStatus::Ready {version:"1.2.3".into()}),
        CommandOutput::OpenCode(OpenCodeStatus::Unsupported {version:"0.1.0".into()}),
        CommandOutput::OpenCode(OpenCodeStatus::Unavailable),
        CommandOutput::Workspace {workspace:Workspace {path:"C:\\work\\λ".into(),branch:"work".into(),base_commit:"a".repeat(40)}},
        CommandOutput::WorkspaceError {workspace_error:"Workspace\0λ".into()},
        CommandOutput::Agent {agent:AgentProgress {session_id:"session".into(),message_id:"message".into(),
            phase:AgentPhase::Unknown,summary:"Agent\0λ".into()}},
    ]
}

#[test]
fn stateless_command_decoder_preserves_all_result_variants_and_rejects_silently_ignored_fields() {
    let value=example(CommandId::new(),ProjectId::new(),TicketId::new(),StreamId::new(),RunnerId::new());
    for result in result_variants(value.id) {
        let mut command=value.clone();
        command.result=Some(result);
        assert_eq!(legacy(&serde_json::to_string(&command).unwrap()).unwrap(),command);
    }
    for path in ["root","agent","continuation","workspace","checkpoint","result","removal"] {
        let mut command=value.clone();
        if path=="removal" {command.result=Some(result_variants(command.id)[1].clone());}
        let mut raw=serde_json::to_value(&command).unwrap();
        let object=match path {
            "root"=>&mut raw,"agent"=>&mut raw["agent_spec"],"continuation"=>&mut raw["agent_spec"]["continuation"],
            "workspace"=>&mut raw["workspace_spec"],"checkpoint"=>&mut raw["workspace_spec"]["checkpoint"],
            "removal"=>&mut raw["result"]["review"]["removal"],_=>&mut raw["result"],
        };
        object["unmodeled"]=serde_json::json!({"retain":"original"});
        assert!(legacy(&raw.to_string()).is_err(),"path={path}");
    }
}

#[test]
fn stateless_command_enums_have_total_explicit_scalar_mappings() {
    for kind in [CommandKind::CheckOpenCode,CommandKind::PrepareWorkspace,CommandKind::RunAgent,
        CommandKind::Checkpoint,CommandKind::ReviewCheckpoint,CommandKind::IntegrateReview,CommandKind::TargetGit] {
        assert_eq!(read_kind(kind_name(kind)).unwrap(),kind);
        assert_eq!(serde_json::to_value(kind).unwrap().as_str(),Some(kind_name(kind)));
    }
    for state in [CommandState::Pending,CommandState::Accepted,CommandState::Succeeded,CommandState::Failed] {
        assert_eq!(read_state(state_name(state)).unwrap(),state);
        assert_eq!(serde_json::to_value(state).unwrap().as_str(),Some(state_name(state)));
    }
    for phase in [AgentPhase::Starting,AgentPhase::Running,AgentPhase::WaitingInput,AgentPhase::Finalizing,
        AgentPhase::Unknown,AgentPhase::Succeeded,AgentPhase::Failed,AgentPhase::Interrupted] {
        assert_eq!(read_phase(phase_name(phase)).unwrap(),phase);
        assert_eq!(serde_json::to_value(phase).unwrap().as_str(),Some(phase_name(phase)));
    }
    assert!(read_kind("unmodeled").is_err());
    assert!(read_state("unmodeled").is_err());
    assert!(read_phase("unmodeled").is_err());
    for forbidden in ["json","data","prompt","summary"] {assert!(!HEADER.contains(forbidden));}
}

fn legacy_database() -> Connection {
    let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    db.execute_batch("CREATE TABLE projects(id text PRIMARY KEY,logo_digest text);
        CREATE TABLE tickets(id text PRIMARY KEY,execution_command text,status text);
        CREATE TABLE validations(ticket_id text,source_id text,reviewer_id text,retired integer);
        CREATE TABLE deleted_intents(ticket_id text PRIMARY KEY);
        CREATE TABLE ticket_attachments(blob_digest text);
        CREATE TABLE direct_pending_attachments(blob_digest text);
        CREATE TABLE session_prompt_queue_attachments(blob_digest text);
        CREATE TABLE deferred_turn_attachments(blob_digest text);
        CREATE TABLE commands(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
            id text PRIMARY KEY,stream_id text NOT NULL,runner_id text NOT NULL,state text NOT NULL,
            data text NOT NULL CONSTRAINT commands_data_check CHECK(data IS JSON))").unwrap();
    db.execute_batch(include_str!("../../../../postgres/relational_binary.sql")).unwrap();
    db.execute_batch(&super::super::intent_state::lifecycle_sql()).unwrap();
    db
}

// Compile-only without explicit database test permission.
#[test]
fn relational_command_migration_round_trips_all_results_inputs_relationships_and_original_native_nuls() {
    let mut db=legacy_database();
    let project=ProjectId::new();
    let ticket=TicketId::new();
    let stream=StreamId::new();
    let runner=RunnerId::new();
    db.execute("INSERT INTO projects(id) VALUES($1)",[project.to_string()]).unwrap();
    db.execute("INSERT INTO tickets(id) VALUES($1)",[ticket.to_string()]).unwrap();
    let reference=CommandId::new();
    let mut expected=Vec::new();
    let mut reference_value=example(reference,project,ticket,stream,runner);
    reference_value.agent_progress.as_mut().unwrap().summary=format!("Original\0λ{}", "🙂".repeat(1000));
    expected.push(reference_value);
    for result in result_variants(reference) {
        let mut value=example(CommandId::new(),project,ticket,stream,runner);
        value.result=Some(result);
        expected.push(value);
    }
    for _ in 0..20 {
        let mut value=example(CommandId::new(),project,ticket,stream,runner);
        value.agent_spec=None;value.workspace_spec=None;value.agent_progress=None;value.result=None;
        value.kind=CommandKind::CheckOpenCode;value.intent_key=None;
        expected.push(value);
    }
    for value in &expected {
        db.execute("INSERT INTO commands(id,stream_id,runner_id,state,data) VALUES($1,$2,$3,$4,$5)",
            params![value.id.to_string(),stream.to_string(),runner.to_string(),state_name(value.state),
                serde_json::to_string(value).unwrap()]).unwrap();
    }
    let tx=db.transaction().unwrap();
    migrate(&tx).unwrap();
    tx.commit().unwrap();
    {
        let tx=db.read_transaction().unwrap();
        assert_eq!(for_ids(&tx,&expected.iter().map(|value|value.id).collect::<Vec<_>>()).unwrap(),expected);
        assert_eq!(for_ids(&tx,&[expected[2].id,expected[0].id,expected[2].id]).unwrap(),
            vec![expected[2].clone(),expected[0].clone(),expected[2].clone()]);
        assert!(matches!(load(&tx,CommandId::new()),Err(StoreError::NotFound)));
        let metadata=list_for_ids(&tx,&[expected[0].id]).unwrap().pop().unwrap();
        let agent=metadata.agent_spec.as_ref().unwrap();
        assert!(agent.prompt.is_empty());
        assert!(agent.files.is_empty() && agent.images.is_empty() && agent.local_mcps.is_empty());
        assert!(agent.profile.toolchain.is_empty() && agent.profile.start_command.is_empty()
            && agent.profile.test_command.is_empty());
        assert_eq!(agent.profile.provider_id,expected[0].agent_spec.as_ref().unwrap().profile.provider_id);
        assert_eq!(metadata.ownership_epoch,u64::MAX);
        assert_eq!(metadata.created_unix_ms,u64::MAX);
        let preview=&metadata.agent_progress.as_ref().unwrap().summary;
        assert_eq!(preview.chars().count(),160);
        assert!(preview.ends_with('…') && preview.starts_with("Original\0λ"));
        assert!(metadata.workspace_spec.as_ref().unwrap().target_git.as_ref().unwrap().commit_message.is_none());
        assert!(metadata.workspace_spec.as_ref().unwrap().setup.as_ref().unwrap().harness.is_none());
        assert!(serde_json::to_vec(&metadata).unwrap().len()<8_000);
        assert_eq!(load(&tx,expected[0].id).unwrap(),expected[0],"List reads must not change originals");
    }
    let legacy_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
        WHERE table_schema=current_schema() AND table_name='commands'
            AND column_name IN ('data','archive_metadata','desktop_metadata','input_hashes')",[],|row|row.get(0)).unwrap();
    assert_eq!(legacy_columns,0);
    let blobs:u64=db.query_row("SELECT count(*) FROM input_blobs",[],|row|row.get(0)).unwrap();
    assert_eq!(blobs,1,"Ordered image/file owners share the original binary, not serialized input documents");
    {
        let tx=db.transaction().unwrap();
        let mut observed=expected[0].clone();
        observed.agent_spec=None;
        observed.workspace_spec=None;
        observed.result=None;
        observed.agent_progress.as_mut().unwrap().summary="New\0observation".into();
        save_observation(&tx,&observed).unwrap();
        let stored=load(&tx,observed.id).unwrap();
        assert_eq!(stored.agent_spec,expected[0].agent_spec);
        assert_eq!(stored.workspace_spec,expected[0].workspace_spec);
        assert_eq!(stored.result,expected[0].result);
        assert_eq!(stored.agent_progress,observed.agent_progress);
        let mut stale=observed.clone();
        stale.ownership_epoch=0;
        assert!(matches!(save_observation(&tx,&stale),Err(StoreError::WorkConflict)));
        let mut completed=stored;
        completed.state=CommandState::Failed;
        completed.result=Some(CommandOutput::WorkspaceError {workspace_error:"Original\0failure".into()});
        save_result(&tx,&completed).unwrap();
        assert_eq!(load(&tx,completed.id).unwrap(),completed);
        tx.commit().unwrap();
    }
    let mut changed=expected[0].clone();
    changed.agent_spec.as_mut().unwrap().repo_skills=None;
    changed.agent_spec.as_mut().unwrap().local_mcps.clear();
    changed.agent_spec.as_mut().unwrap().remote_mcps.clear();
    changed.agent_spec.as_mut().unwrap().files.clear();
    changed.agent_spec.as_mut().unwrap().images.clear();
    changed.workspace_spec=None;changed.result=None;changed.agent_progress=None;
    let tx=db.transaction().unwrap();
    save(&tx,&changed).unwrap();
    assert_eq!(load(&tx,changed.id).unwrap(),changed);
    assert_eq!(load(&tx,expected[1].id).unwrap(),expected[1]);
    tx.commit().unwrap();
}

#[test]
fn relational_command_migration_rolls_back_unmodeled_fields_or_identity_mismatch() {
    for mismatch in [false,true] {
        let mut db=legacy_database();
        let value=example(CommandId::new(),ProjectId::new(),TicketId::new(),StreamId::new(),RunnerId::new());
        let mut raw=serde_json::to_value(&value).unwrap();
        if mismatch {raw["runner_id"]=serde_json::json!(RunnerId::new());}
        else {raw["agent_spec"]["unmodeled"]=serde_json::json!({"retain":"original"});}
        let original=raw.to_string();
        db.execute("INSERT INTO commands(id,stream_id,runner_id,state,data) VALUES($1,$2,$3,$4,$5)",
            params![value.id.to_string(),value.stream_id.to_string(),value.runner_id.to_string(),state_name(value.state),original]).unwrap();
        {
            let tx=db.transaction().unwrap();
            assert!(migrate(&tx).is_err());
        }
        let restored:String=db.query_row("SELECT data FROM commands WHERE id=$1",[value.id.to_string()],|row|row.get(0)).unwrap();
        assert_eq!(restored,original);
    }
}
