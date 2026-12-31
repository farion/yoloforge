use super::*;

pub(super) fn direct_state_str(state: DirectState) -> &'static str {
    match state {
        DirectState::Open => "open",
        DirectState::Archiving => "archiving",
        DirectState::Archived => "archived",
    }
}

pub(in super::super) fn read_direct_state(raw: &str) -> pg::Result<DirectState> {
    match raw {
        "open" => Ok(DirectState::Open),
        "archiving" => Ok(DirectState::Archiving),
        "archived" => Ok(DirectState::Archived),
        _ => Err(pg::Error::Conversion),
    }
}

pub(super) fn direct_row(row: &pg::Row) -> pg::Result<Direct> {
    let selection = match opt_id::<RunnerId>(row, "selection_runner")? {
        Some(runner_id) => {
            let model = match row.get::<_, Option<String>>("model_access_id")? {
                Some(access_id) => Some(ModelSelection {
                    access_id,
                    model_id: row.get("model_id")?,
                }),
                None => None,
            };
            let optional_mcps = row
                .get::<_, Option<bool>>("optional_mcps_selected")?
                .unwrap_or(false)
                .then(Vec::new);
            Some(DirectSelection {
                runner_id,
                model,
                optional_mcps,
                reasoning: Reasoning::from_stored(row.get("reasoning_variant")?),
            })
        }
        None => None,
    };
    Ok(Direct {
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        deferred_release_command_id: opt_id(row, "deferred_release_command_id")?,
        reference: row.get("reference")?,
        id: id(row, "id")?,
        project_id: id(row, "project_id")?,
        stream_id: opt_id(row, "stream_id")?,
        release_agent: row.get("release_agent")?,
        state: read_direct_state(&row.get::<_, String>("state")?)?,
        created_unix_ms: num(row, "created_ms")?,
        selection,
        root_command_id: opt_id(row, "root_command_id")?,
        current_command_id: opt_id(row, "current_command_id")?,
        preparation_failed: row.get("preparation_failed")?,
    })
}

pub(in super::super) fn refresh_queue_waits(db: &Connection, directs: &mut [Direct]) -> Result<()> {
    let waits = db.prepare("SELECT d.id,p.paused,
        EXISTS(SELECT 1 FROM session_prompt_queue q WHERE q.deferred_direct_id=d.id)
            OR EXISTS(SELECT 1 FROM direct_pending_turns t WHERE t.direct_id=d.id) AS queued,
        d.release_agent AND c.runner_id<>$2 AND c.kind='run_agent' AND c.state='succeeded'
            AND NOT EXISTS(SELECT 1 FROM project_engineer_publications pub WHERE pub.command_id=c.id) AS publication,
        c.state IN ('succeeded','failed') AS terminal, retry.error
        FROM directs d JOIN active_projects p ON p.id=d.project_id
        JOIN commands c ON c.id=d.current_command_id
        LEFT JOIN direct_queue_retries retry ON retry.command_id=c.id
        WHERE d.id=ANY($1::text[]) AND NOT d.deleted AND d.state<>'archived'")?
        .query_map(params![directs.iter().map(|d| d.id.to_string()).collect::<Vec<_>>(),FACTORY_EXECUTOR_ID], |r| {
            Ok((r.get::<_,String>(0)?, super::super::directs::logic::queue_wait(
                r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get::<_,Option<String>>(5)?)))
        })?.collect::<pg::Result<BTreeMap<_,_>>>()?;
    for direct in directs {
        direct.queue_wait = waits.get(&direct.id.to_string()).cloned().flatten();
    }
    Ok(())
}

pub(in super::super) fn query_directs(
    db: &Connection,
    sql: &str,
    values: impl pg::Params,
) -> Result<Vec<Direct>> {
    let mut stmt = db.prepare(sql)?;
    let mut directs = stmt
        .query_map(values, direct_row)?
        .collect::<pg::Result<Vec<_>>>()?;
    if directs.is_empty() {
        return Ok(directs);
    }
    let commands = directs
        .iter()
        .filter(|d| d.state != DirectState::Archived)
        .filter_map(|d| d.current_command_id.map(|id| id.to_string()))
        .collect::<Vec<_>>();
    let decisions = super::super::directs::completed_decisions(db, &commands)?;
    for direct in &mut directs {
        direct.decision_pending = direct.state != DirectState::Archived
            && direct
                .current_command_id
                .is_some_and(|id| decisions.contains(&id.to_string()));
    }
    refresh_queue_waits(db, &mut directs)?;
    super::super::chat_checkout_sync::project_status(db, &mut directs)?;
    let ids = directs.iter().map(|d| d.id.to_string()).collect::<Vec<_>>();
    let mut idx = BTreeMap::new();
    for (i, d) in directs.iter().enumerate() {
        idx.insert(d.id.to_string(), i);
    }
    let mut stmt = db.prepare(
        "SELECT direct_id,mcp_id FROM direct_optional_mcps WHERE direct_id=ANY($1::text[]) ORDER BY direct_id,position",
    )?;
    for row in stmt.query_map([ids], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (did, mcp_id) = row?;
        if let Some(&i) = idx.get(&did) {
            if let Some(sel) = &mut directs[i].selection {
                if let Some(list) = &mut sel.optional_mcps {
                    list.push(mcp_id);
                }
            }
        }
    }
    Ok(directs)
}

// Only hydrate client reads. Mutation receipts and historical Direct events
// must not copy ticket titles or freeze this projection at write time.
fn with_follow_ups(db: &Connection, mut chats: Vec<Direct>) -> Result<Vec<Direct>> {
    if chats.is_empty() {
        return Ok(chats);
    }
    let mut by_id = chats
        .iter_mut()
        .map(|chat| (chat.id.to_string(), chat))
        .collect::<BTreeMap<_, _>>();
    let ids = by_id.keys().cloned().collect::<Vec<_>>();
    let mut stmt = db.prepare("SELECT r.direct_id,r.message_id,r.ticket_id,COALESCE(NULLIF(t.intent_title,''),t.title),f.request_id
        FROM direct_result_intents r JOIN tickets t ON t.id=r.ticket_id
        LEFT JOIN direct_feedback f ON f.ticket_id=r.ticket_id AND f.request_id IS NOT NULL
        WHERE r.direct_id=ANY($1::text[]) AND (r.message_id IS NOT NULL OR f.request_id IS NOT NULL)")?;
    for row in stmt.query_map([ids], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            opt_id::<RequestId>(r, "request_id")?,
            factory_protocol::directs::FollowUpIntent {
                ticket_id: id(r, "ticket_id")?,
                title: r.get(3)?,
            },
        ))
    })? {
        let (chat, message, request, intent) = row?;
        if let Some(direct) = by_id.get_mut(&chat) {
            if let Some(request) = request {
                let id = agent_message_id(factory_protocol::directs::prompt_command_id(request));
                direct
                    .follow_ups
                    .insert(format!("factory-result:{id}"), intent.clone());
            }
            if let Some(message) = message {
                direct.follow_ups.insert(message, intent);
            }
        }
    }
    Ok(chats)
}

pub(in super::super) fn list_directs(
    db: &Connection,
    project: Option<ProjectId>,
) -> Result<Vec<Direct>> {
    with_follow_ups(db, query_directs(
        db,
        &format!(
            "SELECT {DIRECT_COLS} FROM directs d JOIN active_projects p ON p.id=d.project_id
             WHERE NOT d.deleted AND ($1::text IS NULL OR d.project_id=$1)
                AND (NOT d.release_agent OR d.id=(SELECT owner.direct_id FROM release_agents owner WHERE owner.project_id=d.project_id))
             ORDER BY d.rowid DESC NULLS LAST"
        ),
        [project.map(|p| p.to_string())],
    )?)
}

pub(in super::super) fn directs_for_ids(db: &Connection, ids: Vec<String>) -> Result<Vec<Direct>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    with_follow_ups(
        db,
        query_directs(
            db,
            &format!(
                "SELECT {DIRECT_COLS} FROM directs d WHERE NOT d.deleted AND d.id=ANY($1::text[])"
            ),
            [ids],
        )?,
    )
}

pub(in super::super) fn load_direct(db: &Connection, id: CommandId) -> Result<Direct> {
    if db.workflow {
        db.query_row(
            "SELECT id FROM directs WHERE id=$1 FOR NO KEY UPDATE",
            [id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .ok_or(StoreError::NotFound)?;
    }
    query_directs(
        db,
        &format!("SELECT {DIRECT_COLS} FROM directs d JOIN active_projects p ON p.id=d.project_id WHERE d.id=$1 AND NOT d.deleted"),
        [id.to_string()],
    )?.pop().ok_or(StoreError::NotFound)
}

pub(in super::super) fn direct_by_root(db: &Connection, root: CommandId) -> Result<Option<Direct>> {
    Ok(query_directs(
        db,
        &format!("SELECT {DIRECT_COLS} FROM directs d WHERE d.root_command_id=$1"),
        [root.to_string()],
    )?
    .pop())
}

pub(super) fn lifecycle_direct_by_stream_sql(workflow: bool) -> String {
    // Tombstones retain the command and its result, but are not an active
    // chat lifecycle. Completion must not advance their queue or reload them
    // through load_direct, which correctly hides deleted chats.
    let mut sql =
        format!("SELECT {DIRECT_COLS} FROM directs d WHERE d.stream_id=$1 AND NOT d.deleted");
    if workflow {
        sql.push_str(" FOR NO KEY UPDATE OF d");
    }
    sql
}

pub(in super::super) fn direct_by_stream(
    db: &Connection,
    stream: StreamId,
) -> Result<Option<Direct>> {
    let sql = lifecycle_direct_by_stream_sql(db.workflow);
    Ok(query_directs(db, &sql, [stream.to_string()])?.pop())
}

pub(in super::super) fn save_direct(tx: &Transaction<'_>, d: &Direct) -> Result<()> {
    let sel = d.selection.as_ref();
    let model = sel.and_then(|s| s.model.as_ref());
    tx.execute(
        "INSERT INTO directs(id,project_id,stream_id,release_agent,state,created_ms,selection_runner,
            model_access_id,model_id,optional_mcps_selected,root_command_id,current_command_id,preparation_failed,
            deferred_release_command_id,reasoning_variant)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)
         ON CONFLICT(id) DO UPDATE SET stream_id=EXCLUDED.stream_id,release_agent=EXCLUDED.release_agent,
            state=EXCLUDED.state,created_ms=EXCLUDED.created_ms,selection_runner=EXCLUDED.selection_runner,
            model_access_id=EXCLUDED.model_access_id,model_id=EXCLUDED.model_id,
            optional_mcps_selected=EXCLUDED.optional_mcps_selected,root_command_id=EXCLUDED.root_command_id,
            current_command_id=EXCLUDED.current_command_id,preparation_failed=EXCLUDED.preparation_failed,
            deferred_release_command_id=EXCLUDED.deferred_release_command_id,reasoning_variant=EXCLUDED.reasoning_variant",
        params![
            d.id.to_string(),
            d.project_id.to_string(),
            d.stream_id.map(|v| v.to_string()),
            d.release_agent,
            direct_state_str(d.state),
            d.created_unix_ms,
            sel.map(|s| s.runner_id.to_string()),
            model.map(|m| m.access_id.clone()),
            model.map(|m| m.model_id.clone()),
            sel.map(|s| s.optional_mcps.is_some()),
            d.root_command_id.map(|v| v.to_string()),
            d.current_command_id.map(|v| v.to_string()),
            d.preparation_failed,
            d.deferred_release_command_id.map(|v| v.to_string()),
            sel.and_then(|selection|selection.reasoning.stored()),
        ],
    )?;
    tx.execute(
        "DELETE FROM direct_optional_mcps WHERE direct_id=$1",
        [d.id.to_string()],
    )?;
    if let Some(list) = sel
        .and_then(|s| s.optional_mcps.as_ref())
        .filter(|ids| !ids.is_empty())
    {
        tx.execute(
            "INSERT INTO direct_optional_mcps(direct_id,position,mcp_id)
            SELECT $1,ord-1,id FROM unnest($2::text[]) WITH ORDINALITY AS input(id,ord)",
            params![d.id.to_string(), list.clone()],
        )?;
    }
    Ok(())
}

pub(in super::super) fn clear_direct_pending_turn(
    tx: &Transaction<'_>,
    direct_id: CommandId,
) -> Result<()> {
    let mut stmt =
        tx.prepare("SELECT blob_digest FROM direct_pending_attachments WHERE direct_id=$1")?;
    let released = stmt
        .query_map([direct_id.to_string()], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    tx.execute(
        "DELETE FROM direct_pending_turns WHERE direct_id=$1",
        [direct_id.to_string()],
    )?;
    super::super::relational::collect_input_blobs(tx, released)
}
