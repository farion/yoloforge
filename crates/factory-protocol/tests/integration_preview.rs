use factory_core::RunnerId;
use factory_protocol::desktop_reads::IntegrationPreview;
use serde_json::json;

#[test]
fn integration_preview_preserves_the_validation_runner_and_accepts_older_responses() {
    let old = json!({"command": null, "git_commands": ["$ git status"]});
    let mut preview: IntegrationPreview = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(preview.runner, None);
    assert_eq!(serde_json::to_value(&preview).unwrap(), old);
    let runner = RunnerId::new();
    preview.runner = Some(runner);
    let payload = serde_json::to_value(&preview).unwrap();
    assert_eq!(payload["runner"], runner.to_string());
    assert_eq!(
        serde_json::from_value::<IntegrationPreview>(payload).unwrap(),
        preview
    );
}
