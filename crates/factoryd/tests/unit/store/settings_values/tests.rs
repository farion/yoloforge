use super::*;

fn input(key: &str, kind: Kind) -> Input {
    Input {
        key: key.into(),
        kind,
    }
}
fn row(project: Option<ProjectId>, key: &str, kind: Kind) -> Stored {
    Stored {
        project,
        metadata: Metadata {
            input: input(key, kind),
            description: "Test purpose".into(),
        },
        value: (kind == Kind::Value).then(|| "value-only".into()),
        ciphertext: None,
        grants: Grants::default(),
        shadows_factory: false,
    }
}
fn message(result: Result<impl Sized>) -> String {
    match result {
        Err(StoreError::ValueInput(message)) => message,
        _ => panic!("expected a concrete input error"),
    }
}

#[test]
fn stateless_values_project_only_has_independent_agent_and_workflow_grants() {
    let project = ProjectId::new();
    let mut entry = row(Some(project), "URL", Kind::Value);
    let spec = [input("URL", Kind::Value)];
    assert!(message(workflow_script_inputs(
        std::slice::from_ref(&entry),
        project,
        &spec,
        None
    ))
    .contains("URL is not granted"));
    entry.grants.workflows.insert(RELEASE.into());
    assert!(agent_list(std::slice::from_ref(&entry), project, "implementer").is_empty());
    entry.grants.agents.insert("implementer".into());
    let entries = [entry];
    assert_eq!(
        agent_value(&entries, project, "implementer", "URL".into()).unwrap(),
        "value-only"
    );
    assert_eq!(
        workflow_script_inputs(&entries, project, &spec, None).unwrap()["URL"],
        "value-only"
    );
    assert!(agent_list(&entries, ProjectId::new(), "implementer").is_empty());
    assert!(agent_list(&entries, project, "reviewer").is_empty());
}

#[test]
fn stateless_values_factory_requires_project_and_consumer() {
    let project = ProjectId::new();
    let mut entry = row(None, "URL", Kind::Value);
    entry.grants.agents.insert("implementer".into());
    assert!(agent_list(std::slice::from_ref(&entry), project, "implementer").is_empty());
    entry.grants.projects.insert(project);
    assert_eq!(
        agent_list(std::slice::from_ref(&entry), project, "implementer").len(),
        1
    );
    assert!(agent_list(std::slice::from_ref(&entry), project, "reviewer").is_empty());
    let spec = [input("URL", Kind::Value)];
    assert!(workflow_script_inputs(std::slice::from_ref(&entry), project, &spec, None).is_err());
    entry.grants.workflows.insert(RELEASE.into());
    assert!(workflow_script_inputs(std::slice::from_ref(&entry), project, &spec, None).is_ok());
    assert!(workflow_script_inputs(&[entry], ProjectId::new(), &spec, None).is_err());
}

#[test]
fn stateless_values_shadow_wins_even_when_denied_or_wrong_type() {
    let project = ProjectId::new();
    let mut global = row(None, "URL", Kind::Value);
    global.grants.projects.insert(project);
    global.grants.agents.insert("implementer".into());
    global.grants.workflows.insert(RELEASE.into());
    let mut entries = [row(Some(project), "URL", Kind::Secret), global];
    let spec = [input("URL", Kind::Value)];
    assert!(agent_list(&entries, project, "implementer").is_empty());
    assert!(
        message(workflow_script_inputs(&entries, project, &spec, None))
            .contains("URL is not granted")
    );
    entries[0].grants.agents.insert("implementer".into());
    entries[0].grants.workflows.insert(RELEASE.into());
    assert_eq!(
        agent_list(&entries, project, "implementer")[0].input.kind,
        Kind::Secret
    );
    assert!(matches!(
        agent_value(&entries, project, "implementer", "URL".into()),
        Err(StoreError::NotFound)
    ));
    assert!(
        message(workflow_script_inputs(&entries, project, &spec, None))
            .contains("URL must be a normal value")
    );
    assert!(message(workflow_script_inputs(
        &entries,
        project,
        &[input("MISSING", Kind::Value)],
        None
    ))
    .contains("MISSING is missing. Create"));
}

#[test]
fn stateless_google_monitoring_private_keys_are_encrypted_and_bound_to_the_access() {
    let vault = Vault::new(&[4; 32]).unwrap();
    let secret = "private-key-for-offline-test";
    let bytes = vault
        .seal("google-usage:v1:gemini-work", secret.into())
        .unwrap();
    assert!(!bytes
        .windows(secret.len())
        .any(|part| part == secret.as_bytes()));
    assert!(vault
        .decrypt("google-usage:v1:gemini-personal", bytes.clone())
        .is_err());
    assert_eq!(
        vault.decrypt("google-usage:v1:gemini-work", bytes).unwrap(),
        secret
    );
}

#[test]
fn stateless_values_secret_is_scoped_to_authorized_release_and_never_in_public_metadata() {
    const SECRET: &str = "ghp_example123";
    let vault = Vault::new(&[4; 32]).unwrap();
    let project = ProjectId::new();
    let mut secret = row(Some(project), "TOKEN", Kind::Secret);
    let scope = aad(Some(project), "TOKEN");
    let bytes = vault.seal(&scope, SECRET.into()).unwrap();
    assert_ne!(bytes, vault.seal(&scope, SECRET.into()).unwrap());
    assert!(!bytes
        .windows(SECRET.len())
        .any(|window| window == SECRET.as_bytes()));
    assert!(vault.decrypt(&aad(None, "TOKEN"), bytes.clone()).is_err());
    assert!(vault
        .decrypt(&aad(Some(project), "OTHER"), bytes.clone())
        .is_err());
    secret.ciphertext = Some(bytes);
    secret
        .grants
        .agents
        .insert(factory_protocol::releases::AGENT_ROLE.into());
    let spec = [input("TOKEN", Kind::Secret)];
    assert!(message(workflow_script_inputs(
        std::slice::from_ref(&secret),
        project,
        &spec,
        Some(&vault)
    ))
    .contains("TOKEN is not granted"));
    secret.grants.workflows.insert(RELEASE.into());
    assert_eq!(
        workflow_script_inputs(std::slice::from_ref(&secret), project, &spec, Some(&vault))
            .unwrap()["TOKEN"],
        SECRET
    );
    let mut tag = row(Some(project), "TAG", Kind::Value);
    tag.value = Some("v1.2.3".into());
    tag.grants.workflows.insert(RELEASE.into());
    let mut entries = [secret, tag];
    let list = serde_json::to_value(agent_list(
        &entries,
        project,
        factory_protocol::releases::AGENT_ROLE,
    ))
    .unwrap();
    assert_eq!(
        list,
        serde_json::json!([{"key":"TOKEN","kind":"secret","description":"Test purpose"}])
    );
    let entry = Entry {
        metadata: entries[0].metadata.clone(),
        grants: entries[0].grants.clone(),
        shadows_factory: false,
        value: None,
    };
    let public = serde_json::to_value(entry).unwrap();
    assert!(public.get("value").is_none());
    assert_eq!(
        serde_json::from_value::<Entry>(public)
            .unwrap()
            .metadata
            .input
            .key,
        "TOKEN"
    );
    assert!(agent_value(
        &entries,
        project,
        factory_protocol::releases::AGENT_ROLE,
        "TOKEN".into()
    )
    .is_err());
    let step = factory_protocol::releases::GithubStep {
        token: input("TOKEN", Kind::Secret),
        tag: input("TAG", Kind::Value),
    };
    let repo = "https://github.com/acme/app.git";
    let action = workflow_github_inputs(&vault, &entries, project, repo, &step).unwrap();
    assert_eq!(action.repository, ["acme", "app"]);
    assert_eq!(action.tag, "v1.2.3");
    assert!(action.authorization.is_sensitive());
    assert!(!format!("{:?}", action.authorization).contains(SECRET));
    entries[1].value = Some("not-a-tag".into());
    let error = message(workflow_github_inputs(
        &vault, &entries, project, repo, &step,
    ));
    assert!(error.contains("TAG must contain a tag") && !error.contains("not-a-tag"));
    assert!(github_repository("https://github.com/owner/../target").is_none());
    assert!(github_repository("https://github.com.example/owner/target").is_none());
}
