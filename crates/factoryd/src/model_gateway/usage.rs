use super::*;
use factory_protocol::{models::{CLAUDE_AGENT_ACCESS, OPENCODE_FREE_ACCESS},
    provider_usage::{ProviderUsage, UsageIssue, UsageWindow}};
use std::time::Instant;

// Quota inventory and health checks are not command admission or prompt delivery.
// In particular, do not reload the relational model catalog once per second.
const CHECK_INTERVAL: Duration = Duration::from_secs(10);

pub(super) struct Cached {
    sampled: Option<Instant>,
    loading: bool,
    value: ProviderUsage,
}

#[derive(Default)]
pub(super) struct UsageView {
    // Opaque binding IDs, never credential values. A reconnect fences late data.
    identity: Option<(factory_core::Revision,BTreeMap<String,String>)>,
    sampled: Option<Instant>,
    loading: bool,
    rows: Vec<ProviderUsage>,
    failed: bool,
}

type UsageIdentity=(factory_core::Revision,BTreeMap<String,String>);
impl UsageView {
    fn begin(&mut self, identity: &UsageIdentity) -> bool {
        if self.identity.as_ref()!=Some(identity) {
            *self=Self {identity:Some(identity.clone()),..Default::default()};
        }
        let interval=if self.failed || self.rows.is_empty()
            || self.rows.iter().any(|row|row.checked_unix_ms.is_none() && row.issue.is_none()) {
                CHECK_INTERVAL
            } else {Duration::from_secs(30)};
        if self.loading || self.sampled.is_some_and(|sampled|sampled.elapsed()<interval) {return false;}
        self.loading=true;
        true
    }

    fn finish(&mut self, identity:&UsageIdentity, rows:Option<Vec<ProviderUsage>>) -> bool {
        if self.identity.as_ref()!=Some(identity) {return false;}
        if let Some(rows)=rows {self.rows=rows;self.failed=false;} else {self.failed=true;}
        self.loading=false;
        self.sampled=Some(Instant::now());
        true
    }
}

fn refresh_interval(value: &ProviderUsage) -> Duration {
    if matches!(value.issue,
        Some(UsageIssue::RequestFailed | UsageIssue::AuthenticationRequired)) {CHECK_INTERVAL}
        else {Duration::from_secs(30)}
}

fn bound_provider<'a>(alias: &str, entry: &'a Entry) -> Option<&'a str> {
    if let Some(provider)=KeyModelProvider::from_access_id(alias) {
        return (entry.integration_id==provider.integration() && entry.value["type"]=="key")
            .then_some(entry.integration_id.as_str());
    }
    if is_copilot_access(alias) {
        return (entry.integration_id==COPILOT_INTEGRATION && entry.value["type"]=="oauth")
            .then_some(entry.integration_id.as_str());
    }
    // Match access_status/native_tokens, including aliases created before
    // UUID-scoped native provider configuration was introduced.
    (entry.integration_id=="openai" && entry.value["type"]=="oauth").then_some("openai")
}

fn windows(value: &Value, scope: Option<String>) -> Vec<UsageWindow> {
    ["primary_window","secondary_window"].into_iter().filter_map(|key| {
        let window=&value[key];
        let used=window["used_percent"].as_f64().filter(|used|used.is_finite() && (0.0..=100.0).contains(used))?;
        Some(UsageWindow {
            scope:scope.clone(),
            duration_seconds:window["limit_window_seconds"].as_u64().filter(|seconds|*seconds>0)?,
            remaining_percent:100.0-used,
            resets_unix_ms:window["reset_at"].as_u64().and_then(|seconds|seconds.checked_mul(1000)),
        })
    }).collect()
}

fn parse(value: &Value, now: u64) -> ProviderUsage {
    let mut result=ProviderUsage {
        plan:value["plan_type"].as_str().map(str::to_owned),
        windows:windows(&value["rate_limit"],None),
        checked_unix_ms:Some(now),..Default::default()
    };
    for limit in value["additional_rate_limits"].as_array().into_iter().flatten() {
        let name=limit["limit_name"].as_str().or(limit["metered_feature"].as_str()).unwrap_or("Model");
        result.windows.extend(windows(&limit["rate_limit"],Some(name.into())));
    }
    if result.windows.iter().all(|window|window.scope.is_some()) {
        result.issue=Some(UsageIssue::NotReported);
    }
    result
}

impl Gateway {
    pub(crate) fn start_usage_refresh(&self, store: Store, stopping: Arc<std::sync::atomic::AtomicBool>) {
        let Ok(runtime)=tokio::runtime::Handle::try_current() else {return;};
        self.start_google_usage(store.clone(),stopping.clone());
        let gateway=self.clone();
        runtime.spawn(async move {
            let mut timer=tokio::time::interval(CHECK_INTERVAL);
            timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                timer.tick().await;
                if stopping.load(std::sync::atomic::Ordering::Relaxed) {break;}
                let _=gateway.refresh_usage_inventory(store.clone()).await;
                // Refresh each account independently of inventory and UI polling.
                let ids=gateway.0.usage_cache.lock().await.keys().cloned().collect::<Vec<_>>();
                for id in ids {gateway.refresh_usage_sample(&id).await;}
            }
        });
    }

    async fn refresh_usage_sample(&self, id: &str) {
        let mut cache=self.0.usage_cache.lock().await;
        let Some(entry)=cache.get_mut(id) else {return;};
        if entry.loading || entry.sampled.is_some_and(|sampled|sampled.elapsed()<refresh_interval(&entry.value)) {return;}
        entry.loading=true;
        let gateway=self.clone();
        let credential=id.to_owned();
        tokio::spawn(async move {
            let value=gateway.sample_usage(&credential).await;
            if let Some(entry)=gateway.0.usage_cache.lock().await.get_mut(&credential) {
                entry.value=value;
                entry.loading=false;
                entry.sampled=Some(Instant::now());
            }
        });
    }

    async fn sample_usage(&self, id: &str) -> ProviderUsage {
        match self.native_snapshot(id).await {
            Ok(auth)=>fetch_usage(&self.0.client,"https://chatgpt.com/backend-api/wham/usage",
                auth["credential"]["access"].as_str().unwrap_or_default(),
                auth["credential"]["accountID"].as_str().unwrap_or_default()).await,
            Err(issue)=>ProviderUsage {issue:Some(issue),
                checked_unix_ms:Some(crate::unix_ms()),..Default::default()},
        }
    }

    async fn refresh_usage_inventory(&self, store: Store) -> Result<()> {
        let (catalog,bindings)=tokio::task::spawn_blocking({
            let store=store.clone();
            move ||store.model_usage_inputs()
        }).await?.map_err(|error|anyhow::anyhow!("Model catalog: {error:?}"))?;
        let mut view=self.0.usage_view.lock().await;
        let identity=(catalog.revision,bindings.clone());
        if view.begin(&identity) {
            let gateway=self.clone();
            tokio::spawn(async move {
                let started=Instant::now();
                let result=tokio::time::timeout(Duration::from_secs(15),gateway.load_provider_usage(catalog,bindings)).await;
                if crate::read_diagnostics::enabled() {
                    eprintln!("factory_read_work operation=provider_usage duration_us={} succeeded={}",
                        started.elapsed().as_micros(),matches!(&result,Ok(Ok(_))));
                }
                let mut view=gateway.0.usage_view.lock().await;
                view.finish(&identity,result.ok().and_then(Result::ok));
            });
        }
        Ok(())
    }

    pub(crate) async fn provider_usage(&self, store: Store, claude: Option<ProviderUsage>) -> Result<Vec<ProviderUsage>> {
        let (catalog,bindings)=tokio::task::spawn_blocking(move ||store.model_usage_inputs())
            .await?.map_err(|error|anyhow::anyhow!("Model catalog: {error:?}"))?;
        let view=self.0.usage_view.lock().await;
        let cache=self.0.usage_cache.lock().await;
        let mut rows=usage_rows(catalog,bindings,&view,&cache,claude);
        drop(cache);
        drop(view);
        self.overlay_google_usage(&mut rows).await;
        Ok(rows)
    }

    async fn load_provider_usage(&self, catalog: factory_protocol::models::FactoryModelSettings,
        bindings: BTreeMap<String,String>) -> Result<Vec<ProviderUsage>> {
        let entries=self.entries().await.context("Native credential store unavailable")?;
        let mut rows=Vec::new();
        // Single flight across desktop/Android clients. Cache contains quotas
        // only, no tokens, login copies, database tables or per-client counters.
        for access in catalog.accesses {
            let mut row=ProviderUsage {access_id:access.id.clone(),name:access.name,
                provider_id:access.id.clone(),..Default::default()};
            if access.id == CLAUDE_AGENT_ACCESS {
                // Runner telemetry is overlaid directly by the read endpoint.
                row.issue=Some(UsageIssue::RequestFailed);
                rows.push(row);
                continue;
            }
            if access.id == OPENCODE_FREE_ACCESS {
                row.issue=Some(UsageIssue::NotReported);
                rows.push(row);
                continue;
            }
            let Some(id)=bindings.get(&access.id) else {continue;};
            let Some(provider)=entries.iter().find(|entry|entry.id==*id)
                .and_then(|entry|bound_provider(&access.id,entry)) else {continue;};
            row.provider_id=provider.to_owned();
            if provider=="openai" {
                let mut cache=self.0.usage_cache.lock().await;
                let entry=cache.entry(id.clone()).or_insert_with(||Cached {
                    sampled:None,loading:false,value:ProviderUsage::default()});
                row.plan=entry.value.plan.clone();
                row.windows=entry.value.windows.clone();
                row.checked_unix_ms=entry.value.checked_unix_ms;
                row.issue=entry.value.issue;
            } else { row.issue=Some(UsageIssue::NotReported); }
            rows.push(row);
        }
        self.0.usage_cache.lock().await.retain(|id,_|entries.iter().any(|entry|entry.id==*id));
        Ok(rows)
    }
}

fn usage_rows(catalog: factory_protocol::models::FactoryModelSettings, bindings: BTreeMap<String,String>,
    view: &UsageView, cache: &BTreeMap<String,Cached>, claude: Option<ProviderUsage>) -> Vec<ProviderUsage> {
    let current=view.identity.as_ref()==Some(&(catalog.revision,bindings.clone()));
    catalog.accesses.into_iter().map(|access| {
        let mut row=if current {view.rows.iter().find(|row|row.access_id==access.id).cloned().unwrap_or_default()}
            else {ProviderUsage::default()};
        // Account samples are authoritative immediately, independently of inventory age.
        if let Some(sample)=bindings.get(&access.id).and_then(|id|cache.get(id)) {
            row=sample.value.clone();
            row.provider_id="openai".into();
        }
        row.access_id=access.id.clone();row.name=access.name;
        if row.provider_id.is_empty() {row.provider_id=access.id.clone();}
        if access.id==CLAUDE_AGENT_ACCESS {
            let sample=claude.clone().unwrap_or_else(||ProviderUsage {issue:Some(UsageIssue::RequestFailed),..Default::default()});
            row.plan=sample.plan;row.windows=sample.windows;row.checked_unix_ms=sample.checked_unix_ms;row.issue=sample.issue;
        } else if access.id==OPENCODE_FREE_ACCESS {row.issue=Some(UsageIssue::NotReported);}
        else if current && view.failed && row.checked_unix_ms.is_none() {row.issue=Some(UsageIssue::RequestFailed);}
        row
    }).collect()
}

async fn fetch_usage(client: &reqwest::Client, endpoint: &str, access: &str, account: &str) -> ProviderUsage {
    let response=client.get(endpoint).bearer_auth(access).header("chatgpt-account-id",account)
        .header(header::USER_AGENT,format!("opencode/{}",factory_opencode::distribution::VERSION))
        .header("originator","opencode").timeout(Duration::from_secs(8)).send().await;
    let issue=match response {
        Ok(response) if matches!(response.status().as_u16(),401|403)=>UsageIssue::AuthenticationRequired,
        Ok(response) if response.status().is_success()=>{
            if let Some(body)=key_provider::read_json(response).await {return parse(&body,crate::unix_ms());}
            UsageIssue::RequestFailed
        }
        _=>UsageIssue::RequestFailed,
    };
    ProviderUsage {issue:Some(issue),checked_unix_ms:Some(crate::unix_ms()),..Default::default()}
}

#[cfg(test)]
#[path = "../../tests/unit/model_gateway/usage/tests.rs"]
mod tests;
