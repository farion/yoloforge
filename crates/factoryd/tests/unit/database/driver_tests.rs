use super::*;
use std::time::Duration;

#[test]
fn stateless_native_driver_preserves_url_tls_options_and_explicit_timeouts() {
    let default = config("host=localhost dbname=factory sslmode=require").unwrap();
    assert_eq!(
        default.get_connect_timeout(),
        Some(&Duration::from_secs(10))
    );
    assert_eq!(
        default.get_ssl_mode(),
        tokio_postgres::config::SslMode::Require
    );
    let explicit =
        config("host=localhost dbname=factory connect_timeout=37 application_name=custom").unwrap();
    assert_eq!(
        explicit.get_connect_timeout(),
        Some(&Duration::from_secs(37))
    );
    assert_eq!(explicit.get_application_name(), Some("custom"));
    assert!(config("invalid configuration").is_err());
}

#[test]
fn stateless_store_boundary_drives_native_futures_without_sql_workers_or_nested_runtime_panics() {
    assert_eq!(wait(async { 42 }), 42);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        assert_eq!(
            wait(async {
                let semaphore = tokio::sync::Semaphore::new(1);
                for _ in 0..1024 {
                    drop(semaphore.acquire().await.unwrap());
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
                7
            }),
            7
        );
    });
    let multithread = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    multithread.block_on(async {
        assert_eq!(
            tokio::spawn(async {
                wait(async {
                    tokio::task::yield_now().await;
                    11
                })
            })
            .await
            .unwrap(),
            11
        );
    });
    let panic = std::panic::catch_unwind(|| wait(async { panic!("operation failed") }));
    assert!(panic.is_err());
    assert_eq!(
        wait(async { 9 }),
        9,
        "Unwinding must restore the runtime context"
    );
}
