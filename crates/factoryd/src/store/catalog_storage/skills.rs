use super::*;

pub(in super::super) fn load_project_skills(
    db: &Connection,
    project_id: ProjectId,
) -> Result<Option<ProjectSkills>> {
    let rev = db
        .query_row(
            "SELECT revision::text AS revision FROM project_skills WHERE project_id=$1",
            [project_id.to_string()],
            |row| Ok(Revision(num(row, "revision")?)),
        )
        .optional()?;
    let Some(revision) = rev else {
        return Ok(None);
    };
    let mut stmt = db.prepare(
        "SELECT skill_id FROM project_repo_skills WHERE project_id=$1 ORDER BY position",
    )?;
    let repo_skills = stmt
        .query_map([project_id.to_string()], |r| r.get(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut stmt = db.prepare(
        "SELECT skill_id,version FROM project_factory_skills WHERE project_id=$1 ORDER BY position",
    )?;
    let factory_skills = stmt
        .query_map([project_id.to_string()], |r| {
            Ok(FactorySkillRef {
                id: r.get(0)?,
                version: r.get(1)?,
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    Ok(Some(ProjectSkills {
        revision,
        repo_skills,
        factory_skills,
    }))
}

pub(in super::super) fn save_project_skills(
    tx: &Transaction<'_>,
    project_id: ProjectId,
    s: &ProjectSkills,
) -> Result<()> {
    tx.execute(
        "INSERT INTO project_skills(project_id,revision) VALUES($1,$2)
         ON CONFLICT(project_id) DO UPDATE SET revision=EXCLUDED.revision",
        params![project_id.to_string(), s.revision.0],
    )?;
    tx.execute(
        "DELETE FROM project_repo_skills WHERE project_id=$1",
        [project_id.to_string()],
    )?;
    tx.execute(
        "DELETE FROM project_factory_skills WHERE project_id=$1",
        [project_id.to_string()],
    )?;
    for (pos, skill) in s.repo_skills.iter().enumerate() {
        tx.execute(
            "INSERT INTO project_repo_skills(project_id,position,skill_id) VALUES($1,$2,$3)",
            params![project_id.to_string(), pos, skill],
        )?;
    }
    for (pos, skill) in s.factory_skills.iter().enumerate() {
        tx.execute(
            "INSERT INTO project_factory_skills(project_id,position,skill_id,version) VALUES($1,$2,$3,$4)",
            params![project_id.to_string(), pos, skill.id, skill.version],
        )?;
    }
    Ok(())
}

pub(in super::super) fn load_task_skills(
    db: &Connection,
    ticket_id: TicketId,
) -> Result<Option<super::super::skills::SkillProfile>> {
    let selected: Option<bool> = db
        .query_row(
            "SELECT repo_selected FROM task_skills WHERE ticket_id=$1",
            [ticket_id.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let Some(repo_selected) = selected else {
        return Ok(None);
    };
    let repo = if repo_selected {
        let mut stmt = db.prepare(
            "SELECT skill_id FROM task_repo_skills WHERE ticket_id=$1 ORDER BY position",
        )?;
        Some(
            stmt.query_map([ticket_id.to_string()], |r| r.get(0))?
                .collect::<pg::Result<Vec<_>>>()?,
        )
    } else {
        None
    };
    let mut stmt = db.prepare(
        "SELECT skill_id,version FROM task_factory_skills WHERE ticket_id=$1 ORDER BY position",
    )?;
    let factory = stmt
        .query_map([ticket_id.to_string()], |r| {
            Ok(FactorySkillRef {
                id: r.get(0)?,
                version: r.get(1)?,
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    Ok(Some(super::super::skills::SkillProfile { repo, factory }))
}

pub(in super::super) fn save_task_skills(
    tx: &Transaction<'_>,
    ticket_id: TicketId,
    s: &super::super::skills::SkillProfile,
) -> Result<()> {
    tx.execute(
        "INSERT INTO task_skills(ticket_id,repo_selected) VALUES($1,$2)
         ON CONFLICT(ticket_id) DO UPDATE SET repo_selected=EXCLUDED.repo_selected",
        params![ticket_id.to_string(), s.repo.is_some()],
    )?;
    tx.execute(
        "DELETE FROM task_repo_skills WHERE ticket_id=$1",
        [ticket_id.to_string()],
    )?;
    tx.execute(
        "DELETE FROM task_factory_skills WHERE ticket_id=$1",
        [ticket_id.to_string()],
    )?;
    for (pos, skill) in s.repo.as_deref().unwrap_or_default().iter().enumerate() {
        tx.execute(
            "INSERT INTO task_repo_skills(ticket_id,position,skill_id) VALUES($1,$2,$3)",
            params![ticket_id.to_string(), pos, skill],
        )?;
    }
    for (pos, skill) in s.factory.iter().enumerate() {
        tx.execute(
            "INSERT INTO task_factory_skills(ticket_id,position,skill_id,version) VALUES($1,$2,$3,$4)",
            params![ticket_id.to_string(), pos, skill.id, skill.version],
        )?;
    }
    Ok(())
}

pub(in super::super) fn factory_skill_catalog(db: &Connection) -> Result<Vec<FactorySkillSummary>> {
    let mut stmt = db.prepare(
        "SELECT id,version,name,description FROM factory_skill_versions ORDER BY id NULLS FIRST,version DESC NULLS LAST",
    )?;
    let mut items = stmt
        .query_map([], |r| {
            Ok(FactorySkillSummary {
                reference: FactorySkillRef {
                    id: r.get(0)?,
                    version: r.get(1)?,
                },
                name: r.get(2)?,
                description: r.get(3)?,
                files: Vec::new(),
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let mut idx = BTreeMap::new();
    for (i, item) in items.iter().enumerate() {
        idx.insert((item.reference.id.clone(), item.reference.version), i);
    }
    let mut stmt = db.prepare(
        "SELECT skill_id,version,path FROM factory_skill_files ORDER BY skill_id,version,position",
    )?;
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, u32>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (sid, ver, path) = row?;
        if let Some(&i) = idx.get(&(sid, ver)) {
            items[i].files.push(path);
        }
    }
    Ok(items)
}

pub(in super::super) fn factory_skill_bytes(db: &Connection) -> Result<u64> {
    Ok(db.query_row(
        "SELECT COALESCE(SUM(octet_length(content_utf8)+octet_length(path)),0)::bigint FROM factory_skill_files",
        [],
        |r| r.get(0),
    )?)
}

pub(in super::super) fn insert_factory_skill(
    tx: &Transaction<'_>,
    summary: &FactorySkillSummary,
    files: &BTreeMap<String, String>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO factory_skill_versions(id,version,name,description) VALUES($1,$2,$3,$4)",
        params![
            summary.reference.id,
            summary.reference.version,
            summary.name,
            summary.description
        ],
    )?;
    for (pos, (path, content)) in files.iter().enumerate() {
        tx.execute(
            "INSERT INTO factory_skill_files(skill_id,version,position,path,content_utf8) VALUES($1,$2,$3,$4,$5)",
            params![summary.reference.id, summary.reference.version, pos, path, content.as_bytes()],
        )?;
    }
    Ok(())
}

pub(in super::super) fn load_factory_skill_bundle(
    db: &Connection,
    skill: FactorySkillRef,
) -> Result<Option<factory_protocol::skills::FactorySkillBundle>> {
    let header: Option<(String, String)> = db
        .query_row(
            "SELECT name,description FROM factory_skill_versions WHERE id=$1 AND version=$2",
            params![skill.id, skill.version],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((name, description)) = header else {
        return Ok(None);
    };
    let mut stmt = db.prepare(
        "SELECT path,content_utf8 FROM factory_skill_files WHERE skill_id=$1 AND version=$2 ORDER BY position",
    )?;
    let mut files = BTreeMap::new();
    for row in stmt.query_map(params![skill.id, skill.version], |r| {
        let text = String::from_utf8(r.get::<_, Vec<u8>>(1)?).map_err(|_| pg::Error::Conversion)?;
        Ok((r.get::<_, String>(0)?, text))
    })? {
        let (path, text) = row?;
        files.insert(path, text);
    }
    Ok(Some(factory_protocol::skills::FactorySkillBundle {
        reference: skill,
        name,
        description,
        files,
    }))
}
