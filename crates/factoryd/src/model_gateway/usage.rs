use super::*;
use factory_protocol::{models::{CLAUDE_AGENT_ACCESS, OPENCODE_FREE_ACCESS},
    provider_usage::{ProviderUsage, UsageIssue, UsageWindow}};
use std::time::Instant;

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
        let interval=Duration::from_secs(if self.failed || self.rows.is_empty()
            || self.rows.iter().any(|row|row.checked_unix_ms.is_none() && row.issue.is_none()) {2} else {30});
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
    Duration::from_secs(if matches!(value.issue,
        Some(UsageIssue::RequestFailed | UsageIssue::AuthenticationRequired)) {2} else {30})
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
        let gateway=self.clone();
        runtime.spawn(async move {
            let mut timer=tokio::time::interval(Duration::from_secs(1));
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
        let identity=(catalog.revision,bindings);
        if view.begin(&identity) {
            let gateway=self.clone();
            tokio::spawn(async move {
                let started=Instant::now();
                let result=tokio::time::timeout(Duration::from_secs(15),gateway.load_provider_usage(store,None)).await;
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
        Ok(usage_rows(catalog,bindings,&view,&cache,claude))
    }

    async fn load_provider_usage(&self, store: Store, claude: Option<ProviderUsage>) -> Result<Vec<ProviderUsage>> {
        let catalog=tokio::task::spawn_blocking({
            let store=store.clone();
            move ||store.factory_models()
        }).await?.map_err(|error|anyhow::anyhow!("Model catalog: {error:?}"))?;
        let entries=self.entries().await.context("Native credential store unavailable")?;
        let mut rows=Vec::new();
        // Single flight across desktop/Android clients. Cache contains quotas
        // only, no tokens, login copies, database tables or per-client counters.
        for access in catalog.accesses {
            let mut row=ProviderUsage {access_id:access.id.clone(),name:access.name,
                provider_id:access.id.clone(),..Default::default()};
            if access.id == CLAUDE_AGENT_ACCESS {
                let sample = claude.clone().unwrap_or_else(|| ProviderUsage {
                    issue: Some(UsageIssue::RequestFailed), ..Default::default()
                });
                row.windows = sample.windows;
                row.plan = sample.plan;
                row.checked_unix_ms = sample.checked_unix_ms;
                row.issue = sample.issue;
                rows.push(row);
                continue;
            }
            if access.id == OPENCODE_FREE_ACCESS {
                row.issue=Some(UsageIssue::NotReported);
                rows.push(row);
                continue;
            }
            let Some(id)=self.binding(store.clone(),access.id.clone()).await else {continue;};
            let Some(provider)=entries.iter().find(|entry|entry.id==id)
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
mod tests {
    use super::*;
    #[test]
    fn stateless_quota_read_uses_completed_sample_without_waiting_for_inventory_refresh() {
        let catalog:factory_protocol::models::FactoryModelSettings=serde_json::from_value(json!({
            "revision":1,"accesses":[{"id":"factory-test","name":"Work","models":[]}],
            "default_model":null,"roles":{}
        })).unwrap();
        let bindings=BTreeMap::from([("factory-test".into(),"account".into())]);
        let mut view=UsageView::default();
        assert!(view.begin(&(catalog.revision,bindings.clone())));
        assert!(view.finish(&(catalog.revision,bindings.clone()),Some(vec![ProviderUsage {
            access_id:"factory-test".into(),issue:Some(UsageIssue::RequestFailed),..Default::default()
        }])));
        let cache=BTreeMap::from([("account".into(),Cached {sampled:Some(Instant::now()),loading:false,
            value:parse(&json!({"rate_limit":{"primary_window":{
                "used_percent":23,"limit_window_seconds":18000,"reset_at":4_000_000_000u64}}}),100)})]);
        let rows=usage_rows(catalog.clone(),bindings.clone(),&view,&cache,None);
        assert_eq!(rows[0].remaining_percent(100),Some(77.0));
        assert_eq!(rows[0].name,"Work");
        assert_eq!(rows[0].access_id,"factory-test");
        assert_eq!(rows[0].provider_id,"openai");
        assert!(!view.begin(&(catalog.revision,bindings)),"Inventory is still cached");
        let rebound=BTreeMap::from([("factory-test".into(),"another-account".into())]);
        let rows=usage_rows(catalog,rebound,&view,&cache,None);
        assert_eq!(rows[0].checked_unix_ms,None,"A rebound access must not inherit the previous account's quota");
        assert!(rows[0].windows.is_empty());
    }

    #[test]
    fn stateless_quota_inventory_is_single_flight_and_reconnect_fences_old_results() {
        let old=(factory_core::Revision(1),BTreeMap::from([("alias".into(),"binding-old".into())]));
        let new=(factory_core::Revision(1),BTreeMap::from([("alias".into(),"binding-new".into())]));
        let mut view=UsageView::default();
        assert!(view.begin(&old));
        assert!(!view.begin(&old),"Concurrent clients cannot repeat inventory work");
        assert!(view.begin(&new));
        assert!(!view.finish(&old,Some(vec![ProviderUsage::default()])));
        assert!(view.loading);
        assert!(view.rows.is_empty(),"Never display another connection's quota");
        assert!(view.finish(&new,None));
        assert!(!view.loading);
        assert!(view.failed);
        assert!(!view.begin(&new),"Failures use automatic retry backoff");
        view.sampled=Some(Instant::now()-Duration::from_secs(3));
        assert!(view.begin(&new));
        assert!(view.finish(&new,Some(vec![ProviderUsage {checked_unix_ms:Some(1),..Default::default()}])));
        view.sampled=Some(Instant::now()-Duration::from_secs(3));
        assert!(!view.begin(&new),"The inventory shares the warm quota cache lifetime");
    }
    #[test]
    fn stateless_provider_usage_retries_startup_failures_without_caching_them_for_thirty_seconds() {
        let mut value=ProviderUsage::default();
        assert_eq!(refresh_interval(&value),Duration::from_secs(30));
        for issue in [UsageIssue::RequestFailed,UsageIssue::AuthenticationRequired] {
            value.issue=Some(issue);
            assert_eq!(refresh_interval(&value),Duration::from_secs(2));
        }
        value.issue=Some(UsageIssue::NotReported);
        assert_eq!(refresh_interval(&value),Duration::from_secs(30));
    }
    #[test]
    fn stateless_provider_usage_accepts_the_same_legacy_openai_bindings_as_access_status() {
        let oauth:Entry=serde_json::from_value(json!({"id":"credential","integrationID":"openai",
            "label":"OpenAI","value":{"type":"oauth"}})).unwrap();
        for alias in ["factory-openai-legacy","factory-openai","factory-test"] {
            assert_eq!(bound_provider(alias,&oauth),Some("openai"));
        }
        let key:Entry=serde_json::from_value(json!({"id":"credential","integrationID":"openai",
            "label":"Wrong credential kind","value":{"type":"key"}})).unwrap();
        assert_eq!(bound_provider("factory-openai-legacy",&key),None);
        let google=KeyModelProvider::Gemini.new_access_id();
        assert_eq!(bound_provider(&google,&oauth),None);
    }

    #[test]
    fn stateless_provider_usage_keeps_zero_remaining_and_ignores_invalid_or_absent_values() {
        let value=json!({"plan_type":"pro","rate_limit":{
            "primary_window":{"used_percent":100,"limit_window_seconds":18000,"reset_at":300},
            "secondary_window":{"used_percent":42,"limit_window_seconds":604800,"reset_at":500}},
            "additional_rate_limits":[{"limit_name":"special","rate_limit":{
                "primary_window":{"used_percent":99,"limit_window_seconds":60,"reset_at":600}}}]});
        let sample=parse(&value,1000);
        assert_eq!(sample.remaining_percent(1000),Some(0.0));
        assert_eq!(sample.windows.len(),3);
        assert_eq!(sample.windows[0].resets_unix_ms,Some(300000));
        assert_eq!(sample.plan.as_deref(),Some("pro"));
        assert_eq!(parse(&json!({}),1000).issue,Some(UsageIssue::NotReported));
        assert!(parse(&json!({"rate_limit":{"primary_window":{
            "used_percent":-1,"limit_window_seconds":1}}}),1000).windows.is_empty());
    }

    #[tokio::test]
    async fn stateless_provider_usage_uses_bound_account_and_never_exports_auth_or_error_bodies() {
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address=listener.local_addr().unwrap();
        let app=axum::Router::new()
            .route("/usage",get(|headers:HeaderMap|async move {
                assert_eq!(headers[header::AUTHORIZATION],"Bearer bound-secret");
                assert_eq!(headers["chatgpt-account-id"],"bound-account");
                Json(json!({"plan_type":"pro","rate_limit":{"primary_window":{
                    "used_percent":23,"limit_window_seconds":18000,"reset_at":4_000_000_000u64}}}))
            }))
            .route("/denied",get(||async {(StatusCode::UNAUTHORIZED,"secret backend diagnostic")}));
        let server=tokio::spawn(async move {axum::serve(listener,app).await.unwrap()});
        let client=reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let sample=fetch_usage(&client,&format!("http://{address}/usage"),"bound-secret","bound-account").await;
        assert_eq!(sample.remaining_percent(crate::unix_ms()),Some(77.0));
        let serialized=serde_json::to_string(&sample).unwrap();
        assert!(!serialized.contains("bound-secret"));
        assert!(!serialized.contains("bound-account"));
        let denied=fetch_usage(&client,&format!("http://{address}/denied"),"bound-secret","bound-account").await;
        assert_eq!(denied.issue,Some(UsageIssue::AuthenticationRequired));
        assert!(!serde_json::to_string(&denied).unwrap().contains("diagnostic"));
        server.abort();
    }
}
