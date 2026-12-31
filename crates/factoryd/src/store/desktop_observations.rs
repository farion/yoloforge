//! Rebuildable, atomic UI read model. No request computes or schedules it.
use super::*;
use factory_protocol::desktop_reads::{
    IntentCounts, NavigationCounts, OverviewCounts, ProjectPickerEntry,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct Observation {
    pub overview: project_sync::Overview,
    pub releasing: BTreeSet<(RunnerId, RegistrationId)>,
    pub activity: desktop::RunnerObservation,
    pub aggregates: Aggregates,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Aggregates {
    pub ranks: BTreeMap<ProjectId, i32>,
    pub navigation: BTreeMap<ProjectId, NavigationCounts>,
    pub counts: BTreeMap<ProjectId, IntentCounts>,
    pub picker: BTreeMap<ProjectId, ProjectPickerEntry>,
    pub all_attention: ProjectPickerEntry,
    pub overview_counts: BTreeMap<Option<ProjectId>, OverviewCounts>,
}

impl Aggregates {
    pub(super) fn intent_counts(&self, project: ProjectId) -> Option<IntentCounts> {
        self.counts
            .get(&project)
            .filter(|counts| counts.project_id == project)
            .cloned()
    }

    pub fn navigation(
        &self,
        project: ProjectId,
        overview: Option<ProjectId>,
    ) -> Option<NavigationCounts> {
        let mut navigation = self.navigation.get(&project)?.clone();
        let attention = overview
            .and_then(|id| self.picker.get(&id))
            .unwrap_or(&self.all_attention);
        navigation.overview_attention = attention.overview_attention;
        navigation.overview_waiting_acceptance = attention.overview_waiting_acceptance;
        navigation.overview_wait_yellow_at_ms = attention.overview_wait_yellow_at_ms;
        Some(navigation)
    }
}

impl Store {
    pub(crate) fn observed_desktop(&self) -> Option<Arc<Observation>> {
        self.4.lock().ok()?.desktop.clone()
    }

    pub(crate) fn refresh_desktop_observations(
        &self,
        runners: Vec<String>,
        online: Vec<String>,
        changed: &BTreeSet<ProjectId>,
    ) -> Result<()> {
        let Some(mut db) = self.0.try_desktop_observation() else {
            return Err(StoreError::WorkConflict);
        };
        let tx = db.read_transaction()?;
        let previous = self.observed_desktop();
        let overview =
            project_sync::Overview::refresh(&tx, previous.as_ref().map(|p| &p.overview), changed)?;
        let releasing = self.active_release_runners_in(&tx)?;
        let activity = self.runner_activity_in(&tx, runners)?;
        let aggregates = desktop_reads::aggregate_observations(
            &tx,
            &online,
            changed,
            previous.as_ref().map(|previous| &previous.aggregates),
        )?;
        let remaining = self.refresh_integration_observations(&tx, changed)?;
        tx.commit()?;
        let observation = Arc::new(Observation {
            overview,
            releasing,
            activity,
            aggregates,
        });
        // Publish a complete snapshot once. On errors, retain the previous
        // snapshot while the independently running worker retries.
        {
            let mut cache = self.4.lock().map_err(|_| StoreError::Internal)?;
            if cache
                .desktop
                .as_ref()
                .is_none_or(|previous| previous.aggregates != observation.aggregates)
            {
                cache.desktop_generation = cache
                    .desktop_generation
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
            }
            cache.desktop = Some(observation);
        }
        drop(db);
        self.publish_desktop_observations()?;
        self.continue_integration_observations(remaining)
    }

    pub(super) fn publish_desktop_observations(&self) -> Result<()> {
        let generation = {
            let cache = self.4.lock().map_err(|_| StoreError::Internal)?;
            if cache.desktop_generation == cache.desktop_published_generation {
                return Ok(());
            }
            cache.desktop_generation
        };
        let mut db = self.0.background("desktop")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        event(
            &tx,
            "desktop.aggregates",
            "desktop".into(),
            &Revision(generation),
        )?;
        tx.commit()?;
        self.4
            .lock()
            .map_err(|_| StoreError::Internal)?
            .desktop_published_generation = generation;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/desktop_observations/tests.rs"]
mod tests;
