use super::*;

impl Store {
    pub(crate) fn update_model_access(
        &self,
        alias: &str,
        name: &str,
        credential: Option<&str>,
    ) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut settings = factory(&tx)?.ok_or(StoreError::NotFound)?;
        rename_model_access(&mut settings, alias, name)?;
        if let Some(credential) = credential {
            let old: String = tx
                .query_row(
                    "SELECT credential_id FROM model_access_bindings WHERE access_id=$1",
                    [alias],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(StoreError::NotFound)?;
            tx.execute(
                "UPDATE model_access_bindings SET credential_id=$2 WHERE access_id=$1",
                params![alias, credential],
            )?;
            if tx.execute("INSERT INTO model_credential_cleanup(credential_id)
                SELECT $1 WHERE NOT EXISTS(SELECT 1 FROM model_access_bindings WHERE credential_id=$1)
                ON CONFLICT DO NOTHING", [&old])?>0 {notify_credential_cleanup(&tx)?;}
        }
        settings.revision.0 = settings
            .revision
            .0
            .checked_add(1)
            .ok_or(StoreError::Internal)?;
        save_factory(&tx, &settings)?;
        event(&tx, "models.factory_changed", "factory".into(), &settings)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn remove_model_access(
        &self,
        alias: &str,
    ) -> Result<(FactoryModelSettings, Option<String>)> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut settings = factory(&tx)?.ok_or(StoreError::NotFound)?;
        if !settings.accesses.iter().any(|access| access.id == alias) {
            return Ok((settings, None));
        }
        let in_use: bool = tx.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM task_models m
                JOIN tickets t ON t.id=m.ticket_id
                JOIN active_projects p ON p.id=t.project_id
                WHERE factory_intent_lifecycle(t.status) NOT IN ('done','cancelled')
                AND $1 IN (m.override_access_id,m.orchestrator_access_id,m.implementer_access_id,
                    m.reviewer_access_id,m.supervisor_access_id,m.memorizer_access_id)
             )",
            [alias],
            |row| row.get(0),
        )?;
        if in_use {
            return Err(StoreError::Invalid(
                "Dieser Modellzugang wird noch von offenen Intents verwendet.",
            ));
        }
        settings.accesses.retain(|access| access.id != alias);
        if settings
            .default_model
            .as_ref()
            .is_some_and(|model| model.access_id == alias)
        {
            settings.default_model = None;
        }
        clear_role_accesses(&mut settings.roles, alias);
        settings.revision.0 = settings
            .revision
            .0
            .checked_add(1)
            .ok_or(StoreError::Internal)?;
        if alias == CLAUDE_AGENT_ACCESS {
            tx.execute(
                "UPDATE factory_model_settings SET claude_runner_id=NULL WHERE id=1",
                [],
            )?;
        }
        save_factory(&tx, &settings)?;
        for (id, mut project) in super::super::catalog_storage::all_project_models(&tx)? {
            if clear_role_accesses(&mut project.roles, alias) {
                project.revision.0 = project
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                super::super::catalog_storage::save_project_models(&tx, &id, &project)?;
                event(&tx, "models.project_changed", id, &project)?;
            }
        }
        let mut credential: Option<String> = tx
            .query_row(
                "DELETE FROM model_access_bindings WHERE access_id=$1 RETURNING credential_id",
                [alias],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = &credential {
            let shared = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM model_access_bindings WHERE credential_id=$1)",
                [id],
                |r| r.get::<_, bool>(0),
            )?;
            if shared {
                credential = None;
            } else {
                if tx.execute("INSERT INTO model_credential_cleanup(credential_id) VALUES($1) ON CONFLICT DO NOTHING", [id])?>0 {
                    notify_credential_cleanup(&tx)?;
                }
            }
        }
        event(&tx, "models.factory_changed", "factory".into(), &settings)?;
        tx.commit()?;
        Ok((settings, credential))
    }

    pub(crate) fn model_credentials_to_clean(&self) -> Result<Vec<String>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let mut query = db.prepare("SELECT credential_id FROM model_credential_cleanup c
            WHERE NOT EXISTS(SELECT 1 FROM model_access_bindings b WHERE b.credential_id=c.credential_id)
            ORDER BY c.rowid NULLS FIRST LIMIT 16")?;
        let ids = query
            .query_map([], |row| row.get(0))?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(ids)
    }

    pub(crate) fn finish_model_credential_cleanup(&self, id: &str) -> Result<()> {
        self.0.get().map_err(|_| StoreError::Internal)?.execute(
            "DELETE FROM model_credential_cleanup WHERE credential_id=$1",
            [id],
        )?;
        Ok(())
    }

    pub(crate) fn add_connected_model_access(
        &self,
        access: ModelAccess,
        credential: &str,
    ) -> Result<Option<ModelSelection>> {
        self.add_model_access(access, Some(credential), None)
    }

    pub(crate) fn add_oauth_access(
        &self,
        access: ModelAccess,
        credential: &str,
        attempt: &str,
    ) -> Result<Option<ModelSelection>> {
        self.add_model_access(access, Some(credential), Some(attempt))
    }

    pub(crate) fn add_opencode_free_access(
        &self,
        access: ModelAccess,
    ) -> Result<Option<ModelSelection>> {
        debug_assert_eq!(access.id, OPENCODE_FREE_ACCESS);
        self.add_model_access(access, None, None)
    }

    pub(crate) fn save_claude_agent_access(
        &self,
        name: String,
        runner: Option<RunnerId>,
    ) -> Result<()> {
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut settings = factory(&tx)?.ok_or(StoreError::Internal)?;
        let current_runner = claude_runner(&tx)?;
        let runner = runner.or(current_runner);
        if current_runner == runner
            && settings
                .accesses
                .iter()
                .any(|a| a.id == CLAUDE_AGENT_ACCESS && a.name == name)
        {
            return Ok(());
        }
        if let Some(runner) = runner.filter(|runner| current_runner != Some(*runner)) {
            if !local_runner(&tx, runner)?
                || !claude_catalog_ready(&tx, runner)?
                || claude_models(&tx, runner)?.is_empty()
            {
                return Err(StoreError::Invalid(
                    "Der gewählte lokale Runner meldet keine Claude-Agent-Modelle.",
                ));
            }
        }
        let exists = settings
            .accesses
            .iter()
            .any(|a| a.id == CLAUDE_AGENT_ACCESS);
        if settings.accesses.iter().any(|a| {
            a.id != CLAUDE_AGENT_ACCESS && a.name.trim().to_lowercase() == name.to_lowercase()
        }) || (!exists && settings.accesses.len() >= 64)
        {
            return Err(StoreError::WorkConflict);
        }
        let models = runner
            .map(|runner| claude_models(&tx, runner))
            .transpose()?
            .unwrap_or_default();
        if let Some(access) = settings
            .accesses
            .iter_mut()
            .find(|a| a.id == CLAUDE_AGENT_ACCESS)
        {
            access.name = name;
            access.models = models;
        } else {
            settings.accesses.push(ModelAccess {
                details: Default::default(),
                id: CLAUDE_AGENT_ACCESS.into(),
                name,
                models,
                transports: Default::default(),
            });
        }
        settings.revision.0 = settings
            .revision
            .0
            .checked_add(1)
            .ok_or(StoreError::Internal)?;
        save_factory(&tx, &settings)?;
        tx.execute(
            "UPDATE factory_model_settings SET claude_runner_id=$1 WHERE id=1",
            [runner.map(|runner| runner.to_string())],
        )?;
        event(&tx, "models.factory_changed", "factory".into(), &settings)?;
        tx.commit()?;
        self.wake_scheduler();
        Ok(())
    }

    fn add_model_access(
        &self,
        access: ModelAccess,
        credential: Option<&str>,
        attempt: Option<&str>,
    ) -> Result<Option<ModelSelection>> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut settings = factory(&tx)?.ok_or(StoreError::Internal)?;
        if settings.accesses.len() >= 64
            || settings.accesses.iter().any(|a| {
                a.id == access.id || a.name.trim().to_lowercase() == access.name.to_lowercase()
            })
        {
            return Err(StoreError::WorkConflict);
        }
        let already_connected = settings
            .accesses
            .iter()
            .any(|a| a.id == OPENCODE_FREE_ACCESS)
            || tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM model_access_bindings)",
                [],
                |r| r.get::<_, bool>(0),
            )?;
        let automatic_default = if access.id != CLAUDE_AGENT_ACCESS
            && !already_connected
            && settings.default_model.is_none()
        {
            access.models.first().map(|model_id| ModelSelection {
                access_id: access.id.clone(),
                model_id: model_id.clone(),
            })
        } else {
            None
        };
        if let Some(default) = &automatic_default {
            settings.default_model = Some(default.clone());
            pin_legacy_tasks(&tx, default)?;
        }
        if let Some(credential) = credential {
            tx.execute(
                "INSERT INTO model_access_bindings(access_id,credential_id) VALUES($1,$2)",
                params![access.id, credential],
            )?;
        }
        settings.revision.0 = settings
            .revision
            .0
            .checked_add(1)
            .ok_or(StoreError::Internal)?;
        event(&tx, "models.access_bound", access.id.clone(), &access)?;
        if let Some(attempt) = attempt {
            save_oauth_outcome(
                &tx,
                &access.id,
                attempt,
                &serde_json::json!({"connected":true, "automatic_default":automatic_default}),
            )?;
        }
        settings.accesses.push(access);
        if automatic_default.is_some() {
            event(&tx, "models.factory_changed", "factory".into(), &settings)?;
        }
        save_factory(&tx, &settings)?;
        tx.commit()?;
        Ok(automatic_default)
    }
    pub fn enable_model_settings(&self) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        super::super::catalog_storage::enable_factory_models(&db)
    }
    /// Binding and model allowlist must come from the same catalog revision.
    pub(crate) fn native_model_grant(
        &self,
        alias: &str,
    ) -> Result<Option<(Option<String>, Vec<String>)>> {
        let db = self.0.read().map_err(|_| StoreError::Internal)?;
        Ok(db
            .query_row(
                "SELECT b.credential_id,ARRAY(
                SELECT m.model_id FROM factory_model_access_models m
                WHERE m.access_id=a.access_id ORDER BY m.position)
            FROM factory_model_accesses a LEFT JOIN model_access_bindings b USING(access_id)
            WHERE a.access_id=$1 AND EXISTS(SELECT 1 FROM factory_model_settings WHERE id=1)",
                [alias],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    pub(crate) fn model_binding(&self, alias: &str) -> Result<Option<String>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(db
            .query_row(
                "SELECT credential_id FROM model_access_bindings WHERE access_id=$1",
                [alias],
                |row| row.get(0),
            )
            .optional()?)
    }
    pub(crate) fn model_bindings(&self) -> Result<HashSet<String>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let mut statement = db.prepare("SELECT access_id FROM model_access_bindings")?;
        let rows = statement.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<pg::Result<_>>()?)
    }

    pub(crate) fn bind_model_access(
        &self,
        alias: &str,
        credential: &str,
        previous: Option<&str>,
        attempt: &str,
    ) -> Result<()> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !factory(&tx)?
            .is_some_and(|catalog| catalog.accesses.iter().any(|access| access.id == alias))
        {
            return Err(StoreError::NotFound);
        }
        let changed = if let Some(previous) = previous {
            tx.execute("UPDATE model_access_bindings SET credential_id=$2 WHERE access_id=$1 AND credential_id=$3
                AND NOT EXISTS(SELECT 1 FROM model_access_bindings other WHERE other.credential_id=$2 AND other.access_id<>$1)",
                params![alias, credential, previous])?
        } else {
            tx.execute("INSERT INTO model_access_bindings(access_id,credential_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
                params![alias, credential])?
        };
        if changed != 1 {
            return Err(StoreError::WorkConflict);
        }
        event(
            &tx,
            "models.access_bound",
            alias.into(),
            &serde_json::json!({"access_id":alias}),
        )?;
        save_oauth_outcome(&tx, alias, attempt, &serde_json::json!({"connected":true}))?;
        notify_catalog_changed(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn begin_oauth_completion(&self, access: &str, attempt: &str) -> Result<bool> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        Ok(db.execute("INSERT INTO model_oauth_completions(access_id,attempt_id,created_ms) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
            params![access, attempt, crate::unix_ms()])? == 1)
    }

    pub(crate) fn oauth_completion(
        &self,
        access: &str,
        attempt: &str,
    ) -> Result<Option<Option<serde_json::Value>>> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        super::super::catalog_storage::load_oauth_outcome(&db, access, attempt)
    }

    pub(crate) fn record_oauth_outcome(
        &self,
        access: &str,
        attempt: &str,
        result: &serde_json::Value,
    ) -> Result<()> {
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        db.execute("INSERT INTO model_oauth_completions(access_id,attempt_id,created_ms) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
            params![access, attempt, crate::unix_ms()])?;
        save_oauth_outcome(&db, access, attempt, result)
    }
}
