use super::*;

#[tokio::test]
async fn stateless_cli_continues_desktop_upload_with_factory_output() {
    let hub = Hub::start();
    let project = ProjectId::new();
    hub.publish(project, "Desktop", vec!["Exit 0 · 23 ms".into()]);
    let upload = hub.page(project, 0).await;
    factory_platform::sync_cli::emit(&project.to_string(), "git merge-tree");
    let merge = tokio::time::timeout(Duration::from_secs(2), hub.page(project, upload.cursor))
        .await
        .expect("Factory operation did not reach the live viewer");
    assert_eq!(merge.lines.len(), 1);
    assert_eq!(merge.lines[0].source, "Factory");
    assert_eq!(merge.lines[0].text, "git merge-tree");
}

#[tokio::test]
async fn stateless_cli_follows_one_project_and_reconnects_without_duplicates() {
    let hub = Hub::default();
    let project = ProjectId::new();
    let first = hub.page(project, 0).await;
    assert!(first.lines.is_empty());
    let read = hub.page(project, first.cursor);
    tokio::pin!(read);
    hub.publish(ProjectId::new(), "other", vec!["another project".into()]);
    tokio::select! {
        biased;
        _ = &mut read => panic!("unrelated output woke the reader"),
        _ = tokio::task::yield_now() => {}
    }
    hub.publish(project, "Desktop", vec!["$ git fetch".into()]);
    let started = read.await;
    assert_eq!(started.lines.len(), 1);
    assert_eq!(started.lines[0].text, "$ git fetch");
    hub.publish(project, "Desktop", vec!["Exit 0".into()]);
    let completion = hub.page(project, started.cursor).await;
    assert!(!completion.truncated);
    assert_eq!(completion.lines.len(), 1);
    assert_eq!(completion.lines[0].text, "Exit 0");
    assert_eq!(completion.lines[0].source, "Desktop");
}

#[tokio::test]
async fn stateless_cli_open_shows_latest_operation_even_after_a_large_burst() {
    let hub = Hub::default();
    let project = ProjectId::new();
    hub.publish(project, "Desktop", vec!["local change".into(); 500]);
    hub.publish(project, "Factory", vec!["$ git merge-tree".into()]);
    let page = hub.page(project, 0).await;
    assert_eq!(page.lines.last().unwrap().text, "$ git merge-tree");
    assert!(!page.truncated);
}

#[tokio::test]
async fn stateless_cli_bounds_retention_marks_gaps_and_masks_credentials() {
    let hub = Hub::default();
    let project = ProjectId::new();
    let start = hub.page(project, 0).await;
    hub.publish(project, "Runner", vec!["File OK ".repeat(512); 300]);
    hub.publish(
        project,
        "Runner",
        vec!["Authorization: Bearer sensitive-value".into()],
    );
    let tail = hub.page(project, start.cursor).await;
    assert!(tail.truncated);
    assert!(tail.lines.len() < 300);
    assert!(!tail.lines.last().unwrap().text.contains("sensitive-value"));
}
