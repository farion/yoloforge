use super::*;

pub(in super::super) fn read_selection(
    row: &pg::Row,
    access_col: impl pg::ColumnIndex,
    model_col: impl pg::ColumnIndex,
) -> pg::Result<Option<ModelSelection>> {
    match row.get::<_, Option<String>>(access_col)? {
        Some(access_id) => Ok(Some(ModelSelection {
            access_id,
            model_id: row.get(model_col)?,
        })),
        None => Ok(None),
    }
}

pub(super) fn read_roles(row: &pg::Row) -> pg::Result<RoleModels> {
    Ok(RoleModels {
        orchestrator: read_selection(row, "orchestrator_access_id", "orchestrator_model_id")?,
        implementer: read_selection(row, "implementer_access_id", "implementer_model_id")?,
        reviewer: read_selection(row, "reviewer_access_id", "reviewer_model_id")?,
        supervisor: read_selection(row, "supervisor_access_id", "supervisor_model_id")?,
        memorizer: read_selection(row, "memorizer_access_id", "memorizer_model_id")?,
        merger: read_selection(row, "merger_access_id", "merger_model_id")?,
    })
}

pub(super) fn transport_str(t: ModelTransport) -> &'static str {
    match t {
        ModelTransport::Chat => "chat",
        ModelTransport::Responses => "responses",
        ModelTransport::Messages => "messages",
    }
}

pub(super) fn read_transport(s: &str) -> pg::Result<ModelTransport> {
    match s {
        "chat" => Ok(ModelTransport::Chat),
        "responses" => Ok(ModelTransport::Responses),
        "messages" => Ok(ModelTransport::Messages),
        _ => Err(pg::Error::Conversion),
    }
}

pub(in super::super) fn load_factory_models(
    db: &Connection,
) -> Result<Option<FactoryModelSettings>> {
    let header = db
        .query_row(
            "SELECT revision::text AS revision,default_access_id,default_model_id,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id,merger_access_id,merger_model_id
         FROM factory_model_settings WHERE id=1",
            [],
            |row| {
                Ok((
                    Revision(num(row, "revision")?),
                    read_selection(row, "default_access_id", "default_model_id")?,
                    read_roles(row)?,
                ))
            },
        )
        .optional()?;
    let Some((revision, default_model, roles)) = header else {
        return Ok(None);
    };
    let mut stmt =
        db.prepare("SELECT access_id,name FROM factory_model_accesses ORDER BY position")?;
    let mut accesses = stmt
        .query_map([], |row| {
            Ok(ModelAccess {
                id: row.get(0)?,
                name: row.get(1)?,
                models: Vec::new(),
                transports: BTreeMap::new(),
                details: BTreeMap::new(),
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut idx = BTreeMap::new();
    for (i, a) in accesses.iter().enumerate() {
        idx.insert(a.id.clone(), i);
    }
    let mut stmt = db.prepare(
        "SELECT access_id,model_id,transport FROM factory_model_access_models ORDER BY access_id,position",
    )?;
    for row in stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?
                .map(|t| read_transport(&t))
                .transpose()?,
        ))
    })? {
        let (access_id, model_id, transport) = row?;
        if let Some(&i) = idx.get(&access_id) {
            if let Some(t) = transport {
                accesses[i].transports.insert(model_id.clone(), t);
            }
            accesses[i].models.push(model_id);
        }
    }
    super::reasoning::read_details(db, &mut accesses)?;
    let reasoning = super::reasoning::read_reasoning(db, "factory_reasoning", "settings_id", "1")?;
    Ok(Some(FactoryModelSettings {
        revision,
        default_model,
        roles,
        accesses,
        reasoning,
    }))
}

pub(in super::super) fn save_factory_models(
    tx: &Transaction<'_>,
    s: &FactoryModelSettings,
) -> Result<()> {
    let sel = |m: &Option<ModelSelection>| {
        (
            m.as_ref().map(|x| x.access_id.clone()),
            m.as_ref().map(|x| x.model_id.clone()),
        )
    };
    let (da, dm) = sel(&s.default_model);
    let (oa, om) = sel(&s.roles.orchestrator);
    let (ia, im) = sel(&s.roles.implementer);
    let (ra, rm) = sel(&s.roles.reviewer);
    let (sa, sm) = sel(&s.roles.supervisor);
    let (ma, mm) = sel(&s.roles.memorizer);
    let (mga, mgm) = sel(&s.roles.merger);
    tx.execute(
        "INSERT INTO factory_model_settings(id,revision,default_access_id,default_model_id,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id,merger_access_id,merger_model_id)
         VALUES(1,$1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)
         ON CONFLICT(id) DO UPDATE SET revision=EXCLUDED.revision,
            default_access_id=EXCLUDED.default_access_id,default_model_id=EXCLUDED.default_model_id,
            orchestrator_access_id=EXCLUDED.orchestrator_access_id,orchestrator_model_id=EXCLUDED.orchestrator_model_id,
            implementer_access_id=EXCLUDED.implementer_access_id,implementer_model_id=EXCLUDED.implementer_model_id,
            reviewer_access_id=EXCLUDED.reviewer_access_id,reviewer_model_id=EXCLUDED.reviewer_model_id,
            supervisor_access_id=EXCLUDED.supervisor_access_id,supervisor_model_id=EXCLUDED.supervisor_model_id,
            memorizer_access_id=EXCLUDED.memorizer_access_id,memorizer_model_id=EXCLUDED.memorizer_model_id,
            merger_access_id=EXCLUDED.merger_access_id,merger_model_id=EXCLUDED.merger_model_id",
        params![s.revision.0, da, dm, oa, om, ia, im, ra, rm, sa, sm, ma, mm, mga, mgm],
    )?;
    tx.execute("DELETE FROM factory_model_accesses", [])?;
    for (pos, access) in s.accesses.iter().enumerate() {
        tx.execute(
            "INSERT INTO factory_model_accesses(position,access_id,name) VALUES($1,$2,$3)",
            params![pos, access.id, access.name],
        )?;
        for (mpos, model_id) in access.models.iter().enumerate() {
            let transport = access.transports.get(model_id).copied().map(transport_str);
            tx.execute(
                "INSERT INTO factory_model_access_models(access_id,position,model_id,transport) VALUES($1,$2,$3,$4)",
                params![access.id, mpos, model_id, transport],
            )?;
        }
        super::reasoning::write_details(tx, access)?;
    }
    super::reasoning::write_reasoning(tx, "factory_reasoning", "settings_id", "1", &s.reasoning)?;
    Ok(())
}

pub(in super::super) fn enable_factory_models(db: &Connection) -> Result<()> {
    db.execute(
        "INSERT INTO factory_model_settings(id,revision) VALUES(1,0) ON CONFLICT DO NOTHING",
        [],
    )?;
    Ok(())
}

pub(in super::super) fn load_project_models(
    db: &Connection,
    project_id: ProjectId,
) -> Result<Option<ProjectModelSettings>> {
    Ok(db
        .query_row(
            "SELECT revision::text AS revision,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id,merger_access_id,merger_model_id
         FROM project_model_settings WHERE project_id=$1",
            [project_id.to_string()],
            |row| {
                Ok(ProjectModelSettings {
                    revision: Revision(num(row, "revision")?),
                    roles: read_roles(row)?,
                    reasoning: BTreeMap::new(),
                })
            },
        )
        .optional()?
        .map(|mut settings| {
            settings.reasoning = super::reasoning::read_reasoning(
                db,
                "project_reasoning",
                "project_id",
                &project_id.to_string(),
            )?;
            Ok::<_, StoreError>(settings)
        })
        .transpose()?)
}

pub(in super::super) fn all_project_models(
    db: &Connection,
) -> Result<Vec<(String, ProjectModelSettings)>> {
    let mut stmt = db.prepare(
        "SELECT project_id,revision::text AS revision,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id,merger_access_id,merger_model_id
         FROM project_model_settings ORDER BY project_id",
    )?;
    let mut projects = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>("project_id")?,
                ProjectModelSettings {
                    revision: Revision(num(row, "revision")?),
                    roles: read_roles(row)?,
                    reasoning: BTreeMap::new(),
                },
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    for (id, settings) in &mut projects {
        settings.reasoning =
            super::reasoning::read_reasoning(db, "project_reasoning", "project_id", id)?;
    }
    Ok(projects)
}

pub(in super::super) fn save_project_models(
    db: &Connection,
    project_id: &str,
    s: &ProjectModelSettings,
) -> Result<()> {
    let sel = |m: &Option<ModelSelection>| {
        (
            m.as_ref().map(|x| x.access_id.clone()),
            m.as_ref().map(|x| x.model_id.clone()),
        )
    };
    let (oa, om) = sel(&s.roles.orchestrator);
    let (ia, im) = sel(&s.roles.implementer);
    let (ra, rm) = sel(&s.roles.reviewer);
    let (sa, sm) = sel(&s.roles.supervisor);
    let (ma, mm) = sel(&s.roles.memorizer);
    let (mga, mgm) = sel(&s.roles.merger);
    db.execute(
        "INSERT INTO project_model_settings(project_id,revision,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id,merger_access_id,merger_model_id)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
         ON CONFLICT(project_id) DO UPDATE SET revision=EXCLUDED.revision,
            orchestrator_access_id=EXCLUDED.orchestrator_access_id,orchestrator_model_id=EXCLUDED.orchestrator_model_id,
            implementer_access_id=EXCLUDED.implementer_access_id,implementer_model_id=EXCLUDED.implementer_model_id,
            reviewer_access_id=EXCLUDED.reviewer_access_id,reviewer_model_id=EXCLUDED.reviewer_model_id,
            supervisor_access_id=EXCLUDED.supervisor_access_id,supervisor_model_id=EXCLUDED.supervisor_model_id,
            memorizer_access_id=EXCLUDED.memorizer_access_id,memorizer_model_id=EXCLUDED.memorizer_model_id,
            merger_access_id=EXCLUDED.merger_access_id,merger_model_id=EXCLUDED.merger_model_id",
        params![project_id, s.revision.0, oa, om, ia, im, ra, rm, sa, sm, ma, mm, mga, mgm],
    )?;
    super::reasoning::write_reasoning(
        db,
        "project_reasoning",
        "project_id",
        project_id,
        &s.reasoning,
    )?;
    Ok(())
}

pub(in super::super) fn task_models_row(row: &pg::Row) -> pg::Result<TaskModels> {
    Ok(TaskModels {
        implementer_override: read_selection(row, "override_access_id", "override_model_id")?,
        orchestrator: read_selection(row, "orchestrator_access_id", "orchestrator_model_id")?,
        implementer: read_selection(row, "implementer_access_id", "implementer_model_id")?,
        reviewer: read_selection(row, "reviewer_access_id", "reviewer_model_id")?,
        supervisor: read_selection(row, "supervisor_access_id", "supervisor_model_id")?,
        memorizer: read_selection(row, "memorizer_access_id", "memorizer_model_id")?,
        reasoning: BTreeMap::new(),
    })
}

pub(in super::super) fn load_task_models(
    db: &Connection,
    ticket_id: TicketId,
) -> Result<Option<TaskModels>> {
    let mut models = db
        .query_row(
            &format!("SELECT {TASK_MODEL_COLS} FROM task_models m WHERE m.ticket_id=$1"),
            [ticket_id.to_string()],
            task_models_row,
        )
        .optional()?;
    if let Some(models) = models.as_mut() {
        models.reasoning = super::reasoning::read_reasoning(
            db,
            "task_reasoning",
            "ticket_id",
            &ticket_id.to_string(),
        )?;
    }
    Ok(models)
}

pub(in super::super) fn save_task_models(
    db: &Connection,
    ticket_id: TicketId,
    m: &TaskModels,
) -> Result<()> {
    let sel = |s: &Option<ModelSelection>| {
        (
            s.as_ref().map(|x| x.access_id.clone()),
            s.as_ref().map(|x| x.model_id.clone()),
        )
    };
    let (ova, ovm) = sel(&m.implementer_override);
    let (oa, om) = sel(&m.orchestrator);
    let (ia, im) = sel(&m.implementer);
    let (ra, rm) = sel(&m.reviewer);
    let (sa, sm) = sel(&m.supervisor);
    let (ma, mm) = sel(&m.memorizer);
    db.execute(
        "INSERT INTO task_models(ticket_id,override_access_id,override_model_id,
            orchestrator_access_id,orchestrator_model_id,implementer_access_id,implementer_model_id,
            reviewer_access_id,reviewer_model_id,supervisor_access_id,supervisor_model_id,
            memorizer_access_id,memorizer_model_id)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
         ON CONFLICT(ticket_id) DO UPDATE SET
            override_access_id=EXCLUDED.override_access_id,override_model_id=EXCLUDED.override_model_id,
            orchestrator_access_id=EXCLUDED.orchestrator_access_id,orchestrator_model_id=EXCLUDED.orchestrator_model_id,
            implementer_access_id=EXCLUDED.implementer_access_id,implementer_model_id=EXCLUDED.implementer_model_id,
            reviewer_access_id=EXCLUDED.reviewer_access_id,reviewer_model_id=EXCLUDED.reviewer_model_id,
            supervisor_access_id=EXCLUDED.supervisor_access_id,supervisor_model_id=EXCLUDED.supervisor_model_id,
            memorizer_access_id=EXCLUDED.memorizer_access_id,memorizer_model_id=EXCLUDED.memorizer_model_id",
        params![ticket_id.to_string(), ova, ovm, oa, om, ia, im, ra, rm, sa, sm, ma, mm],
    )?;
    super::reasoning::write_reasoning(
        db,
        "task_reasoning",
        "ticket_id",
        &ticket_id.to_string(),
        &m.reasoning,
    )?;
    Ok(())
}

pub(in super::super) fn save_oauth_outcome(
    db: &Connection,
    access: &str,
    attempt: &str,
    result: &serde_json::Value,
) -> Result<()> {
    let (kind, state, def_access, def_model) =
        if result.get("cancelled") == Some(&serde_json::Value::Bool(true)) {
            ("cancelled", None, None, None)
        } else if let Some(s) = result.get("state").and_then(|v| v.as_str()) {
            ("state", Some(s.to_owned()), None, None)
        } else if result.get("connected") == Some(&serde_json::Value::Bool(true)) {
            if let Some(def) = result.get("automatic_default") {
                if def.is_null() {
                    ("connected_new", None, None, None)
                } else {
                    (
                        "connected_new",
                        None,
                        def.get("access_id")
                            .and_then(|v| v.as_str())
                            .map(str::to_owned),
                        def.get("model_id")
                            .and_then(|v| v.as_str())
                            .map(str::to_owned),
                    )
                }
            } else {
                ("connected_rebound", None, None, None)
            }
        } else {
            return Err(StoreError::Invalid("Unsupported OAuth outcome"));
        };
    db.execute(
        "UPDATE model_oauth_completions SET outcome_kind=$3,outcome_state=$4,default_access_id=$5,default_model_id=$6
         WHERE access_id=$1 AND attempt_id=$2 AND outcome_kind IS NULL",
        params![access, attempt, kind, state, def_access, def_model],
    )?;
    Ok(())
}

pub(in super::super) fn load_oauth_outcome(
    db: &Connection,
    access: &str,
    attempt: &str,
) -> Result<Option<Option<serde_json::Value>>> {
    let row = db
        .query_row(
            "SELECT outcome_kind,outcome_state,default_access_id,default_model_id
         FROM model_oauth_completions WHERE access_id=$1 AND attempt_id=$2",
            params![access, attempt],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((kind, state, def_access, def_model)) = row else {
        return Ok(None);
    };
    let Some(kind) = kind else {
        return Ok(Some(None));
    };
    let val = match kind.as_str() {
        "cancelled" => serde_json::json!({"cancelled": true}),
        "state" => serde_json::json!({"state": state.ok_or(StoreError::Internal)?}),
        "connected_rebound" => serde_json::json!({"connected": true}),
        "connected_new" => {
            let def = match (def_access, def_model) {
                (Some(access_id), Some(model_id)) => {
                    serde_json::json!({"access_id": access_id, "model_id": model_id})
                }
                _ => serde_json::Value::Null,
            };
            serde_json::json!({"connected": true, "automatic_default": def})
        }
        _ => return Err(StoreError::Internal),
    };
    Ok(Some(Some(val)))
}
