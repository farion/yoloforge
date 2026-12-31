use super::*;
use serde_json::json;

fn manifest() -> Manifest {
    serde_json::from_value(json!({"attributes":[
        {"key":"DEPLOY_RS9TM","label":"Deploy factory and runner on rs9tm","kind":"checkbox","default":false},
        {"key":"DEPLOY_RUNNER_LOCAL","label":"Deploy runner local","kind":"checkbox","default":false},
        {"key":"DEPLOY_PLAY_INTERNAL","label":"Deploy android app to google play","kind":"checkbox","default":true},
        {"key":"SKIP_TESTS","label":"skipTests","kind":"checkbox","default":false},
        {"key":"RESUME_TAG","label":"Existing tag","kind":"text"}
    ]})).unwrap()
}

#[test]
fn rollout_answer_offers_release_and_maps_only_manifest_targets() {
    assert!(pending_rollout(
        "Diese Änderungen müssen noch ausgerollt werden."
    ));
    let text = "Noch nicht ausgerollt: Factory und Runner benötigen die neue Version.";
    assert_eq!(
        crate::directs::suggestion(text),
        Some((crate::directs::SuggestedAction::Release, text))
    );
    let manifest = manifest();
    let values = context_values(text, &manifest, &[]);
    assert_eq!(
        values,
        Values::from([
            ("DEPLOY_RS9TM".into(), json!(true)),
            ("DEPLOY_RUNNER_LOCAL".into(), json!(true)),
            ("DEPLOY_PLAY_INTERNAL".into(), json!(false)),
        ])
    );
    let resolved = manifest.values(values).unwrap();
    assert_eq!(resolved["SKIP_TESTS"], false);
    assert!(!resolved.contains_key("RESUME_TAG"));
}

#[test]
fn only_one_explicit_available_version_is_used() {
    let manifest = manifest();
    let tags = vec!["v1.2.3".into(), "v1.2.4".into()];
    let text = "Noch nicht ausgerollt: Factory benötigt `v1.2.3`.";
    assert_eq!(
        context_values(text, &manifest, &tags)["RESUME_TAG"],
        "v1.2.3"
    );
    for text in ["Neue Version.", "Version v9.9.9", "v1.2.3 oder v1.2.4"] {
        assert!(!context_values(text, &manifest, &tags).contains_key("RESUME_TAG"));
    }
    let mut choice = manifest.clone();
    let field = choice.attributes.last_mut().unwrap();
    field.kind = AttributeKind::Choice;
    field.options = vec!["v1.2.3".into()];
    assert_eq!(context_values(text, &choice, &[])["RESUME_TAG"], "v1.2.3");
}

#[test]
fn code_quotes_and_completed_rollouts_do_not_offer_execution() {
    for text in [
        "Factory und Runner sind ausgerollt.",
        "```\nNoch nicht ausgerollt: Factory und Runner.\n```",
        "> Noch nicht ausgerollt: Factory und Runner.",
    ] {
        assert!(!pending_rollout(text));
        assert!(context_values(text, &manifest(), &[]).is_empty());
    }
    let text =
        "Noch nicht ausgerollt: Factory.\n\n[Release vorbereiten](yoloforge://direct/release)";
    assert_eq!(
        crate::directs::suggestion(text).unwrap().1,
        "Noch nicht ausgerollt: Factory."
    );
}
