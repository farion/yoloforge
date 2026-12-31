use super::*;

#[test]
fn stateless_command_profiles_and_skill_selection_have_explicit_scalar_storage() {
    assert_eq!(
        COLUMNS.split(',').map(str::trim).collect::<Vec<_>>(),
        [
            "command_id",
            "prompt_utf8",
            "user_prompt_utf8",
            "role",
            "read_only",
            "factory_handoff",
            "discussion",
            "manual_turn",
            "defer_publication",
            "direct_merge_prompt",
            "merge_source",
            "merge_parent",
            "approved_publication_source",
            "merge_recovery",
            "reviewed_merger",
            "repo_skills_selected",
            "review_of",
            "review_source",
            "continuation_root",
            "continuation_previous",
            "toolchain",
            "start_command",
            "test_command",
            "provider_id",
            "model_id",
            "context_tokenizer",
            "context_knowledge_tokens",
            "reasoning_variant",
        ]
    );
    let mut spec = spec("Grüße\0🙂");
    let id = CommandId::new();
    let legacy = bindings(id, &spec);
    assert!(matches!(legacy["command_id"], pg::Value::Text(ref value) if value == &id.to_string()));
    assert!(
        matches!(legacy["prompt_utf8"], pg::Value::Binary(ref bytes) if bytes.as_ref() == spec.prompt.as_bytes())
    );
    assert!(matches!(legacy["user_prompt_utf8"], pg::Value::Null));
    assert!(matches!(
        legacy["repo_skills_selected"],
        pg::Value::Boolean(false)
    ));
    assert!(matches!(legacy["context_tokenizer"], pg::Value::Null));
    assert!(matches!(
        legacy["context_knowledge_tokens"],
        pg::Value::Null
    ));

    spec.repo_skills = Some(vec![]);
    spec.user_prompt = Some(String::new());
    spec.profile.context_planning = Some(ContextPlanning {
        tokenizer: ContextTokenizer::O200kBase,
        knowledge_tokens: 8192,
    });
    let explicit = bindings(id, &spec);
    assert!(matches!(
        explicit["repo_skills_selected"],
        pg::Value::Boolean(true)
    ));
    assert!(
        matches!(explicit["user_prompt_utf8"], pg::Value::Binary(ref bytes) if bytes.is_empty())
    );
    assert!(
        matches!(explicit["context_tokenizer"], pg::Value::Text(ref name) if name == "o200k_base")
    );
    assert!(matches!(
        explicit["context_knowledge_tokens"],
        pg::Value::Integer(8192)
    ));
}

fn spec(prompt: &str) -> AgentSpec {
    serde_json::from_value(serde_json::json!({
        "prompt": prompt,
        "profile": ExecutionProfile::default()
    }))
    .unwrap()
}

fn bindings(id: CommandId, spec: &AgentSpec) -> BTreeMap<&'static str, pg::Value> {
    let values = agent_values(id, spec);
    let columns = COLUMNS.split(',').map(str::trim);
    assert_eq!(columns.clone().count(), values.len());
    columns.zip(values).collect()
}

#[test]
fn stateless_merge_markers_require_the_matching_role_and_exact_source() {
    let source = CommandId::new();
    let id = CommandId::new();
    let mut agent = spec(&format!("{DIRECT_MERGE_PREFIX}{source}"));
    assert!(matches!(
        bindings(id, &agent)["merge_source"],
        pg::Value::Null
    ));
    agent.role = MERGER_ROLE.into();
    assert!(
        matches!(bindings(id, &agent)["merge_source"], pg::Value::Text(ref s) if s == &source.to_string())
    );
    agent.prompt.push_str("\nextra");
    assert!(matches!(
        bindings(id, &agent)["merge_source"],
        pg::Value::Null
    ));
    agent.prompt = format!(
        "{MERGE_PARENT_PREFIX}{source}\n{MERGER_RECOVERY_PROMPT_MARKER}\n{REVIEWED_MERGER_POLICY}"
    );
    let recovery = bindings(id, &agent);
    assert!(matches!(recovery["merge_parent"], pg::Value::Text(ref s) if s == &source.to_string()));
    assert!(matches!(
        recovery["merge_recovery"],
        pg::Value::Boolean(true)
    ));
    assert!(matches!(
        recovery["reviewed_merger"],
        pg::Value::Boolean(true)
    ));
    agent.role = APPROVED_PUBLICATION_ROLE.into();
    let unrelated = bindings(id, &agent);
    assert!(matches!(
        unrelated["merge_recovery"],
        pg::Value::Boolean(false)
    ));
    assert!(matches!(
        unrelated["reviewed_merger"],
        pg::Value::Boolean(false)
    ));
    agent.prompt = source.to_string();
    assert!(
        matches!(bindings(id, &agent)["approved_publication_source"], pg::Value::Text(ref s) if s == &source.to_string())
    );
}
