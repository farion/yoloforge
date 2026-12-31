//! Runner-owned native Claude catalogs, including their reasoning variants.
use super::*;

impl Store {
    pub(crate) fn observe_claude_catalog(
        &self,
        runner: RunnerId,
        catalog: ClaudeCatalog,
    ) -> Result<()> {
        let (catalog, details) = match catalog {
            ClaudeCatalog::Detailed(details)
                if details.len() <= 256
                    && details.iter().all(|(id, details)| {
                        valid_claude_model_id(id)
                            && crate::valid_text(&details.name, 1024)
                            && details.variants.len() <= 256
                            && details.variants.iter().all(|id| valid_claude_model_id(id))
                    }) =>
            {
                (
                    ClaudeCatalog::Models(details.keys().cloned().collect()),
                    Some(details),
                )
            }
            ClaudeCatalog::Detailed(_) => (ClaudeCatalog::Unavailable, None),
            catalog => (catalog, None),
        };
        let mut conn = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if super::super::runner_identities::is_removed(&tx, runner)? {
            return Ok(());
        }
        let key = runner.to_string();
        let was_ready = claude_catalog_ready(&tx, runner)?;
        let details_changed = if let Some(details) = &details {
            reasoning::claude_details(&tx, runner)? != *details
        } else {
            false
        };
        let mut changed = false;
        match catalog {
            ClaudeCatalog::Models(mut models)
                if models.len() <= 256 && models.iter().all(|id| valid_claude_model_id(id)) =>
            {
                models.sort_unstable();
                models.dedup();
                changed = claude_models(&tx, runner)? != models || details_changed;
                tx.execute(
                    "INSERT INTO claude_runner_catalogs VALUES($1,$2)
                    ON CONFLICT(runner_id) DO UPDATE SET verified_ms=excluded.verified_ms",
                    params![key, crate::unix_ms()],
                )?;
                if changed {
                    tx.execute(
                        "DELETE FROM claude_runner_models WHERE runner_id=$1",
                        [&key],
                    )?;
                    for model in models {
                        tx.execute(
                            "INSERT INTO claude_runner_models VALUES($1,$2)",
                            params![key, model],
                        )?;
                    }
                    if let Some(details) = &details {
                        reasoning::save_claude_details(&tx, runner, details)?;
                    }
                    tx.execute("UPDATE factory_model_settings SET revision=revision+1 WHERE id=1 AND claude_runner_id=$1", [&key])?;
                }
            }
            _ => {
                tx.execute("UPDATE claude_runner_catalogs SET verified_ms=0 WHERE runner_id=$1 AND verified_ms<>0", [&key])?;
            }
        }
        // Consent can predate the first catalog of the selected runner.
        let selected = claude_runner(&tx)?;
        let eligible = selected.is_none()
            && local_runner(&tx, runner)?
            && claude_catalog_ready(&tx, runner)?
            && !claude_models(&tx, runner)?.is_empty();
        if eligible {
            if let Some(mut settings) = factory(&tx)?
                .filter(|settings| bind_pending_claude_catalog(settings, selected, eligible))
            {
                tx.execute(
                    "UPDATE factory_model_settings SET claude_runner_id=$1 WHERE id=1",
                    [&key],
                )?;
                settings.revision.0 = settings
                    .revision
                    .0
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
                save_factory(&tx, &settings)?;
                let access = settings
                    .accesses
                    .iter_mut()
                    .find(|access| access.id == CLAUDE_AGENT_ACCESS)
                    .ok_or(StoreError::Internal)?;
                access.models = claude_models(&tx, runner)?;
                access.details = reasoning::claude_details(&tx, runner)?;
                event(&tx, "models.factory_changed", "factory".into(), &settings)?;
                changed = true;
            }
        }
        let ready_changed = was_ready != claude_catalog_ready(&tx, runner)?;
        if changed && selected == Some(runner) {
            notify_catalog_changed(&tx)?;
        }
        if changed || ready_changed {
            crate::store::scheduler::runner_inputs_changed(&tx, runner)?;
        }
        tx.commit()?;
        if changed || ready_changed {
            self.wake_scheduler();
        }
        Ok(())
    }
}
