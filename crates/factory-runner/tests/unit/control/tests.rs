use super::*;
use clap::Parser;

#[tokio::test(flavor = "multi_thread")]
async fn authenticated_control_stops_only_its_own_runner() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("private");
    let path = root.join("control.json");
    let instance = factory_core::InstanceId::new();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &factory_core::RunnerId::new().to_string(),
        "--name",
        "test",
        "--instance-id",
        &instance.to_string(),
        "--journal",
        root.join("runner.sqlite3").to_str().unwrap(),
        "--control-file",
        path.to_str().unwrap(),
    ])
    .unwrap();
    let control = listen(&args).await.unwrap();
    let startup = control.as_ref().unwrap().startup.clone();
    assert!(listen(&args).await.is_err());
    let mut endpoint: Endpoint = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        endpoint.instance_id.as_deref(),
        Some(instance.to_string().as_str()),
        "Restart confirmation must use local instance identity, without Factory permission"
    );
    let task = tokio::spawn(async move { serve(&control).await });
    {
        let waiting = endpoint.await_startup(Duration::from_secs(3));
        tokio::pin!(waiting);
        tokio::select! {
            result=&mut waiting=>panic!("Local listener alone confirmed registration: {result:?}"),
            _=tokio::time::sleep(Duration::from_millis(30))=>{}
        }
        tokio::task::block_in_place(|| endpoint.request("ping")).unwrap();
        startup.send_replace(Some(Err("Factory HTTP 403".into())));
        assert!(waiting.await.unwrap_err().to_string().contains("403"));
    }
    startup.send_replace(Some(Ok(())));
    endpoint
        .await_startup(Duration::from_secs(2))
        .await
        .unwrap();
    let endpoint = tokio::task::spawn_blocking(move || {
        endpoint.request("ping").unwrap();
        let real = endpoint.secret.clone();
        endpoint.secret = "0".repeat(72);
        assert!(endpoint.request("stop").is_err());
        endpoint.secret = real;
        endpoint.request("ping").unwrap();
        endpoint.request("stop").unwrap();
        endpoint
    })
    .await
    .unwrap();
    task.await.unwrap().unwrap();
    assert!(endpoint.request("ping").is_err());
}
