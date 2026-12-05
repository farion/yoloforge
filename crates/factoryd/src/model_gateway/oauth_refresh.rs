//! Refresh OAuth in the Factory only; runners never receive refresh tokens.
use super::*;

// The client registered by the bundled OpenCode OpenAI integration.
const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";

async fn refreshed_value(gateway: &Gateway, original: &Value) -> Option<Value> {
    let refresh=original["refresh"].as_str().filter(|s|!s.is_empty())?;
    let mut response=gateway.0.client.post(&gateway.0.oauth_refresh_url)
        .timeout(Duration::from_secs(20))
        .form(&[("grant_type","refresh_token"),("client_id",CLIENT_ID),("refresh_token",refresh)])
        .send().await.ok()?.error_for_status().ok()?;
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.ok()? {
        if bytes.len()+chunk.len()>64*1024 {return None;}
        bytes.extend_from_slice(&chunk);
    }
    let token: Value=serde_json::from_slice(&bytes).ok()?;
    let access=token["access_token"].as_str().filter(|s|!s.is_empty())?;
    let duration=token["expires_in"].as_u64().filter(|v|*v>0)?;
    let mut value=original.clone();
    value["access"]=json!(access);
    value["expires"]=json!(crate::unix_ms().saturating_add(duration.saturating_mul(1000)));
    if let Some(refresh)=token["refresh_token"].as_str().filter(|s|!s.is_empty()) {
        value["refresh"]=json!(refresh);
    }
    Some(value)
}

pub(super) async fn resolve(gateway: &Gateway,store: Store,alias: &str,id: &str) -> Option<OAuthAccess> {
    if let Some(access)=gateway.credential(id).await.filter(|access|
        access.expires>crate::unix_ms().saturating_add(30_000)) {return Some(access);}
    // No DB lease is held during either network call. Serialize refresh-token
    // rotation, then re-read the binding in case another request refreshed it.
    let _guard=gateway.0.oauth_refresh.lock().await;
    let id=gateway.binding(store.clone(),alias.to_owned()).await?;
    if let Some(access)=gateway.credential(&id).await.filter(|access|
        access.expires>crate::unix_ms().saturating_add(30_000)) {return Some(access);}
    let entries=gateway.entries().await?;
    let entry=entries.iter().find(|entry|
        entry.id==id && entry.integration_id=="openai")?;
    let original: OAuthAccess=serde_json::from_value(entry.value.clone()).ok()?;
    if original.kind!="oauth" || original.metadata.account_id.is_empty() {return None;}
    // Deterministic identity lets a later request recover a persisted refresh
    // after a process crash or lost acknowledgement, without rotating twice.
    let digest=format!("{:x}",Sha256::digest(format!("{id}:{}",original.expires)));
    let new_id=format!("{}-{}-{}-{}-{}",&digest[..8],&digest[8..12],&digest[12..16],&digest[16..20],&digest[20..32]);
    let recovered=entries.iter().find(|entry|entry.id==new_id);
    let value=if let Some(recovered)=recovered {
        recovered.value.clone()
    } else {
        match refreshed_value(gateway,&entry.value).await {
            Some(value)=>value,
            None if original.expires>crate::unix_ms() && !original.access.is_empty()=>return Some(original),
            None=>return None,
        }
    };
    let access: OAuthAccess=serde_json::from_value(value.clone()).ok()?;
    if access.kind!="oauth" || access.expires<=crate::unix_ms()
        || access.metadata.account_id!=original.metadata.account_id || access.access.is_empty() {return None;}
    let central=gateway.0.central.url.trim_end_matches('/');
    let saved=recovered.is_some() || gateway.0.client.post(format!("{central}/api/credential"))
        .basic_auth("opencode",Some(&gateway.0.central.password))
        .timeout(Duration::from_secs(10))
        .json(&json!({"id":new_id,"integrationID":"openai","label":entry.label,
            "value":value,"activate":entry.active}))
        .send().await.is_ok_and(|response|response.status().is_success());
    // A lost save acknowledgement must not cause another token rotation.
    if !saved && !gateway.entries().await?.iter().any(|entry|entry.id==new_id) {return None;}
    let (binding_store,binding_alias,previous,current)=(store.clone(),alias.to_owned(),id.clone(),new_id.clone());
    let changed=tokio::task::spawn_blocking(move ||
        binding_store.refresh_model_binding(&binding_alias,&previous,&current)).await.ok()?.ok()?;
    if !changed && gateway.binding(store.clone(),alias.to_owned()).await.as_deref()!=Some(&new_id) {
        return None; // Never overwrite a simultaneous user reconnect.
    }
    let bound_id=id.clone();
    if tokio::task::spawn_blocking(move ||store.model_credential_bound(&bound_id)).await
        .is_ok_and(|result|matches!(result,Ok(false))) {
        let _=gateway.0.client.delete(format!("{central}/api/credential/{id}"))
            .basic_auth("opencode",Some(&gateway.0.central.password))
            .timeout(Duration::from_secs(5)).send().await;
    }
    Some(access)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stateless_oauth_refresh_preserves_identity_and_uses_a_refresh_grant_not_a_model_call() {
        let router=Router::new().route("/token",post(|axum::Form(body): axum::Form<BTreeMap<String,String>>| async move {
            assert_eq!(body["grant_type"],"refresh_token");
            assert_eq!(body["client_id"],CLIENT_ID);
            assert_eq!(body["refresh_token"],"old-refresh");
            Json(json!({"access_token":"new-access","refresh_token":"new-refresh","expires_in":3600}))
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base=format!("http://{}",listener.local_addr().unwrap());
        let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
        let mut gateway=Gateway::managed(base.clone(),"a".repeat(32),"b".repeat(32)).unwrap();
        Arc::get_mut(&mut gateway.0).unwrap().oauth_refresh_url=format!("{base}/token");
        let original=json!({"type":"oauth","methodID":"device","access":"old-access",
            "refresh":"old-refresh","expires":1,"metadata":{"accountID":"same-account","extra":"preserved"}});
        let updated=refreshed_value(&gateway,&original).await.unwrap();
        assert_eq!(updated["access"],"new-access");
        assert_eq!(updated["refresh"],"new-refresh");
        assert_eq!(updated["metadata"],original["metadata"]);
        assert_eq!(updated["methodID"],"device");
        assert!(updated["expires"].as_u64().unwrap()>crate::unix_ms()+3_500_000);
        assert_eq!(original["refresh"],"old-refresh");
        server.abort();
    }
}
