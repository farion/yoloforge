//! Global reads belong to the Factory connection, never to a window or dialog.
use super::*;
use factory_protocol::models::FactoryModelSettings;
use std::collections::BTreeMap;

#[derive(Clone)]
pub(crate) struct GlobalModels {
    pub setup: Result<Value, Failure>,
    pub settings: Option<Result<FactoryModelSettings, Failure>>,
    pub statuses: BTreeMap<String, Result<Value, Failure>>,
    pub errors: BTreeMap<String, String>,
}

impl CommonReadCache {
    pub(super) fn send_usage(&self, sender: &Sender) {
        if let Some((boot, value)) = &self.usage {
            if value.is_err() {
                if let Some(rows) = &self.usage_rows {
                    sender.send(Event::ProviderUsage(*boot, Ok(rows.clone())));
                }
            }
            sender.send(Event::ProviderUsage(*boot, value.clone()));
        }
    }
}

impl CommonReads {
    fn publish_models(&self, boot: BootId, mut value: GlobalModels) {
        let tasks = self.tasks.lock().unwrap();
        if tasks.boot.is_some_and(|active| active != boot) {
            return;
        }
        let mut cache = self.cached.lock().unwrap();
        if let Some((previous_boot, previous)) = &cache.models {
            if *previous_boot == boot {
                fn retain<T: Clone>(
                    next: &mut Result<T, Failure>,
                    old: &Result<T, Failure>,
                    errors: &mut BTreeMap<String, String>,
                    key: &str,
                ) {
                    if let Err(error) = next {
                        errors.insert(key.into(), error.message.clone());
                        if let Ok(value) = old {
                            *next = Ok(value.clone());
                        }
                    }
                }
                retain(
                    &mut value.setup,
                    &previous.setup,
                    &mut value.errors,
                    "setup",
                );
                if value.errors.contains_key("setup") && value.settings.is_none() {
                    value.settings.clone_from(&previous.settings);
                    value.statuses.clone_from(&previous.statuses);
                }
                if let (Some(next), Some(old)) = (&mut value.settings, &previous.settings) {
                    retain(next, old, &mut value.errors, "settings");
                }
                if value.settings.as_ref().is_some_and(Result::is_err)
                    || value.errors.contains_key("settings")
                {
                    value.statuses.clone_from(&previous.statuses);
                } else {
                    for (id, status) in &mut value.statuses {
                        if let Some(old) = previous.statuses.get(id) {
                            retain(status, old, &mut value.errors, id);
                        }
                    }
                }
            }
        }
        cache.models = Some((boot, value.clone()));
        each_reader(&self.subscribers, |reader| {
            reader
                .sender
                .send(Event::GlobalModels(boot, Box::new(value.clone())))
        });
    }

    fn publish_usage(
        &self,
        boot: BootId,
        value: Result<Vec<provider_usage::ProviderUsage>, Failure>,
    ) {
        let tasks = self.tasks.lock().unwrap();
        if tasks.boot.is_some_and(|active| active != boot) {
            return;
        }
        let mut cache = self.cached.lock().unwrap();
        // A newly opened window receives the same last successful observation
        // and the same error as existing windows, not a different empty cache.
        if let Ok(rows) = &value {
            cache.usage_rows = Some(rows.clone());
        }
        cache.usage = Some((boot, value.clone()));
        each_reader(&self.subscribers, |reader| {
            reader
                .sender
                .send(Event::ProviderUsage(boot, value.clone()))
        });
    }

    pub(super) fn start_globals(
        self: &std::sync::Arc<Self>,
        tasks: &mut CommonReadTasks,
        boot: BootId,
        client: &FactoryClient,
    ) {
        if tasks
            .models
            .as_ref()
            .is_none_or(|task| task.0.is_finished())
        {
            let common = std::sync::Arc::downgrade(self);
            let client = client.clone();
            // The first read covers all invalidations before this subscription,
            // including those accumulated while the Factory was offline.
            let mut changed = self.models_changed.subscribe();
            tasks.models = Some(AbortTask(tokio::spawn(async move {
                loop {
                    let setup =
                        perform_request(&client, "GET", "/v1/model-settings/setup", &Value::Null)
                            .await;
                    let settings = if setup.as_ref().is_ok_and(|value| value["managed"] == true) {
                        Some(
                            perform_request(&client, "GET", "/v1/model-settings", &Value::Null)
                                .await
                                .and_then(decode_integration::<FactoryModelSettings>),
                        )
                    } else {
                        None
                    };
                    let mut reads = tokio::task::JoinSet::new();
                    if let Some(Ok(settings)) = &settings {
                        for access in &settings.accesses {
                            let id = access.id.clone();
                            let client = client.clone();
                            reads.spawn(async move {
                                let path = format!("/v1/model-settings/accesses/{id}/status");
                                (
                                    id,
                                    perform_request(&client, "GET", &path, &Value::Null).await,
                                )
                            });
                        }
                    }
                    let mut statuses = BTreeMap::new();
                    while let Some(Ok((id, status))) = reads.join_next().await {
                        statuses.insert(id, status);
                    }
                    let checking = statuses.values().any(|status| {
                        status
                            .as_ref()
                            .is_ok_and(|value| value["state"] == "checking")
                    });
                    let failed = setup.is_err()
                        || settings.as_ref().is_some_and(Result::is_err)
                        || statuses.values().any(Result::is_err);
                    let Some(common) = common.upgrade() else {
                        return;
                    };
                    common.publish_models(
                        boot,
                        GlobalModels {
                            setup,
                            settings,
                            statuses,
                            errors: BTreeMap::new(),
                        },
                    );
                    drop(common);
                    tokio::select! {
                        result = changed.changed() => if result.is_err() {return;},
                        _ = tokio::time::sleep(Duration::from_secs(if checking { 1 } else if failed { 10 } else { 60 })) => {},
                    }
                }
            })));
        }
        if tasks.usage.as_ref().is_none_or(|task| task.0.is_finished()) {
            let common = std::sync::Arc::downgrade(self);
            let client = client.clone();
            let mut changed = self.usage_changed.subscribe();
            tasks.usage = Some(AbortTask(tokio::spawn(async move {
                loop {
                    let value = read_provider_usage(&client).await;
                    let Some(common) = common.upgrade() else {
                        return;
                    };
                    common.publish_usage(boot, value);
                    drop(common);
                    // This reads the Factory's background-produced observation,
                    // not the provider. Provider sampling keeps its own cadence.
                    tokio::select! {
                        result = changed.changed() => if result.is_err() {return;},
                        _ = tokio::time::sleep(Duration::from_secs(10)) => {},
                    }
                }
            })));
        }
    }

    pub(super) fn send_view(
        &self,
        sender: &Sender,
        query: desktop_reads::ViewQuery,
        mut view: desktop_reads::ViewResponse,
        windows: Vec<crate::scroll_window::PageView>,
    ) {
        // Serialize with presence publication: a late project response must not
        // replace global infrastructure with its independently sampled state.
        let tasks = self.tasks.lock().unwrap();
        if tasks
            .boot
            .is_some_and(|active| active != view.snapshot.boot_id)
        {
            return;
        }
        let cache = self.cached.lock().unwrap();
        if cache.presence_error.is_some() {
            return;
        }
        if let Some(presence) = &cache.presence {
            view.snapshot.runners.clone_from(&presence.runners);
            view.snapshot
                .server_resources
                .clone_from(&presence.server_resources);
        }
        sender.send(Event::DesktopView(query, view, windows));
    }

    pub(super) fn has_presence(&self) -> bool {
        let cache = self.cached.lock().unwrap();
        cache.presence.is_some() || cache.presence_error.is_some()
    }
}

#[cfg(test)]
#[path = "../../tests/unit/backend/global_reads_tests.rs"]
mod tests;

impl Backend {
    pub(crate) fn refresh_global_models(&self) {
        self.shared.borrow().reads.models_changed.send_replace(());
    }

    pub(crate) fn invalidate_provider_usage(&self, alias: &str) {
        let shared = self.shared.borrow();
        let common = &shared.reads;
        {
            let mut cache = common.cached.lock().unwrap();
            if let Some(rows) = &mut cache.usage_rows {
                rows.retain(|row| row.access_id != alias);
            }
            if let Some((_, Ok(rows))) = &mut cache.usage {
                rows.retain(|row| row.access_id != alias);
            }
            each_reader(&common.subscribers, |reader| {
                cache.send_usage(&reader.sender)
            });
        }
        common.usage_changed.send_replace(());
    }
}
