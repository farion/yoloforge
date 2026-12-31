use super::*;
use factory_protocol::client::ClientError;
use std::sync::Mutex;

#[tokio::test(start_paused = true)]
async fn preparation_renews_admission_and_execution_leases_before_script_start() {
    let reports = Mutex::new(Vec::new());
    let start = tokio::time::Instant::now();
    let report = |update: Update| {
        assert!(
            update.checkout.is_none(),
            "Preparation must not invent a checkout receipt"
        );
        assert!(update.finish.is_none());
        reports.lock().unwrap().push(tokio::time::Instant::now());
        std::future::ready(Ok(Directive::Continue))
    };
    let result = prepare_with_reports(&report, async {
        assert_eq!(
            reports.lock().unwrap().len(),
            1,
            "Acknowledge before any preparation"
        );
        // Cover tag synchronization, bulk snapshot creation and script inspection
        // taking longer than both server leases, without running Git or a script.
        tokio::time::sleep(Duration::from_secs(95)).await;
        Ok("prepared")
    })
    .await
    .unwrap();
    assert_eq!(result, Some("prepared"));
    let reports = reports.into_inner().unwrap();
    assert_eq!(reports[0], start);
    assert!(reports.len() >= 190);
    for pair in reports.windows(2) {
        assert!(pair[1].duration_since(pair[0]) <= Duration::from_millis(500));
    }
    assert!(
        tokio::time::Instant::now().duration_since(*reports.last().unwrap())
            <= Duration::from_millis(500)
    );
}

#[tokio::test(start_paused = true)]
async fn preparation_does_not_start_after_stop_cancel_or_failed_acknowledgement() {
    for directive in [
        Ok(Directive::Stop),
        Ok(Directive::Cancel),
        Err(ClientError::Transport("connection reset".into())),
    ] {
        let cancelled = matches!(&directive, Ok(Directive::Cancel));
        let failed = directive.is_err();
        let reports = Mutex::new(Vec::new());
        let first = Mutex::new(Some(directive));
        let report = |update: Update| {
            reports.lock().unwrap().push(update);
            std::future::ready(
                first
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap_or(Ok(Directive::Continue)),
            )
        };
        let result = prepare_with_reports::<(), _, _>(&report, async {
            panic!("Preparation must not run without an acknowledged Continue");
        })
        .await;
        let reports = reports.into_inner().unwrap();
        assert_eq!(reports.len(), if cancelled { 2 } else { 1 });
        if cancelled {
            assert_eq!(reports[1].finish, Some(Status::Cancelled));
        }
        if failed {
            assert!(result.is_err());
        } else {
            assert_eq!(result.unwrap(), None);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn preparation_stops_on_later_cancellation_stop_or_connection_failure() {
    for directive in [
        Ok(Directive::Stop),
        Ok(Directive::Cancel),
        Err(ClientError::Transport("connection reset".into())),
    ] {
        let cancelled = matches!(&directive, Ok(Directive::Cancel));
        let failed = directive.is_err();
        let next = Mutex::new(Some(directive));
        let reports = Mutex::new(Vec::new());
        let report = |update: Update| {
            let mut reports = reports.lock().unwrap();
            reports.push(update);
            std::future::ready(if reports.len() == 2 {
                next.lock().unwrap().take().unwrap()
            } else {
                Ok(Directive::Continue)
            })
        };
        let result = prepare_with_reports::<(), _, _>(&report, async {
            tokio::time::sleep(Duration::from_secs(95)).await;
            panic!("Cancelled preparation must not reach script execution");
        })
        .await;
        if failed {
            assert!(result.is_err());
        } else {
            assert_eq!(result.unwrap(), None);
        }
        let reports = reports.into_inner().unwrap();
        assert_eq!(reports.len(), if cancelled { 3 } else { 2 });
        if cancelled {
            assert_eq!(reports[2].finish, Some(Status::Cancelled));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn preparation_preserves_its_actual_error_without_retrying_work() {
    let calls = Mutex::new(0);
    let result =
        prepare_with_reports::<(), _, _>(&|_| std::future::ready(Ok(Directive::Continue)), async {
            *calls.lock().unwrap() += 1;
            tokio::time::sleep(Duration::from_secs(31)).await;
            anyhow::bail!("snapshot failed");
        })
        .await;
    assert_eq!(result.unwrap_err().to_string(), "snapshot failed");
    assert_eq!(*calls.lock().unwrap(), 1);
}

#[tokio::test(start_paused = true)]
async fn preparation_makes_progress_when_reports_take_longer_than_the_interval() {
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        prepare_with_reports(
            &|_| async {
                tokio::time::sleep(Duration::from_secs(1)).await;
                Ok(Directive::Continue)
            },
            async { Ok("prepared") },
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(result, Some("prepared"));
}
