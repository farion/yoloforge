use super::*;

pub(in super::super) fn load_local_mcp_catalog(db: &Connection) -> Result<LocalMcpCatalog> {
    let rev = db
        .query_row(
            "SELECT revision::text AS revision FROM local_mcp_catalog WHERE id=1",
            [],
            |r| Ok(Revision(num(r, "revision")?)),
        )
        .optional()?;
    let Some(revision) = rev else {
        return Ok(LocalMcpCatalog {
            revision: Revision(0),
            entries: Vec::new(),
        });
    };
    let mut stmt =
        db.prepare("SELECT mcp_id,name,all_runners FROM local_mcp_entries ORDER BY position")?;
    let mut entries = stmt
        .query_map([], |r| {
            Ok(LocalMcp {
                id: r.get(0)?,
                name: r.get(1)?,
                all_runners: r.get(2)?,
                command: Vec::new(),
                runners: Vec::new(),
                excluded_runners: Vec::new(),
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut idx = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        idx.insert(e.id.clone(), i);
    }
    let mut stmt =
        db.prepare("SELECT mcp_id,argument FROM local_mcp_arguments ORDER BY mcp_id,position")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (mcp_id, arg) = row?;
        if let Some(&i) = idx.get(&mcp_id) {
            entries[i].command.push(arg);
        }
    }
    let mut stmt = db.prepare(
        "SELECT mcp_id,excluded,runner_id FROM local_mcp_runners ORDER BY mcp_id,excluded,position",
    )?;
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, bool>(1)?,
            id::<RunnerId>(r, "runner_id")?,
        ))
    })? {
        let (mcp_id, excluded, runner) = row?;
        if let Some(&i) = idx.get(&mcp_id) {
            if excluded {
                entries[i].excluded_runners.push(runner);
            } else {
                entries[i].runners.push(runner);
            }
        }
    }
    Ok(LocalMcpCatalog { revision, entries })
}

pub(in super::super) fn save_local_mcp_catalog(
    tx: &Transaction<'_>,
    c: &LocalMcpCatalog,
) -> Result<()> {
    tx.execute(
        "INSERT INTO local_mcp_catalog(id,revision) VALUES(1,$1)
         ON CONFLICT(id) DO UPDATE SET revision=EXCLUDED.revision",
        [c.revision.0],
    )?;
    tx.execute("DELETE FROM local_mcp_entries", [])?;
    for (pos, e) in c.entries.iter().enumerate() {
        tx.execute(
            "INSERT INTO local_mcp_entries(position,mcp_id,name,all_runners) VALUES($1,$2,$3,$4)",
            params![pos, e.id, e.name, e.all_runners],
        )?;
        for (apos, arg) in e.command.iter().enumerate() {
            tx.execute(
                "INSERT INTO local_mcp_arguments(mcp_id,position,argument) VALUES($1,$2,$3)",
                params![e.id, apos, arg],
            )?;
        }
        for (excluded, runners) in [(false, &e.runners), (true, &e.excluded_runners)] {
            for (rpos, runner) in runners.iter().enumerate() {
                tx.execute(
                    "INSERT INTO local_mcp_runners(mcp_id,excluded,position,runner_id) VALUES($1,$2,$3,$4)",
                    params![e.id, excluded, rpos, runner.to_string()],
                )?;
            }
        }
    }
    Ok(())
}

pub(in super::super) fn load_project_mcps(
    db: &Connection,
    project_id: ProjectId,
) -> Result<ProjectLocalMcps> {
    let rev = db
        .query_row(
            "SELECT revision::text AS revision FROM project_local_mcps WHERE project_id=$1",
            [project_id.to_string()],
            |r| Ok(Revision(num(r, "revision")?)),
        )
        .optional()?;
    let Some(revision) = rev else {
        return Ok(ProjectLocalMcps {
            revision: Revision(0),
            required: Vec::new(),
            optional: Vec::new(),
        });
    };
    let mut required = Vec::new();
    let mut optional = Vec::new();
    let mut stmt = db.prepare(
        "SELECT required,mcp_id FROM project_mcp_grants WHERE project_id=$1 ORDER BY required DESC,position",
    )?;
    for row in stmt.query_map([project_id.to_string()], |r| {
        Ok((r.get::<_, bool>(0)?, r.get::<_, String>(1)?))
    })? {
        let (req, mcp_id) = row?;
        if req {
            required.push(mcp_id);
        } else {
            optional.push(mcp_id);
        }
    }
    Ok(ProjectLocalMcps {
        revision,
        required,
        optional,
    })
}

pub(in super::super) fn save_project_mcps(
    tx: &Transaction<'_>,
    project_id: ProjectId,
    s: &ProjectLocalMcps,
) -> Result<()> {
    tx.execute(
        "INSERT INTO project_local_mcps(project_id,revision) VALUES($1,$2)
         ON CONFLICT(project_id) DO UPDATE SET revision=EXCLUDED.revision",
        params![project_id.to_string(), s.revision.0],
    )?;
    tx.execute(
        "DELETE FROM project_mcp_grants WHERE project_id=$1",
        [project_id.to_string()],
    )?;
    for (req, list) in [(true, &s.required), (false, &s.optional)] {
        for (pos, mcp_id) in list.iter().enumerate() {
            tx.execute(
                "INSERT INTO project_mcp_grants(project_id,required,position,mcp_id) VALUES($1,$2,$3,$4)",
                params![project_id.to_string(), req, pos, mcp_id],
            )?;
        }
    }
    Ok(())
}

pub(in super::super) fn load_task_mcps(
    db: &Connection,
    ticket_id: TicketId,
) -> Result<Option<(McpProfile, Vec<String>)>> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_local_mcps WHERE ticket_id=$1)",
        [ticket_id.to_string()],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(None);
    }
    let key = ticket_id.to_string();
    let mut stmt = db.prepare("SELECT position,mcp_id,name,all_runners FROM task_mcp_entries WHERE ticket_id=$1 ORDER BY position")?;
    let mut local = Vec::new();
    let mut idx = BTreeMap::new();
    for row in stmt.query_map([&key], |r| {
        Ok((
            r.get::<_, usize>(0)?,
            LocalMcp {
                id: r.get(1)?,
                name: r.get(2)?,
                all_runners: r.get(3)?,
                command: Vec::new(),
                runners: Vec::new(),
                excluded_runners: Vec::new(),
            },
        ))
    })? {
        let (pos, mcp) = row?;
        idx.insert(pos, local.len());
        local.push(mcp);
    }
    let mut stmt = db.prepare("SELECT mcp_position,argument FROM task_mcp_arguments WHERE ticket_id=$1 ORDER BY mcp_position,position")?;
    for row in stmt.query_map([&key], |r| {
        Ok((r.get::<_, usize>(0)?, r.get::<_, String>(1)?))
    })? {
        let (pos, arg) = row?;
        if let Some(&i) = idx.get(&pos) {
            local[i].command.push(arg);
        }
    }
    let mut stmt = db.prepare("SELECT mcp_position,excluded,runner_id FROM task_mcp_runners WHERE ticket_id=$1 ORDER BY mcp_position,excluded,position")?;
    for row in stmt.query_map([&key], |r| {
        Ok((
            r.get::<_, usize>(0)?,
            r.get::<_, bool>(1)?,
            id::<RunnerId>(r, "runner_id")?,
        ))
    })? {
        let (pos, excluded, runner) = row?;
        if let Some(&i) = idx.get(&pos) {
            if excluded {
                local[i].excluded_runners.push(runner);
            } else {
                local[i].runners.push(runner);
            }
        }
    }
    let mut stmt = db.prepare("SELECT mcp_id,name,revision::text AS revision FROM task_remote_mcps WHERE ticket_id=$1 ORDER BY position")?;
    let remote = stmt
        .query_map([&key], |r| {
            Ok(RemoteMcpRef {
                id: r.get(0)?,
                name: r.get(1)?,
                revision: Revision(num(r, "revision")?),
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut stmt =
        db.prepare("SELECT mcp_id FROM task_optional_mcps WHERE ticket_id=$1 ORDER BY position")?;
    let optional = stmt
        .query_map([&key], |r| r.get(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    Ok(Some((McpProfile { local, remote }, optional)))
}

pub(in super::super) fn save_task_mcps(
    tx: &Transaction<'_>,
    ticket_id: TicketId,
    profile: &McpProfile,
    optional: &[String],
) -> Result<()> {
    let key = ticket_id.to_string();
    tx.execute(
        "INSERT INTO task_local_mcps(ticket_id) VALUES($1) ON CONFLICT DO NOTHING",
        [&key],
    )?;
    for table in ["task_mcp_entries", "task_remote_mcps", "task_optional_mcps"] {
        tx.execute(&format!("DELETE FROM {table} WHERE ticket_id=$1"), [&key])?;
    }
    for (pos, e) in profile.local.iter().enumerate() {
        tx.execute(
            "INSERT INTO task_mcp_entries(ticket_id,position,mcp_id,name,all_runners) VALUES($1,$2,$3,$4,$5)",
            params![key, pos, e.id, e.name, e.all_runners],
        )?;
        for (apos, arg) in e.command.iter().enumerate() {
            tx.execute(
                "INSERT INTO task_mcp_arguments(ticket_id,mcp_position,position,argument) VALUES($1,$2,$3,$4)",
                params![key, pos, apos, arg],
            )?;
        }
        for (excluded, runners) in [(false, &e.runners), (true, &e.excluded_runners)] {
            for (rpos, runner) in runners.iter().enumerate() {
                tx.execute(
                    "INSERT INTO task_mcp_runners(ticket_id,mcp_position,excluded,position,runner_id) VALUES($1,$2,$3,$4,$5)",
                    params![key, pos, excluded, rpos, runner.to_string()],
                )?;
            }
        }
    }
    for (pos, r) in profile.remote.iter().enumerate() {
        tx.execute(
            "INSERT INTO task_remote_mcps(ticket_id,position,mcp_id,name,revision) VALUES($1,$2,$3,$4,$5)",
            params![key, pos, r.id, r.name, r.revision.0],
        )?;
    }
    for (pos, mcp_id) in optional.iter().enumerate() {
        tx.execute(
            "INSERT INTO task_optional_mcps(ticket_id,position,mcp_id) VALUES($1,$2,$3)",
            params![key, pos, mcp_id],
        )?;
    }
    Ok(())
}

pub(super) fn remote_mcp_row(row: &pg::Row) -> pg::Result<(RemoteMcp, Option<Vec<u8>>)> {
    let auth = match row.get::<_, String>("auth_kind")?.as_str() {
        "none" => RemoteMcpAuth::None,
        "header" => RemoteMcpAuth::Header {
            name: row.get("header_name")?,
            bearer: row.get("header_bearer")?,
        },
        "oauth" => RemoteMcpAuth::OAuth {
            client_id: row.get("oauth_client_id")?,
            authorization_url: row.get("oauth_auth_url")?,
            token_url: row.get("oauth_token_url")?,
            redirect_uri: row.get("oauth_redirect_uri")?,
            scope: row.get("oauth_scope")?,
        },
        _ => return Err(pg::Error::Conversion),
    };
    Ok((
        RemoteMcp {
            reference: RemoteMcpRef {
                id: row.get("id")?,
                name: row.get("name")?,
                revision: Revision(num(row, "revision")?),
            },
            url: row.get("url")?,
            auth,
            has_key: row.get("has_key")?,
        },
        row.get("sealed")?,
    ))
}

pub(in super::super) fn active_remote_mcps(db: &Connection) -> Result<Vec<RemoteMcp>> {
    let mut stmt = db.prepare(&format!(
        "SELECT {REMOTE_MCP_COLS} FROM remote_mcps WHERE NOT deleted ORDER BY id NULLS FIRST"
    ))?;
    Ok(stmt
        .query_map([], |r| Ok(remote_mcp_row(r)?.0))?
        .collect::<pg::Result<Vec<_>>>()?)
}

pub(in super::super) fn load_remote_mcp(
    db: &Connection,
    id: &str,
) -> Result<Option<(RemoteMcp, Option<Vec<u8>>)>> {
    Ok(db
        .query_row(
            &format!("SELECT {REMOTE_MCP_COLS} FROM remote_mcps WHERE id=$1 AND NOT deleted"),
            [id],
            remote_mcp_row,
        )
        .optional()?)
}

pub(in super::super) fn remote_mcp_revision(db: &Connection, id: &str) -> Result<Option<u64>> {
    Ok(db
        .query_row(
            "SELECT revision::text AS revision FROM remote_mcps WHERE id=$1",
            [id],
            |r| num(r, "revision"),
        )
        .optional()?)
}

pub(in super::super) fn save_remote_mcp_row(
    tx: &Transaction<'_>,
    meta: &RemoteMcp,
    sealed: Option<Vec<u8>>,
) -> Result<()> {
    let (kind, h_name, h_bearer, c_id, a_url, t_url, r_uri, scope) = match &meta.auth {
        RemoteMcpAuth::None => ("none", None, None, None, None, None, None, None),
        RemoteMcpAuth::Header { name, bearer } => (
            "header",
            Some(name.clone()),
            Some(*bearer),
            None,
            None,
            None,
            None,
            None,
        ),
        RemoteMcpAuth::OAuth {
            client_id,
            authorization_url,
            token_url,
            redirect_uri,
            scope,
        } => (
            "oauth",
            None,
            None,
            Some(client_id.clone()),
            Some(authorization_url.clone()),
            Some(token_url.clone()),
            Some(redirect_uri.clone()),
            Some(scope.clone()),
        ),
    };
    tx.execute(
        "INSERT INTO remote_mcps(id,revision,deleted,name,url,auth_kind,header_name,header_bearer,
            oauth_client_id,oauth_auth_url,oauth_token_url,oauth_redirect_uri,oauth_scope,has_key,sealed)
         VALUES($1,$2,false,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
         ON CONFLICT(id) DO UPDATE SET revision=EXCLUDED.revision,deleted=false,name=EXCLUDED.name,
            url=EXCLUDED.url,auth_kind=EXCLUDED.auth_kind,header_name=EXCLUDED.header_name,
            header_bearer=EXCLUDED.header_bearer,oauth_client_id=EXCLUDED.oauth_client_id,
            oauth_auth_url=EXCLUDED.oauth_auth_url,oauth_token_url=EXCLUDED.oauth_token_url,
            oauth_redirect_uri=EXCLUDED.oauth_redirect_uri,oauth_scope=EXCLUDED.oauth_scope,
            has_key=EXCLUDED.has_key,sealed=EXCLUDED.sealed",
        params![
            meta.reference.id,
            meta.reference.revision.0,
            meta.reference.name,
            meta.url,
            kind,
            h_name,
            h_bearer,
            c_id,
            a_url,
            t_url,
            r_uri,
            scope,
            meta.has_key,
            sealed,
        ],
    )?;
    Ok(())
}

pub(in super::super) fn tombstone_remote_mcp(
    tx: &Transaction<'_>,
    id: &str,
    revision: Revision,
) -> Result<()> {
    tx.execute(
        "UPDATE remote_mcps SET revision=$2,deleted=true,name=NULL,url=NULL,auth_kind=NULL,
            header_name=NULL,header_bearer=NULL,oauth_client_id=NULL,oauth_auth_url=NULL,
            oauth_token_url=NULL,oauth_redirect_uri=NULL,oauth_scope=NULL,has_key=NULL,sealed=NULL
         WHERE id=$1",
        params![id, revision.0],
    )?;
    Ok(())
}
