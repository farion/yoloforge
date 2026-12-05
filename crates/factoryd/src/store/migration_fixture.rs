//! Integration-test fixture construction; never used by Store::initialize.
//! Starts empty at schema 60, inserts originals and runs only migrations <=73.
use super::*;

pub fn legacy_project_command(
    db: &mut Connection, version: u32, setup: Option<ProjectSetup>,
) -> (Project, RunnerCommand) {
    assert!(matches!(version,72|73));
    assert!(std::env::var_os("TEST_DATABASE_URL").is_some(),"isolated test database required");
    let tx=db.transaction().unwrap();
    for sql in [
        include_str!("../../postgres/001_initial.sql"),
        include_str!("../../postgres/061_read_indexes.sql"),
        include_str!("../../postgres/062_scheduler_indexes.sql"),
        include_str!("../../postgres/063_snapshot_metadata.sql"),
        include_str!("../../postgres/064_snapshot_reads.sql"),
        include_str!("../../postgres/065_idle_memory_index.sql"),
        include_str!("../../postgres/066_input_purges.sql"),
        include_str!("../../postgres/067_intent_titles.sql"),
        include_str!("../../postgres/068_intent_archive.sql"),
        include_str!("../../postgres/069_archive_unicode.sql"),
        include_str!("../../postgres/070_hot_path_metadata.sql"),
    ] {tx.execute_batch(sql).unwrap();}
    let runner=setup.as_ref().map(|s|s.runner_id).unwrap_or_else(RunnerId::new);
    let project=Project {
        id:ProjectId::new(),revision:Revision(1),key:"LEGACY".into(),name:"Original project".into(),
        repository:"/repo".into(),base_branch:"main".into(),created_unix_ms:1,
        profile:ExecutionProfile::default(),deleted:false,max_sessions:2,paused:false,
        logo:None,runner_mapping:None,setup:setup.clone(),runner_bindings:Default::default(),
        mirrors:Default::default(),
    };
    let stream=Workstream {
        id:StreamId::new(),project_id:project.id,revision:Revision(1),goal:"Original migration".into(),
        runner_id:runner,ownership_epoch:1,branch:"factory/legacy".into(),
        status:StreamState::Running,created_unix_ms:1,checkpoint:None,ticket_ids:vec![],
    };
    let command=RunnerCommand {
        id:CommandId::new(),stream_id:stream.id,runner_id:runner,intent_key:None,ownership_epoch:1,
        kind:if setup.is_some() {CommandKind::PrepareWorkspace}else{CommandKind::CheckOpenCode},
        state:CommandState::Pending,result:None,
        workspace_spec:setup.map(|setup|WorkspaceSpec {
            target_git:None,setup:Some(setup),checkpoint:None,project_id:project.id,
            branch:stream.branch.clone(),base_branch:project.base_branch.clone(),
        }),agent_spec:None,agent_progress:None,created_unix_ms:1,
    };
    tx.execute("INSERT INTO projects(id,data) VALUES($1,$2)",
        params![project.id.to_string(),serde_json::to_string(&project).unwrap()]).unwrap();
    tx.execute("INSERT INTO streams(id,project_id,data) VALUES($1,$2,$3)",
        params![stream.id.to_string(),project.id.to_string(),serde_json::to_string(&stream).unwrap()]).unwrap();
    tx.execute("INSERT INTO commands(id,stream_id,runner_id,state,data) VALUES($1,$2,$3,'pending',$4)",
        params![command.id.to_string(),stream.id.to_string(),runner.to_string(),
            serde_json::to_string(&command).unwrap()]).unwrap();
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE; DROP VIEW IF EXISTS archived_intents").unwrap();
    for sql in [
        include_str!("../../postgres/071_relational_state.sql"),
        include_str!("../../postgres/071_relational_purges.sql"),
        include_str!("../../postgres/071_relational_bindings.sql"),
    ] {tx.execute_batch(sql).unwrap();}
    relational::migrate_projects(&tx).unwrap();
    scheduler_policy::migrate(&tx).unwrap();
    token_budgets::migrate(&tx).unwrap();
    relational::migrate_streams(&tx).unwrap();
    relational::migrate_tickets(&tx).unwrap();
    command_storage::migrate(&tx).unwrap();
    termination_storage::migrate(&tx).unwrap();
    checkpoint_storage::migrate(&tx).unwrap();
    archive_state_storage::migrate(&tx).unwrap();
    catalog_storage::migrate(&tx).unwrap();
    workflow_storage::migrate(&tx).unwrap();
    structured_storage::migrate(&tx).unwrap();
    controls::migrate(&tx).unwrap();
    compaction::migrate(&tx).unwrap();
    project_sync_storage::migrate(&tx).unwrap();
    review_storage::migrate(&tx).unwrap();
    supervisor_policy::migrate(&tx).unwrap();
    excerpts::migrate(&tx).unwrap();
    for sql in [
        include_str!("../../postgres/071_ticket_archive.sql"),
        include_str!("../../postgres/071_desktop_lists.sql"),
        include_str!("../../postgres/072_request_latency.sql"),
    ] {tx.execute_batch(sql).unwrap();}
    // The maintained 71 migrators also support later harness/model scalars.
    // Materialize the actual pre-74/pre-73 layout, while originals are still
    // in the pre-75 question, pre-77 archive and pre-78 event/request schemas.
    tx.execute_batch("DROP TABLE project_harness_instructions; DROP TABLE command_harness_instructions;
        ALTER TABLE project_setups DROP COLUMN harness_servers_present,
            DROP COLUMN harness_mcp_present,DROP COLUMN harness_instructions_present;
        ALTER TABLE command_workspaces DROP COLUMN harness_servers_present,
            DROP COLUMN harness_mcp_present,DROP COLUMN harness_instructions_present;
        ALTER TABLE archive_messages ALTER COLUMN provider_id TYPE text USING convert_from(provider_id,'UTF8'),
            ALTER COLUMN model_id TYPE text USING convert_from(model_id,'UTF8')").unwrap();
    if version==73 {tx.execute_batch(include_str!("../../postgres/073_archive_model_text.sql")).unwrap();}
    tx.execute("UPDATE factory_schema SET version=$1",[version]).unwrap();
    tx.commit().unwrap();
    (project,command)
}

pub fn archive_message(db: &mut Connection, command: CommandId, message: &serde_json::Value) {
    let tx=db.transaction().unwrap();
    let provider=message.pointer("/model/providerID").unwrap().as_str().unwrap();
    let model=message.pointer("/model/id").unwrap().as_str().unwrap();
    let seq:u64=tx.query_row("INSERT INTO archive_messages(command_id,message_id,fingerprint,
        sample_revision,captured_unix_ms,estimated_bytes,message_type,completed,provider_id,model_id,
        tokens_present,location_switched,has_inline_attachment)
        VALUES($1,'original','fingerprint',1,1,$2,'assistant',false,$3,$4,false,false,false) RETURNING sequence",
        params![command.to_string(),message.to_string().len(),provider,model],|r|r.get(0)).unwrap();
    let rows=structured_storage::flatten_value(message).into_iter().map(|node|(seq.to_string(),node)).collect::<Vec<_>>();
    structured_storage::insert_nodes_batch(&tx,"archive_message_nodes","sequence","bigint",&rows).unwrap();
    tx.execute("INSERT INTO archive_status(command_id,fingerprint,session_id,revision,captured_ms,final_scan_complete)
        VALUES($1,'original-status','original-session',1,1,true)",[command.to_string()]).unwrap();
    tx.commit().unwrap();
}
