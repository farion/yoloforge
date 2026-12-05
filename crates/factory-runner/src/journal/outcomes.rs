//! Received server evidence and the local result outbox are distinct facts.
//! Each has one typed authority, identified by (command, source).
use anyhow::{bail, Context, Result};
use factory_core::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};

pub(super) const DDL: &str = "
CREATE TABLE command_outcomes(
 command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
 source TEXT NOT NULL CHECK(source IN ('received','local')),
 kind TEXT NOT NULL CHECK(kind IN ('target_git','review','integration','review_error','checkpoint','checkpoint_error','not_configured','ready','unsupported','unavailable','workspace','workspace_error','agent')),
 error_message TEXT, git_summary TEXT, git_succeeded INTEGER CHECK(git_succeeded IN (0,1)), opencode_version TEXT,
 PRIMARY KEY(command_id,source));
CREATE TABLE command_agent_results(
 command_id TEXT NOT NULL,source TEXT NOT NULL,
 session_id TEXT NOT NULL,message_id TEXT NOT NULL,
 phase TEXT NOT NULL CHECK(phase IN ('starting','running','waiting_input','finalizing','unknown','succeeded','failed','interrupted')),
 summary TEXT NOT NULL, PRIMARY KEY(command_id,source),
 FOREIGN KEY(command_id,source) REFERENCES command_outcomes(command_id,source) ON DELETE CASCADE);
CREATE INDEX command_agent_result_phase ON command_agent_results(source,phase,command_id);
CREATE TABLE command_workspace_results(
 command_id TEXT NOT NULL,source TEXT NOT NULL,path TEXT NOT NULL,branch TEXT NOT NULL,base_commit TEXT NOT NULL,
 PRIMARY KEY(command_id,source), FOREIGN KEY(command_id,source) REFERENCES command_outcomes(command_id,source) ON DELETE CASCADE);
CREATE TABLE command_checkpoint_results(
 command_id TEXT NOT NULL,source TEXT NOT NULL,commit_oid TEXT NOT NULL,parent_oid TEXT NOT NULL,tree TEXT NOT NULL,
 bundle_path TEXT NOT NULL,bundle_sha256 TEXT NOT NULL,bundle_bytes TEXT NOT NULL,manifest_path TEXT NOT NULL,
 PRIMARY KEY(command_id,source), FOREIGN KEY(command_id,source) REFERENCES command_outcomes(command_id,source) ON DELETE CASCADE);
CREATE TABLE command_review_results(
 command_id TEXT NOT NULL,source TEXT NOT NULL,checkpoint TEXT NOT NULL,target_commit TEXT NOT NULL,
 candidate_commit TEXT NOT NULL,tree TEXT NOT NULL,image TEXT NOT NULL,test_exit_code INTEGER NOT NULL,
 runtime_started_at TEXT NOT NULL,runtime_container TEXT NOT NULL,daemon_id TEXT NOT NULL,observed_unix_ms TEXT NOT NULL,
 log_path TEXT NOT NULL,PRIMARY KEY(command_id,source),
 FOREIGN KEY(command_id,source) REFERENCES command_outcomes(command_id,source) ON DELETE CASCADE);
CREATE TABLE command_integration_results(
 command_id TEXT NOT NULL,source TEXT NOT NULL,review_command TEXT NOT NULL,target_branch TEXT NOT NULL,
 previous_commit TEXT NOT NULL,commit_oid TEXT NOT NULL,PRIMARY KEY(command_id,source),
 FOREIGN KEY(command_id,source) REFERENCES command_outcomes(command_id,source) ON DELETE CASCADE);
";

pub(super) fn phase(value: AgentPhase) -> &'static str {
    match value {
        AgentPhase::Starting=>"starting",AgentPhase::Running=>"running",
        AgentPhase::WaitingInput=>"waiting_input",AgentPhase::Finalizing=>"finalizing",
        AgentPhase::Unknown=>"unknown",AgentPhase::Succeeded=>"succeeded",
        AgentPhase::Failed=>"failed",AgentPhase::Interrupted=>"interrupted",
    }
}
pub(super) fn parse_phase(value: &str) -> Result<AgentPhase> {
    Ok(match value {
        "starting"=>AgentPhase::Starting,"running"=>AgentPhase::Running,
        "waiting_input"=>AgentPhase::WaitingInput,"finalizing"=>AgentPhase::Finalizing,
        "unknown"=>AgentPhase::Unknown,"succeeded"=>AgentPhase::Succeeded,
        "failed"=>AgentPhase::Failed,"interrupted"=>AgentPhase::Interrupted,
        _=>bail!("Unknown persisted agent phase {value}; restore the journal"),
    })
}
pub(super) fn save(tx: &Transaction<'_>, command: CommandId, source: &str, value: &Option<CommandOutput>) -> Result<()> {
    let id=command.to_string();
    tx.execute("DELETE FROM command_outcomes WHERE command_id=?1 AND source=?2",params![id,source])?;
    let Some(value)=value else{return Ok(())};
    let (kind,error,summary,succeeded,version)=match value {
        CommandOutput::TargetGit{git_summary,git_succeeded}=>("target_git",None,Some(git_summary),Some(*git_succeeded),None),
        CommandOutput::Review{..}=>("review",None,None,None,None),
        CommandOutput::Integration{..}=>("integration",None,None,None,None),
        CommandOutput::ReviewError{review_error}=>("review_error",Some(review_error),None,None,None),
        CommandOutput::Checkpoint{..}=>("checkpoint",None,None,None,None),
        CommandOutput::CheckpointError{checkpoint_error}=>("checkpoint_error",Some(checkpoint_error),None,None,None),
        CommandOutput::OpenCode(OpenCodeStatus::NotConfigured)=>("not_configured",None,None,None,None),
        CommandOutput::OpenCode(OpenCodeStatus::Unavailable)=>("unavailable",None,None,None,None),
        CommandOutput::OpenCode(OpenCodeStatus::Ready{version})=>("ready",None,None,None,Some(version)),
        CommandOutput::OpenCode(OpenCodeStatus::Unsupported{version})=>("unsupported",None,None,None,Some(version)),
        CommandOutput::Workspace{..}=>("workspace",None,None,None,None),
        CommandOutput::WorkspaceError{workspace_error}=>("workspace_error",Some(workspace_error),None,None,None),
        CommandOutput::Agent{..}=>("agent",None,None,None,None),
    };
    tx.execute("INSERT INTO command_outcomes(command_id,source,kind,error_message,git_summary,git_succeeded,opencode_version)
        VALUES(?1,?2,?3,?4,?5,?6,?7)",params![id,source,kind,error,summary,succeeded,version])?;
    match value {
        CommandOutput::Agent{agent:a}=>{
            tx.execute("INSERT INTO command_agent_results VALUES(?1,?2,?3,?4,?5,?6)",
                params![id,source,a.session_id,a.message_id,phase(a.phase),a.summary])?;
        }
        CommandOutput::Workspace{workspace:w}=>{
            tx.execute("INSERT INTO command_workspace_results VALUES(?1,?2,?3,?4,?5)",params![id,source,w.path,w.branch,w.base_commit])?;
        }
        CommandOutput::Checkpoint{checkpoint:c}=>{
            tx.execute("INSERT INTO command_checkpoint_results VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![id,source,c.commit,c.parent,c.tree,c.bundle_path,c.bundle_sha256,c.bundle_bytes.to_string(),c.manifest_path])?;
        }
        CommandOutput::Review{review:r}=>{
            tx.execute("INSERT INTO command_review_results VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                params![id,source,r.checkpoint.to_string(),r.target_commit,r.candidate_commit,r.tree,r.image,r.test_exit_code,
                    r.removal.runtime.started_at,r.removal.runtime.container_id,r.removal.daemon_id,r.removal.observed_unix_ms.to_string(),r.log_path])?;
        }
        CommandOutput::Integration{integration:i}=>{
            tx.execute("INSERT INTO command_integration_results VALUES(?1,?2,?3,?4,?5,?6)",
                params![id,source,i.review_command.to_string(),i.target_branch,i.previous_commit,i.commit])?;
        }
        _=>{}
    }
    Ok(())
}
pub(super) fn load(db: &Connection,command: CommandId,source: &str)->Result<Option<CommandOutput>> {
    let id=command.to_string();
    let header=db.query_row("SELECT kind,error_message,git_summary,git_succeeded,opencode_version
        FROM command_outcomes WHERE command_id=?1 AND source=?2",params![id,source],|r|Ok((
            r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<String>>(2)?,
            r.get::<_,Option<bool>>(3)?,r.get::<_,Option<String>>(4)?))).optional()?;
    let Some((kind,error,summary,succeeded,version))=header else{return Ok(None)};
    Ok(Some(match kind.as_str() {
        "target_git"=>CommandOutput::TargetGit{git_summary:summary.context("Missing Git summary")?,git_succeeded:succeeded.context("Missing Git outcome")?},
        "review_error"=>CommandOutput::ReviewError{review_error:error.context("Missing review error")?},
        "checkpoint_error"=>CommandOutput::CheckpointError{checkpoint_error:error.context("Missing checkpoint error")?},
        "workspace_error"=>CommandOutput::WorkspaceError{workspace_error:error.context("Missing workspace error")?},
        "not_configured"=>OpenCodeStatus::NotConfigured.into(),
        "unavailable"=>OpenCodeStatus::Unavailable.into(),
        "ready"=>OpenCodeStatus::Ready{version:version.context("Missing OpenCode version")?}.into(),
        "unsupported"=>OpenCodeStatus::Unsupported{version:version.context("Missing OpenCode version")?}.into(),
        "agent"=>{
            let (session_id,message_id,p,summary)=db.query_row("SELECT session_id,message_id,phase,summary FROM command_agent_results WHERE command_id=?1 AND source=?2",params![id,source],
                |r|Ok((r.get(0)?,r.get(1)?,r.get::<_,String>(2)?,r.get(3)?)))?;
            CommandOutput::Agent{agent:AgentProgress{session_id,message_id,phase:parse_phase(&p)?,summary}}
        }
        "workspace"=>CommandOutput::Workspace{workspace:db.query_row("SELECT path,branch,base_commit FROM command_workspace_results WHERE command_id=?1 AND source=?2",
            params![id,source],|r|Ok(Workspace{path:r.get(0)?,branch:r.get(1)?,base_commit:r.get(2)?}))?},
        "checkpoint"=>{
            let (mut value,bytes)=db.query_row("SELECT commit_oid,parent_oid,tree,bundle_path,bundle_sha256,bundle_bytes,manifest_path FROM command_checkpoint_results WHERE command_id=?1 AND source=?2",params![id,source],
                |r|Ok((GitCheckpoint{commit:r.get(0)?,parent:r.get(1)?,tree:r.get(2)?,bundle_path:r.get(3)?,bundle_sha256:r.get(4)?,bundle_bytes:0,manifest_path:r.get(6)?},r.get::<_,String>(5)?)))?;
            value.bundle_bytes=bytes.parse()?;CommandOutput::Checkpoint{checkpoint:value}
        }
        "review"=>{
            let (checkpoint,target_commit,candidate_commit,tree,image,test_exit_code,stream,container_id,daemon_id,time,log_path)=db.query_row(
                "SELECT checkpoint,target_commit,candidate_commit,tree,image,test_exit_code,runtime_started_at,runtime_container,daemon_id,observed_unix_ms,log_path FROM command_review_results WHERE command_id=?1 AND source=?2",
                params![id,source],|r|Ok((r.get::<_,String>(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get::<_,String>(6)?,r.get(7)?,r.get(8)?,r.get::<_,String>(9)?,r.get(10)?)))?;
            CommandOutput::Review{review:ReviewResult{checkpoint:checkpoint.parse()?,target_commit,candidate_commit,tree,image,test_exit_code,
                removal:RemovalProof{runtime:RuntimeRef{started_at:stream,container_id},daemon_id,observed_unix_ms:time.parse()?},log_path}}
        }
        "integration"=>{
            let (review,target_branch,previous_commit,commit)=db.query_row("SELECT review_command,target_branch,previous_commit,commit_oid FROM command_integration_results WHERE command_id=?1 AND source=?2",
                params![id,source],|r|Ok((r.get::<_,String>(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
            CommandOutput::Integration{integration:IntegrationResult{review_command:review.parse()?,target_branch,previous_commit,commit}}
        }
        _=>bail!("Unknown result kind for command {command}; add the matching typed adapter"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_result_variants_preserve_sources_exact_text_and_unsigned_evidence() {
        let mut db=Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;CREATE TABLE commands(id TEXT PRIMARY KEY);").unwrap();
        db.execute_batch(DDL).unwrap();
        let id=CommandId::new();
        db.execute("INSERT INTO commands VALUES(?1)",[id.to_string()]).unwrap();
        let text="λ\0\nliteral \"{not a document}\"";
        let values=vec![
            CommandOutput::TargetGit{git_summary:text.into(),git_succeeded:false},
            CommandOutput::ReviewError{review_error:text.into()},
            CommandOutput::CheckpointError{checkpoint_error:text.into()},
            CommandOutput::WorkspaceError{workspace_error:text.into()},
            OpenCodeStatus::NotConfigured.into(),OpenCodeStatus::Unavailable.into(),
            OpenCodeStatus::Ready{version:text.into()}.into(),OpenCodeStatus::Unsupported{version:text.into()}.into(),
            CommandOutput::Workspace{workspace:Workspace{path:text.into(),branch:text.into(),base_commit:text.into()}},
            CommandOutput::Checkpoint{checkpoint:GitCheckpoint{commit:text.into(),parent:text.into(),tree:text.into(),
                bundle_path:text.into(),bundle_sha256:text.into(),bundle_bytes:u64::MAX,manifest_path:text.into()}},
            CommandOutput::Review{review:ReviewResult{checkpoint:CommandId::new(),target_commit:text.into(),candidate_commit:text.into(),
                tree:text.into(),image:text.into(),test_exit_code:i32::MIN,log_path:text.into(),
                removal:RemovalProof{runtime:RuntimeRef{container_id:text.into(),started_at:text.into()},daemon_id:text.into(),observed_unix_ms:u64::MAX}}},
            CommandOutput::Integration{integration:IntegrationResult{review_command:CommandId::new(),target_branch:text.into(),previous_commit:text.into(),commit:text.into()}},
            CommandOutput::Agent{agent:AgentProgress{session_id:text.into(),message_id:text.into(),phase:AgentPhase::Interrupted,summary:text.into()}},
        ];
        let received=Some(OpenCodeStatus::Ready{version:"original server evidence".into()}.into());
        for value in values {
            let local=Some(value);
            let tx=db.transaction().unwrap();
            save(&tx,id,"received",&received).unwrap();
            save(&tx,id,"local",&local).unwrap();
            tx.commit().unwrap();
            assert_eq!(load(&db,id,"local").unwrap(),local);
            assert_eq!(load(&db,id,"received").unwrap(),received);
        }
        let tx=db.transaction().unwrap();
        save(&tx,id,"local",&None).unwrap();
        tx.commit().unwrap();
        assert_eq!(load(&db,id,"local").unwrap(),None);
        assert_eq!(load(&db,id,"received").unwrap(),received);
        assert_eq!(db.query_row("SELECT COUNT(*) FROM command_agent_results",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    }
}
