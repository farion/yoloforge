use super::*;

#[test]
fn stateless_command_profiles_and_skill_selection_have_explicit_scalar_storage() {
    assert_eq!(COLUMNS.split(',').map(str::trim).collect::<Vec<_>>(),[
        "command_id","prompt_utf8","user_prompt_utf8","role","read_only","factory_handoff",
        "discussion","manual_turn","defer_publication","direct_merge_prompt","merge_source",
        "merge_parent","approved_publication_source","merge_recovery","reviewed_merger",
        "repo_skills_selected","review_of","review_source","continuation_root","continuation_previous",
        "toolchain","start_command","test_command","provider_id","model_id","context_tokenizer",
        "context_knowledge_tokens","reasoning_variant",
    ]);
    let writer=include_str!("../../../../../src/store/command_storage/agents.rs")
        .split_whitespace().collect::<String>();
    assert!(writer.contains("letplaceholders=(1..=28)"));
    assert!(writer.contains("INSERTINTOcommand_agents({COLUMNS})VALUES({placeholders})"));
    for value in [ContextTokenizer::Cl100kBase,ContextTokenizer::O200kBase,ContextTokenizer::P50kBase] {
        assert_eq!(read_tokenizer(tokenizer(value)).unwrap(),value);
    }
    assert!(read_tokenizer("unmodeled").is_err());
    assert!(COLUMNS.contains("repo_skills_selected"));
    assert!(COLUMNS.contains("user_prompt_utf8"));
    assert!(!COLUMNS.contains("json"));
}
