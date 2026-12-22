use super::OpenCodeClient;
use anyhow::{ensure, Context, Result};
use std::collections::BTreeMap;

impl OpenCodeClient {
    /// Validate the complete source contract before anything reaches the outbox.
    /// Missing keys are a concrete runtime-version/protocol error, not repair work.
    pub(super) fn attach_positions(&self, page:&serde_json::Value, messages:&mut [serde_json::Value])->Result<()> {
        let positions:BTreeMap<String,u64>=serde_json::from_value(page.get("positions")
            .context("OpenCode archive source positions missing; update the managed runtime")?.clone())?;
        ensure!(positions.len()==messages.len() && positions.values().all(|p|*p<(1<<31)-1),
            "Invalid archive source positions");
        let ids=messages.iter().filter_map(|message|message["id"].as_str()).collect::<std::collections::BTreeSet<_>>();
        let distinct_positions=positions.values().collect::<std::collections::BTreeSet<_>>();
        ensure!(ids.len()==messages.len() && distinct_positions.len()==messages.len() &&
            positions.keys().all(|id|ids.contains(id.as_str())), "Duplicate or foreign archive source positions");
        for message in messages.iter() {
            let id=message["id"].as_str().context("Native message ID missing")?;
            ensure!(positions.contains_key(id),"Native message position missing");
        }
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
                    {"id":"reply","type":"assistant","content":[]}],"cursor":{"next":null},
                "positions":{"new":47,"reply":49}
            }))}));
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

    #[test]
    fn archive_rejects_missing_partial_or_invalid_source_keys_before_wrapping() {
        let client=OpenCodeClient::from_credentials("http://localhost:1".into(),"test".into()).unwrap();
        assert!(client.attach_positions(&json!({}),&mut []).is_err());
        assert!(client.attach_positions(&json!({"positions":{}}),&mut []).is_ok());
        let originals=vec![json!({"id":"first","metadata":{"original":true}}),json!({"id":"last"})];
        for page in [
            json!({}),
            json!({"positions":{"first":0}}),
            json!({"positions":{"first":0,"foreign":1}}),
            json!({"positions":{"first":0,"last":2147483647u64}}),
            json!({"positions":{"first":0,"last":0}}),
        ] {
            let mut messages=originals.clone();
            assert!(client.attach_positions(&page,&mut messages).is_err());
            assert_eq!(messages,originals,"invalid pages must not mutate the durable payload");
        }
        let mut messages=originals.clone();
        client.attach_positions(&json!({"positions":{"first":0,"last":47}}),&mut messages).unwrap();
        for ((message,original),position) in messages.iter_mut().zip(originals).zip([0,47]) {
            assert_eq!(factory_core::conversation_order::unwrap(message),Ok(Some(position)));
            assert_eq!(*message,original);
        }
    }
}
