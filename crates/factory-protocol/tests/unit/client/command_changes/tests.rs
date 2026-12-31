use super::*;

#[tokio::test]
async fn revisions_are_shared_by_subscribers_but_scoped_to_runner_and_registration() {
    let changes = Changes::default();
    let (runner, registration) = (RunnerId::new(), RegistrationId::new());
    let mut first = changes.subscribe(runner, registration);
    let mut second = changes.subscribe(runner, registration);
    let other = changes.subscribe(RunnerId::new(), registration);
    let replacement = changes.subscribe(runner, RegistrationId::new());
    changes.publish(runner, registration, Some(7));
    first.changed().await.unwrap();
    second.changed().await.unwrap();
    assert_eq!(*first.borrow_and_update(), Some(7));
    assert_eq!(*second.borrow_and_update(), Some(7));
    assert!(!other.has_changed().unwrap());
    assert!(!replacement.has_changed().unwrap());
    changes.publish(runner, registration, Some(7));
    assert!(
        !first.has_changed().unwrap(),
        "An unchanged response is not a new input"
    );
    changes.publish(runner, registration, Some(6));
    assert!(
        !first.has_changed().unwrap(),
        "A late older response cannot regress the observed inputs"
    );
    changes.publish(runner, registration, Some(8));
    assert!(first.has_changed().unwrap());
}

#[test]
fn early_headers_and_updates_during_a_view_read_are_not_lost() {
    let changes = Changes::default();
    let (runner, registration) = (RunnerId::new(), RegistrationId::new());
    changes.publish(runner, registration, Some(0));
    let mut read = changes.subscribe(runner, registration);
    assert_eq!(*read.borrow_and_update(), Some(0));
    changes.publish(runner, registration, Some(1));
    assert!(read.has_changed().unwrap());
    assert_eq!(*read.borrow_and_update(), Some(1));
    drop(read);
    changes.publish(runner, RegistrationId::new(), Some(2));
    assert_eq!(
        changes.0.lock().unwrap().len(),
        1,
        "Expired registrations without readers are retired"
    );
}
