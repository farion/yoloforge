use super::*;
use factory_protocol::skills::*;

pub(super) fn exists(db: &Connection, skill: &FactorySkillRef) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM factory_skill_versions WHERE id=$1 AND version=$2)",
        params![skill.id, skill.version],
        |row| row.get(0),
    )?)
}

#[cfg(test)]
#[path = "../../tests/unit/store/factory_skills/tests.rs"]
mod tests;

impl Store {
    pub fn factory_skill_catalog(&self) -> Result<Vec<FactorySkillSummary>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        super::catalog_storage::factory_skill_catalog(&db)
    }

    pub fn import_factory_skill(&self, body: ImportFactorySkill) -> Result<FactorySkillSummary> {
        self.mutate(body.request_id, "skills.factory.import", &body, |tx| {
            if !valid_repo_skill_id(&body.id) || body.id.len() > 40 || body.name.trim().is_empty()
                || body.name.len() > 80 || body.name.chars().any(char::is_control)
                || body.description.len() > 360 || body.description.trim().is_empty()
                || body.description.chars().any(char::is_control)
                || !valid_skill_files(&body.files)
            {
                return Err(StoreError::Invalid("Skill braucht eine gültige ID, Name, Beschreibung und sichere UTF-8-Dateien einschließlich SKILL.md"));
            }
            let version: u32 = tx.query_row("SELECT COALESCE(MAX(version),0) FROM factory_skill_versions WHERE id=$1",
                [&body.id], |r| r.get(0))?;
            if body.current_version != version {
                return Err(StoreError::RevisionConflict(Revision(u64::from(version))));
            }
            let count: u32 = tx.query_row("SELECT COUNT(DISTINCT id) FROM factory_skill_versions", [], |r| r.get(0))?;
            if version >= 32 || (version == 0 && count >= 32) {
                return Err(StoreError::Invalid("Maximal 32 Factory-Skills mit je 32 Versionen"));
            }
            let added_bytes: u64 = body.files.iter().map(|(k, v)| (k.len() + v.len()) as u64).sum();
            let bytes = super::catalog_storage::factory_skill_bytes(tx)?;
            if bytes.saturating_add(added_bytes) > 16 * 1024 * 1024 {
                return Err(StoreError::Invalid("Der Factory-Skill-Katalog hat das 16-MiB-Limit erreicht"));
            }
            let skill = FactorySkillSummary {
                reference:FactorySkillRef {id:body.id.clone(),version:version + 1},
                name:body.name.clone(), description:body.description.clone(), files:body.files.keys().cloned().collect(),
            };
            super::catalog_storage::insert_factory_skill(tx, &skill, &body.files)?;
            event(tx, "skills.factory.imported", skill.reference.id.clone(), &skill)?;
            Ok(skill)
        })
    }

    pub fn factory_skill_for_command(
        &self,
        runner: RunnerId,
        id: CommandId,
        skill: FactorySkillRef,
    ) -> Result<FactorySkillBundle> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let pair: Option<(String,String)> = db.query_row(
            "SELECT c.id, s.id FROM commands c JOIN streams s ON s.id=c.stream_id
             JOIN active_projects p ON p.id=s.project_id WHERE c.id=$1 AND c.runner_id=$2 AND c.state='accepted'",
            params![id.to_string(),runner.to_string()], |row| Ok((row.get(0)?,row.get(1)?)),
        ).optional()?;
        let (command, stream) = pair.ok_or(StoreError::NotFound)?;
        let command =
            super::command_storage::load(&db, command.parse().map_err(|_| StoreError::Internal)?)?;
        let stream =
            super::relational::load_stream(&db, stream.parse().map_err(|_| StoreError::Internal)?)?;
        if command.ownership_epoch != stream.ownership_epoch
            || stream.runner_id != runner
            || command
                .agent_spec
                .as_ref()
                .is_none_or(|a| a.read_only || !a.factory_skills.contains(&skill))
        {
            return Err(StoreError::NotFound);
        }
        super::catalog_storage::load_factory_skill_bundle(&db, skill)?.ok_or(StoreError::NotFound)
    }
}
