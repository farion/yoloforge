use super::*;

pub(super) fn prepare(tx: &Connection, ticket: TicketId) -> Result<Preparation> {
    let history = ticket_history(tx, ticket)?;
    let current_project = history[0].project_id;
    let (mut selected, keys) = historical_scope(history);
    let mut stmt = tx.prepare(
        "SELECT command_id FROM input_purge_commands WHERE ticket_id=$1
        UNION SELECT command_id FROM intent_input_commands WHERE ticket_id=$1
        UNION SELECT c.id FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE s.project_id=$2 AND c.intent_key=ANY($3::text[])",
    )?;
    for id in stmt.query_map(
        params![ticket.to_string(), current_project.to_string(), keys],
        |row| row.get::<_, String>(0),
    )? {
        selected.insert(id?);
    }
    // Expand only this deletion scope. Never load a project's complete command
    // history or all supervisor evaluations to discover a few relationships.
    let selected = expand_scope(tx, current_project, selected)?;
    let mut statement=tx.prepare("SELECT c.id,COALESCE(a.continuation_root,c.id) AS root,
        c.runner_id,c.ownership_epoch::text,c.kind,c.state,
        EXISTS(SELECT 1 FROM command_attachments i WHERE i.command_id=c.id) AS inputs,
        (EXISTS(SELECT 1 FROM events e WHERE e.aggregate_id=c.id AND e.entity_state='accepted')
         OR EXISTS(SELECT 1 FROM runtime_bindings b WHERE b.command_id=c.id)
         OR EXISTS(SELECT 1 FROM archive_status a WHERE a.command_id=c.id)) AS may_have_session
        FROM commands c JOIN streams s ON s.id=c.stream_id LEFT JOIN command_agents a ON a.command_id=c.id
        WHERE s.project_id=$1 AND c.id=ANY($2::text[]) ORDER BY c.rowid,c.id")?;
    let commands = statement
        .query_map(
            params![
                current_project.to_string(),
                selected.iter().cloned().collect::<Vec<_>>()
            ],
            |row| {
                Ok(PurgeCommand {
                    id: row
                        .get::<_, String>(0)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    root: row
                        .get::<_, String>(1)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    runner_id: row
                        .get::<_, String>(2)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    ownership_epoch: row
                        .get::<_, String>(3)?
                        .parse()
                        .map_err(|_| pg::Error::Conversion)?,
                    kind: super::super::command_storage::read_kind(&row.get::<_, String>(4)?)?,
                    state: super::super::command_storage::read_state(&row.get::<_, String>(5)?)?,
                    inputs: row.get(6)?,
                    may_have_session: row.get(7)?,
                })
            },
        )?
        .collect::<pg::Result<Vec<_>>>()?;
    let roots = commands
        .iter()
        .map(PurgeCommand::session_root)
        .collect::<BTreeSet<_>>();
    // Older routing retries could drop their ownership link. An exact payload match
    // identifies a possible surviving copy, never permission to delete somebody else's session.
    let mut statement = tx.prepare("WITH hashes AS MATERIALIZED (
          SELECT encoded_sha256 AS digest FROM ticket_attachments WHERE ticket_id=$1
          UNION SELECT ih.digest FROM events e JOIN event_input_hashes ih ON ih.sequence=e.sequence WHERE e.aggregate_id=$1)
        SELECT c.id FROM hashes h JOIN LATERAL (
            SELECT command_id FROM command_attachments WHERE encoded_sha256=h.digest) a ON true
        JOIN commands c ON c.id=a.command_id JOIN streams s ON s.id=c.stream_id
        WHERE s.project_id=$2 AND NOT(c.id=ANY($3::text[]))
          AND NOT EXISTS(SELECT 1 FROM intent_input_commands known WHERE known.command_id=c.id)
        LIMIT 1")?;
    let foreign: Option<String> = statement
        .query_row(
            params![
                ticket.to_string(),
                current_project.to_string(),
                selected.iter().cloned().collect::<Vec<_>>()
            ],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = foreign {
        return preparation_blocker(format!("Eine historische Dateikopie im Auftrag {id} ist nicht eindeutig zugeordnet."),
            format!("Die Zuordnung im Archiv prüfen und nur bei bestätigter Herkunft über PUT /v1/tasks/{ticket}/input-purge/scope ausdrücklich freigeben. Fremde Kopien nicht zuordnen oder löschen."));
    }
    let command_ids = commands
        .iter()
        .map(|command| command.id.to_string())
        .collect::<Vec<_>>();
    let shared: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM intent_input_commands p
        WHERE p.command_id=ANY($1::text[]) AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=p.ticket_id))",
        [command_ids.clone()], |row| row.get(0))?;
    if shared {
        return preparation_blocker("Die Session hat eine weiterhin aufbewahrte Referenz eines anderen Intents.",
            "Den gemeinsam nutzenden Intent in einer unabhängigen Session weiterführen und seine alte Referenz löschen; alternativ die gemeinsam nutzenden Intents ebenfalls löschen.");
    }
    // An undeleted Intent owns its historical session references too, even when it is done.
    let session_ids = roots
        .iter()
        .map(ToString::to_string)
        .chain(selected.iter().cloned())
        .collect::<BTreeSet<_>>();
    let mut stmt = tx.prepare(RETAINED_SESSION_SQL)?;
    let shared: Option<String> = stmt
        .query_row(
            params![
                current_project.to_string(),
                selected.iter().cloned().collect::<Vec<_>>(),
                session_ids.iter().cloned().collect::<Vec<_>>()
            ],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(key) = shared {
        return preparation_blocker(format!("Die Session wird noch von einem anderen Intent ({key}) verwendet."),
                "Den anderen Intent in einer unabhängigen Session weiterführen und seine alte Referenz löschen; alternativ die gemeinsam nutzenden Intents ebenfalls löschen.");
    }
    let direct_roots = roots.iter().map(ToString::to_string).collect::<Vec<_>>();
    let held_by_direct: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM directs WHERE project_id=$1 AND root_command_id=ANY($2::text[]))",
        params![current_project.to_string(), direct_roots],
        |r| r.get(0),
    )?;
    if held_by_direct {
        return preparation_blocker("Die Anhänge befinden sich in einem separat aufbewahrten Chat.",
            "Den Chat zunächst exportieren und seine Löschung ausdrücklich freigeben; der Intent-Löschauftrag löscht keine fremde Session.");
    }
    if commands.iter().any(|command| {
        matches!(
            command.state,
            CommandState::Pending | CommandState::Accepted
        )
    }) {
        return preparation_blocker("Ein zugehöriger Auftrag ist noch nicht sicher beendet.",
            "Den zugehörigen Runner verbinden und den angeforderten Stopp bestätigen lassen; bei fehlender Stoppmöglichkeit die Runtime über die Infrastruktur beenden.");
    }
    if tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM runtime_terminations
        WHERE command_id=ANY($1::text[]) AND state!='stopped')",
        [command_ids.clone()],
        |row| row.get::<_, bool>(0),
    )? {
        return preparation_blocker("Die Entfernung der zugehörigen Runtime ist noch nicht bestätigt.",
            "Den Runner verbinden und die Runtime-Entfernung in der Infrastruktur bestätigen lassen.");
    }
    let mut roots_with_inputs = commands
        .iter()
        .filter(|command| command.inputs)
        .map(PurgeCommand::session_root)
        .collect::<BTreeSet<_>>();
    {
        let mut statement = tx.prepare(
            "SELECT DISTINCT COALESCE(a.continuation_root,c.id)
             FROM session_prompt_queue q
             JOIN session_prompt_queue_attachments qa ON qa.sequence=q.sequence
             JOIN commands c ON c.id=q.command_id
             LEFT JOIN command_agents a ON a.command_id=c.id
             WHERE q.command_id=ANY($1::text[])",
        )?;
        for root in statement.query_map([command_ids.clone()], |row| row.get::<_, String>(0))? {
            roots_with_inputs.insert(root?.parse().map_err(|_| StoreError::Internal)?);
        }
        // Historical archive-only copies are discovered by the bounded cleanup
        // cursor. Do not scan every native text/tool field merely to prepare
        // deletion. A matching Runner job is queued before redacting that page.
    }
    Ok(Preparation::Ready {
        commands,
        roots_with_inputs,
    })
}

pub(super) fn apply_preparation(
    tx: &Transaction<'_>,
    ticket: TicketId,
    plan: Preparation,
) -> Result<()> {
    let Preparation::Ready {
        commands,
        roots_with_inputs,
    } = plan
    else {
        if let Preparation::Blocked(reason, solution) = plan {
            blocker(tx, ticket, &reason, &solution)?;
        }
        return Ok(());
    };
    let roots = commands
        .iter()
        .map(PurgeCommand::session_root)
        .collect::<BTreeSet<_>>();
    let mut runners = BTreeMap::<RunnerId, Vec<InputPurgeCommand>>::new();
    for command in &commands {
        if command.kind == CommandKind::RunAgent
            && roots_with_inputs.contains(&command.session_root())
        {
            runners
                .entry(command.runner_id)
                .or_default()
                .push(InputPurgeCommand {
                    id: command.id,
                    root: command.session_root(),
                    ownership_epoch: command.ownership_epoch,
                    may_have_session: command.may_have_session,
                });
        }
    }
    for (runner_id, commands) in runners {
        let job = InputPurgeJob {
            request_id: RequestId::new(),
            ticket_id: ticket,
            runner_id,
            commands,
        };
        tx.execute(
            "INSERT INTO input_purge_jobs(request_id,ticket_id,runner_id) VALUES($1,$2,$3)",
            params![
                job.request_id.to_string(),
                ticket.to_string(),
                runner_id.to_string()
            ],
        )?;
        tx.execute(
            "INSERT INTO input_purge_job_commands
            (request_id,position,command_id,root_command_id,ownership_epoch,may_have_session)
            SELECT $1,position-1,id,root,epoch::bigint,may_have_session::boolean
            FROM unnest($2::text[],$3::text[],$4::text[],$5::text[]) WITH ORDINALITY
                AS commands(id,root,epoch,may_have_session,position)",
            params![
                job.request_id.to_string(),
                job.commands
                    .iter()
                    .map(|command| command.id.to_string())
                    .collect::<Vec<_>>(),
                job.commands
                    .iter()
                    .map(|command| command.root.to_string())
                    .collect::<Vec<_>>(),
                job.commands
                    .iter()
                    .map(|command| command.ownership_epoch.to_string())
                    .collect::<Vec<_>>(),
                job.commands
                    .iter()
                    .map(|command| command.may_have_session.to_string())
                    .collect::<Vec<_>>()
            ],
        )?;
    }
    tx.execute("UPDATE input_purges SET prepared=1,checked_ms=$2,blocker=NULL,solution=NULL WHERE ticket_id=$1",
        params![ticket.to_string(), crate::unix_ms()])?;
    tx.execute(
        "INSERT INTO input_purge_commands(ticket_id,command_id)
        SELECT $1,id FROM unnest($2::text[]) AS ids(id) ON CONFLICT DO NOTHING",
        params![
            ticket.to_string(),
            commands
                .iter()
                .map(|command| command.id.to_string())
                .collect::<Vec<_>>()
        ],
    )?;
    for root in roots {
        let Some(last) = commands.iter().rev().find(|command| {
            command.kind == CommandKind::RunAgent && command.session_root() == root
        }) else {
            continue;
        };
        let closure = SessionClosure {
            request_id: RequestId::new(),
            root_command_id: root,
            last_command_id: last.id,
            session_id: agent_session_id(root),
            reason: "Intent gelöscht; Anhänge werden entfernt.".into(),
            closed_unix_ms: crate::unix_ms(),
        };
        if super::super::sessions::write_closure(
            tx,
            &closure,
            super::super::sessions::ClosureConflict::Keep,
        )? > 0
        {
            event(tx, "session.closed", root.to_string(), &closure)?;
        }
    }
    Ok(())
}
