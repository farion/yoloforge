use super::OpenCodeClient;
use anyhow::{ensure, Context, Result};
use std::collections::BTreeMap;

impl OpenCodeClient {
    /// Archive-only observation. Frontend/history reads never contact OpenCode.
    /// Old runtimes return None and are repaired independently after upgrading.
    pub async fn message_positions(&self, session: &str, ids: &[String]) -> Result<Option<BTreeMap<String,u64>>> {
        super::safe_id(session)?;
        ensure!(ids.len()<=32,"Native order page exceeds limit");
        let mut query=vec![("session",session.to_owned())];
        for id in ids {
            ensure!(!id.is_empty() && id.len()<=200,"Invalid native message identity");
            query.push(("id",id.clone()));
        }
        let response=self.client.get(format!("{}/factory-message-order",self.endpoint().trim_end_matches('/')))
            .basic_auth("opencode",Some(&self.registration.password)).query(&query).send().await?;
        if response.status()==reqwest::StatusCode::NOT_FOUND { return Ok(None); }
        let value:serde_json::Value=response.error_for_status()?.json().await?;
        let positions:BTreeMap<String,u64>=serde_json::from_value(value.get("positions").context("Native positions missing")?.clone())?;
        ensure!(positions.keys().all(|id|ids.contains(id)) && positions.values().all(|p|*p<i64::MAX as u64),
            "Foreign or invalid native position");
        Ok(Some(positions))
    }

    pub(super) async fn attach_positions(&self, session:&str, messages:&mut [serde_json::Value])->Result<()> {
        if messages.is_empty() {return Ok(());}
        let ids=messages.iter().filter_map(|m|m["id"].as_str().map(str::to_owned)).collect::<Vec<_>>();
        let Some(positions)=self.message_positions(session,&ids).await? else { return Ok(()); };
        for message in messages {
            let id=message["id"].as_str().context("Native message ID missing")?;
            let position=positions.get(id).context("Native message position missing")?;
            factory_core::conversation_order::wrap(message,*position);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router,Json,routing::get};
    use serde_json::json;

    #[tokio::test]
    async fn archive_keeps_native_order_keys_separate_from_message_content_and_arrival() {
        let server=Router::new()
            .route("/api/session/ses_order/message",get(||async {Json(json!({
                "data":[{"id":"new","type":"user","text":"new","time":{"created":1}},
                    {"id":"reply","type":"assistant","content":[]}],"cursor":{"next":null}
            }))}))
            .route("/factory-message-order",get(||async {Json(json!({"positions":{"new":47,"reply":49}}))}));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client=OpenCodeClient::from_credentials(format!("http://{}",listener.local_addr().unwrap()),"test".into()).unwrap();
        let task=tokio::spawn(async move {axum::serve(listener,server).await.unwrap()});
        let (mut messages,next)=client.archive_page("ses_order",None).await.unwrap();
        assert!(next.is_none());
        assert_eq!(factory_core::conversation_order::unwrap(&mut messages[0]),Ok(Some(47)));
        assert_eq!(messages[0],json!({"id":"new","type":"user","text":"new","time":{"created":1}}));
        assert_eq!(factory_core::conversation_order::unwrap(&mut messages[1]),Ok(Some(49)));
        assert_eq!(messages[1],json!({"id":"reply","type":"assistant","content":[]}));
        task.abort();
    }
}
