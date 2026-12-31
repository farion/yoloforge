use super::*;
#[test]
fn a_cache_ack_or_wrong_checkout_cannot_confirm_target_main() {
    let job = MainDelivery {
        request: RequestId::new(),
        lease: Some(RequestId::new()),
        project: ProjectId::new(),
        integration: 5,
        target: MainTarget {
            runner: RunnerId::new(),
            path: "/target".into(),
            branch: "main".into(),
            revision: 3,
        },
        required: "a".repeat(40),
        factory_head: "b".repeat(40),
    };
    let receipt = MainDeliveryReceipt {
        lease: job.lease,
        target_revision: 3,
        path: "/target".into(),
        branch: "main".into(),
        required: job.required.clone(),
        factory_head: job.factory_head.clone(),
        head: Some(job.factory_head.clone()),
        clean: true,
        checked_out: true,
        error: None,
        wait: None,
    };
    assert!(job.accepts(job.target.runner, &receipt));
    assert!(!job.accepts(RunnerId::new(), &receipt));
    for field in 0..10 {
        let mut other = receipt.clone();
        match field {
            0 => other.path = "/cache".into(),
            1 => other.branch = "feature".into(),
            2 => other.target_revision = 2,
            3 => other.required = "c".repeat(40),
            4 => other.factory_head = "c".repeat(40),
            5 => other.head = None,
            6 => other.clean = false,
            7 => other.checked_out = false,
            8 => other.error = Some("blocked".into()),
            _ => other.lease = Some(RequestId::new()),
        }
        assert!(!job.accepts(job.target.runner, &other), "field {field}");
    }
    for wait in [
        MainDeliveryWait::CheckoutBusy,
        MainDeliveryWait::FactoryReconciliation,
    ] {
        let mut other = receipt.clone();
        other.wait = Some(wait);
        assert!(
            !job.accepts(job.target.runner, &other),
            "A waiting job can never confirm completion"
        );
    }
}

#[test]
fn factory_integration_completes_an_intent_independently_of_every_checkout() {
    for status in [
        IntegrationStatus::Queued,
        IntegrationStatus::Conflict,
        IntegrationStatus::Proposed,
        IntegrationStatus::Integrated,
    ] {
        for target_confirmed in [false, true] {
            let row = Integration {
                sequence: 5,
                source: "intent".into(),
                command: None,
                oid: "a".repeat(40),
                status,
                base: None,
                resolution: None,
                result: Some("b".repeat(40)),
                merger_retry_available: false,
                working: false,
                blocker: None,
                delivery_reason: None,
                target_confirmed,
            };
            assert_eq!(
                row.target_main_confirmed(),
                status == IntegrationStatus::Integrated && target_confirmed
            );
            assert_eq!(
                row.factory_integrated(),
                status == IntegrationStatus::Integrated
            );
            let mut failed_copy = row.clone();
            failed_copy.blocker = Some("personal checkout unavailable".into());
            assert_eq!(
                failed_copy.factory_integrated(),
                status == IntegrationStatus::Integrated
            );
            let mut no_result = row;
            no_result.result = None;
            assert!(!no_result.factory_integrated());
        }
    }
}

#[test]
fn one_main_delivery_is_metadata_only_and_well_below_the_normal_response_limit() {
    let job = MainDelivery {
        request: RequestId::new(),
        lease: Some(RequestId::new()),
        project: ProjectId::new(),
        integration: u64::MAX,
        target: MainTarget {
            runner: RunnerId::new(),
            path: format!("C:\\{}", "\\".repeat(4093)),
            branch: format!("main/{}", "x".repeat(123)),
            revision: u64::MAX,
        },
        required: "a".repeat(64),
        factory_head: "b".repeat(64),
    };
    let bytes = serde_json::to_vec(&job).unwrap();
    assert!(bytes.len() < 20_000);
    assert_eq!(
        serde_json::from_slice::<MainDelivery>(&bytes)
            .unwrap()
            .target
            .path,
        job.target.path
    );
}
