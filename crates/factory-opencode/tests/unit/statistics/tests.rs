use super::*;
use axum::{Router,Json,routing::get,extract::Query};
use std::collections::BTreeMap;
use serde_json::json;
#[tokio::test]
async fn statistics_source_adapter_checks_identity_clock_and_exclusive_cursor_without_a_database() {
    let router=Router::new().route("/factory-statistics",get(|Query(query):Query<BTreeMap<String,String>>|async move {
        let after=query["after"].parse::<u64>().unwrap();
        if after==299 {return Json(json!({"after":after,"more":true,"events":[]}));}
        let session=if after==199 {"ses_foreign"}else {"ses_test"};
        let created=if after==99 {-1}else {10};
        Json(json!({"after":after+1,"more":false,"events":[{
            "type":"session.execution.started","created":created,"durable":{"seq":after+1},
            "data":{"sessionID":session}
        }]}))
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let client=OpenCodeClient::from_credentials(endpoint,"statistics-test".into()).unwrap();
    let page=client.statistics_page("ses_test",0).await.unwrap();
    assert_eq!(page.events.len(),1);assert_eq!(page.after,1);assert!(!page.more);
    assert_eq!(page.active_unix_ms,0);
    assert!(client.statistics_page("ses_test",99).await.is_err());
    assert!(client.statistics_page("ses_test",199).await.is_err());
    assert!(client.statistics_page("ses_test",299).await.is_err());
    assert!(client.statistics_page("ses_../../bad",0).await.is_err());
    server.abort();
}
#[tokio::test]
async fn statistics_legacy_pages_preserve_the_exclusive_cursor_when_the_file_budget_is_reached() {
    let router=Router::new().route("/api/experimental/session/{session}/log",get(|Query(query):Query<BTreeMap<String,String>>|async move {
        let after=query["after"].parse::<u64>().unwrap();
        let mut body=String::new();
        for sequence in after+1..=70 {
            let files=(0..5).map(|file|json!({"path":format!("file-{sequence}-{file}.txt"),"before":"61","after":"62"}))
                .collect::<Vec<_>>();
            let event=json!({"type":"session.tool.success","created":sequence,"durable":{"seq":sequence},
                "data":{"sessionID":"ses_legacy","id":format!("tool-{sequence}")},
                "metadata":{"factory_statistics":{"files":files,"missing":false}}});
            body.push_str(&format!("data: {event}\n\n"));
        }
        ([(axum::http::header::CONTENT_TYPE,"text/event-stream")],body)
    }));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
    let client=OpenCodeClient::from_credentials(endpoint,"statistics-test".into()).unwrap();
    let first=client.statistics_page("ses_legacy",0).await.unwrap();
    assert_eq!(first.after,51);
    assert!(first.more);
    assert_eq!(first.events.iter().map(|event|event.files.len()).sum::<usize>(),255);
    let second=client.statistics_page("ses_legacy",first.after).await.unwrap();
    assert_eq!(second.after,70);
    assert!(!second.more);
    assert_eq!(first.events.into_iter().chain(second.events).map(|event|event.sequence).collect::<Vec<_>>(),
        (1..=70).collect::<Vec<_>>());
    server.abort();
}
#[test]
fn statistics_open_activity_requires_current_process_ownership_not_just_a_readable_old_log() {
    let idle=NativeStatisticsPage::new(vec![],5,false,1000,false);
    assert_eq!((idle.observed_unix_ms,idle.active_unix_ms),(1000,0));
    let running=NativeStatisticsPage::new(vec![],5,false,1000,true);
    assert_eq!((running.observed_unix_ms,running.active_unix_ms),(1000,1000));
    let backlog=NativeStatisticsPage::new(vec![],5,true,1000,true);
    assert_eq!((backlog.observed_unix_ms,backlog.active_unix_ms),(0,0));
}
