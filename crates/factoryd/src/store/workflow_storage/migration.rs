use super::*;

pub(in super::super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../../postgres/071_relational_workflows.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;

    // Directs
    {
        let mut stmt = tx.prepare("SELECT id,data,pending_turn FROM directs ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (id, raw, pending) in rows {
            let d: Direct = serde_json::from_str(&raw)?;
            anyhow::ensure!(d.id.to_string() == id, "Direct ID mismatch for {id}");
            save_direct(tx, &d).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            if let Some(pending_raw) = pending {
                let turn: super::super::directs::Turn = serde_json::from_str(&pending_raw)?;
                save_direct_pending_turn(tx, d.id, &turn).map_err(|e| anyhow::anyhow!("{e:?}"))?;
            }
        }
    }

    // Draft resets
    {
        let mut stmt = tx.prepare("SELECT request_id,data FROM draft_resets ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (req_id, raw) in rows {
            let d: DraftReset = serde_json::from_str(&raw)?;
            anyhow::ensure!(d.request_id.to_string() == req_id, "DraftReset mismatch for {req_id}");
            tx.execute(
                "UPDATE draft_resets SET command_id=$2,ownership_epoch=$3 WHERE request_id=$1",
                params![req_id, d.command_id.to_string(), d.ownership_epoch],
            )?;
            for (pos, cid) in d.merger_commands.iter().enumerate() {
                tx.execute(
                    "INSERT INTO draft_reset_mergers(request_id,position,command_id) VALUES($1,$2,$3)",
                    params![req_id, pos, cid.to_string()],
                )?;
            }
        }
    }

    // Session prompt queue
    {
        let mut stmt = tx.prepare("SELECT sequence,data FROM session_prompt_queue ORDER BY sequence")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (seq, raw) in rows {
            let mut val: serde_json::Value = serde_json::from_str(&raw)?;
            let steering = val.as_object_mut().and_then(|o| o.remove("steering")).and_then(|v| v.as_str().map(str::to_owned));
            let body: PromptSession = serde_json::from_value(val)?;
            tx.execute(
                "UPDATE session_prompt_queue SET request_id=$2,prompt_utf8=$3,steering=$4 WHERE sequence=$1",
                params![seq, body.request_id.to_string(), body.prompt.as_bytes(), steering],
            )?;
            for (pos, img) in body.images.iter().enumerate() {
                let digest = store_blob(tx, &img.data).map_err(|e| anyhow::anyhow!("{e:?}"))?;
                tx.execute(
                    "INSERT INTO session_prompt_queue_attachments(sequence,kind,position,name,mime,blob_digest) VALUES($1,'image',$2,$3,$4,$5)",
                    params![seq, pos, img.name, img.mime, digest],
                )?;
            }
            for (pos, f) in body.files.iter().enumerate() {
                let digest = store_blob(tx, &f.data).map_err(|e| anyhow::anyhow!("{e:?}"))?;
                tx.execute(
                    "INSERT INTO session_prompt_queue_attachments(sequence,kind,position,name,mime,blob_digest) VALUES($1,'file',$2,$3,$4,$5)",
                    params![seq, pos, f.name, f.mime, digest],
                )?;
            }
        }
    }

    // Deferred manual turns
    {
        let mut stmt = tx.prepare("SELECT root_id,data FROM deferred_manual_turns ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (root_id, raw) in rows {
            let cmd: RunnerCommand = serde_json::from_str(&raw)?;
            let rid: CommandId = root_id.parse().map_err(|_| anyhow::anyhow!("Invalid root_id"))?;
            save_deferred_turn(tx, rid, &cmd).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        }
    }

    // Supervisor evaluations
    {
        let mut stmt = tx.prepare("SELECT command_id,data FROM supervisor_evaluations ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (cid, raw) in rows {
            let e: SupervisorEvaluation = serde_json::from_str(&raw)?;
            anyhow::ensure!(e.command_id.to_string() == cid, "SupervisorEvaluation mismatch");
            save_supervisor_evaluation(tx, &e).map_err(|err| anyhow::anyhow!("{err:?}"))?;
        }
    }

    // Task routing & title runs
    for (title_only, table) in [(false, "task_routing"), (true, "task_title_runs")] {
        #[derive(serde::Deserialize)]
        struct LegacyRouting {
            candidates: Vec<CommandId>,
            input: String,
            #[serde(default)]
            context: String,
            command: CommandId,
            decision: Option<super::super::routing::Decision>,
            resolved: bool,
            after_ms: u64,
            attempts: u32,
            #[serde(default)]
            question_id: Option<QuestionId>,
        }
        let mut stmt = tx.prepare(&format!("SELECT ticket_id,data FROM {table}"))?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (ticket_id, raw) in rows {
            let legacy: LegacyRouting = serde_json::from_str(&raw)?;
            let max_parallel = serde_json::from_str::<(serde_json::Value, u8)>(&legacy.context)
                .map_or(0, |(_, mp)| mp);
            let tid: TicketId = ticket_id.parse().map_err(|_| anyhow::anyhow!("Invalid ticket_id"))?;
            let eval = super::super::routing::Evaluation {
                candidates: legacy.candidates,
                input: legacy.input,
                max_parallel,
                command: legacy.command,
                decision: legacy.decision,
                resolved: legacy.resolved,
                after_ms: legacy.after_ms,
                attempts: legacy.attempts,
                question_id: legacy.question_id,
            };
            save_routing_evaluation(tx, tid, &eval, title_only).map_err(|err| anyhow::anyhow!("{err:?}"))?;
        }
    }

    // Question evaluations
    {
        let mut stmt = tx.prepare("SELECT question_id,data FROM question_evaluations ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (qid, raw) in rows {
            let e: super::super::question_orchestrator::Evaluation = serde_json::from_str(&raw)?;
            anyhow::ensure!(e.question_id.to_string() == qid, "QuestionEvaluation mismatch");
            save_question_evaluation(tx, &e).map_err(|err| anyhow::anyhow!("{err:?}"))?;
        }
    }

    // Memory evaluations
    {
        let mut stmt = tx.prepare("SELECT source_command_id,data FROM memory_evaluations ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (scid, raw) in rows {
            let e: super::super::memory::Evaluation = serde_json::from_str(&raw)?;
            anyhow::ensure!(e.source_command_id.to_string() == scid, "MemoryEvaluation mismatch");
            save_memory_evaluation(tx, &e).map_err(|err| anyhow::anyhow!("{err:?}"))?;
        }
    }

    // Workspace recoveries
    {
        let mut stmt = tx.prepare("SELECT command_id,ticket_id,data FROM workspace_recoveries ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        for (cid, tid, raw) in rows {
            let e: super::super::workspace_recovery::Evaluation = serde_json::from_str(&raw)?;
            let cmd: CommandId = cid.parse().map_err(|_| anyhow::anyhow!("Invalid command_id"))?;
            let tkt: TicketId = tid.parse().map_err(|_| anyhow::anyhow!("Invalid ticket_id"))?;
            save_workspace_recovery(tx, cmd, tkt, &e).map_err(|err| anyhow::anyhow!("{err:?}"))?;
        }
    }

    tx.execute_batch("
        ALTER TABLE directs DROP COLUMN data, DROP COLUMN pending_turn,
            ALTER COLUMN release_agent SET NOT NULL, ALTER COLUMN state SET NOT NULL,
            ALTER COLUMN created_ms SET NOT NULL, ALTER COLUMN preparation_failed SET NOT NULL;
        ALTER TABLE draft_resets DROP COLUMN data,
            ALTER COLUMN command_id SET NOT NULL, ALTER COLUMN ownership_epoch SET NOT NULL;
        ALTER TABLE session_prompt_queue DROP COLUMN data,
            ALTER COLUMN request_id SET NOT NULL, ALTER COLUMN prompt_utf8 SET NOT NULL;
        ALTER TABLE deferred_manual_turns DROP COLUMN data,
            ALTER COLUMN command_id SET NOT NULL, ALTER COLUMN stream_id SET NOT NULL,
            ALTER COLUMN runner_id SET NOT NULL, ALTER COLUMN ownership_epoch SET NOT NULL,
            ALTER COLUMN kind SET NOT NULL, ALTER COLUMN state SET NOT NULL, ALTER COLUMN created_ms SET NOT NULL;
        ALTER TABLE supervisor_evaluations DROP COLUMN data,
            ALTER COLUMN target_stream_revision SET NOT NULL, ALTER COLUMN policy_revision SET NOT NULL,
            ALTER COLUMN created_ms SET NOT NULL, ALTER COLUMN outcome SET NOT NULL;
        ALTER TABLE task_routing DROP COLUMN data,
            ALTER COLUMN input SET NOT NULL, ALTER COLUMN command_id SET NOT NULL,
            ALTER COLUMN resolved SET NOT NULL, ALTER COLUMN after_ms SET NOT NULL, ALTER COLUMN attempts SET NOT NULL;
        ALTER TABLE task_title_runs DROP COLUMN data,
            ALTER COLUMN input SET NOT NULL, ALTER COLUMN command_id SET NOT NULL,
            ALTER COLUMN resolved SET NOT NULL, ALTER COLUMN after_ms SET NOT NULL, ALTER COLUMN attempts SET NOT NULL;
        ALTER TABLE question_evaluations DROP COLUMN data,
            ALTER COLUMN command_id SET NOT NULL, ALTER COLUMN request_id SET NOT NULL, ALTER COLUMN outcome SET NOT NULL;
        ALTER TABLE memory_evaluations DROP COLUMN data,
            ALTER COLUMN command_id SET NOT NULL, ALTER COLUMN outcome SET NOT NULL;
        ALTER TABLE workspace_recoveries DROP COLUMN data,
            ALTER COLUMN revision SET NOT NULL, ALTER COLUMN controller_id SET NOT NULL, ALTER COLUMN outcome SET NOT NULL;
    ")?;
    Ok(())
}
