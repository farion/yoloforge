use super::*;
use factory_protocol::client::ClientError;
use factory_protocol::ErrorCode;
use std::sync::Mutex;

#[tokio::test(start_paused = true)]
async fn release_reporting_survives_fast_outages_without_changing_the_receipt() {
    for finish in [None, Some(Status::Succeeded)] {
        for directive in [Directive::Continue, Directive::Cancel, Directive::Stop] {
            let start = tokio::time::Instant::now();
            let receipt = RequestId::new();
            let input = Update {
                report_id: Some(receipt),
                checkout: Some(("a".repeat(40), false)),
                log: "already produced output\n".into(),
                finish,
                ..Default::default()
            };
            let payload = serde_json::to_value(&input).unwrap();
            let calls = Mutex::new(0);
            let report = |update: Update| {
                assert_eq!(serde_json::to_value(update).unwrap(), payload);
                let mut calls = calls.lock().unwrap();
                *calls += 1;
                std::future::ready(if start.elapsed() >= Duration::from_secs(5) {
                    Ok(directive)
                } else {
                    Err(match *calls % 3 {
                        0 => ClientError::RequestTimeout,
                        1 => ClientError::Transport("connection reset".into()),
                        _ => ClientError::Http {
                            status: reqwest::StatusCode::SERVICE_UNAVAILABLE,
                            code: None,
                            current_revision: None,
                            detail: None,
                        },
                    })
                })
            };
            assert_eq!(
                report_reliably(&report, input, Duration::from_millis(250))
                    .await
                    .unwrap(),
                directive
            );
            assert_eq!(start.elapsed(), Duration::from_secs(5));
            assert_eq!(*calls.lock().unwrap(), 21);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn release_reporting_deadline_includes_slow_requests_and_retry_delays() {
    for slow in [false, true] {
        let start = tokio::time::Instant::now();
        let calls = Mutex::new(0);
        let report = |_: Update| {
            *calls.lock().unwrap() += 1;
            async move {
                if slow {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
                Err(ClientError::RequestTimeout)
            }
        };
        assert!(matches!(
            report_reliably(&report, Update::default(), Duration::from_millis(250)).await,
            Err(ClientError::RequestTimeout)
        ));
        assert_eq!(start.elapsed(), Duration::from_secs(30));
        let calls = *calls.lock().unwrap();
        if slow {
            assert_eq!(calls, 1);
        } else {
            assert!(calls >= 120);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn release_reporting_stops_immediately_when_an_outage_becomes_a_permanent_error() {
    let start = tokio::time::Instant::now();
    let calls = Mutex::new(0);
    let report = |_: Update| {
        let mut calls = calls.lock().unwrap();
        *calls += 1;
        std::future::ready(Err(if *calls < 5 {
            ClientError::Transport("connection reset".into())
        } else {
            ClientError::Http {
                status: reqwest::StatusCode::CONFLICT,
                code: Some(ErrorCode::WorkConflict),
                current_revision: None,
                detail: None,
            }
        }))
    };
    assert!(matches!(
        report_reliably(&report, Update::default(), Duration::from_millis(250)).await,
        Err(ClientError::Http { .. })
    ));
    assert_eq!(*calls.lock().unwrap(), 5);
    assert_eq!(start.elapsed(), Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn release_reporting_outage_does_not_cancel_or_restart_in_progress_preparation() {
    let start = tokio::time::Instant::now();
    let work_started = Mutex::new(0);
    let reports = Mutex::new(0);
    let transport = |_: Update| {
        *reports.lock().unwrap() += 1;
        std::future::ready(
            if start.elapsed() >= Duration::from_millis(500)
                && start.elapsed() < Duration::from_secs(5)
            {
                Err(ClientError::Transport("connection reset".into()))
            } else {
                Ok(Directive::Continue)
            },
        )
    };
    let report = |update| report_reliably(&transport, update, Duration::from_millis(250));
    let result = prepare_with_reports(&report, async {
        *work_started.lock().unwrap() += 1;
        tokio::time::sleep(Duration::from_secs(6)).await;
        Ok("same preparation completed")
    })
    .await
    .unwrap();
    assert_eq!(result, Some("same preparation completed"));
    assert_eq!(*work_started.lock().unwrap(), 1);
    assert!(*reports.lock().unwrap() > 3);
    assert_eq!(start.elapsed(), Duration::from_secs(6));
}
