use super::*;

#[test]
fn stateless_command_profiles_and_skill_selection_have_explicit_scalar_storage() {
    assert_eq!(COLUMNS.split(',').count(),27);
    for value in [ContextTokenizer::Cl100kBase,ContextTokenizer::O200kBase,ContextTokenizer::P50kBase] {
        assert_eq!(read_tokenizer(tokenizer(value)).unwrap(),value);
    }
    assert!(read_tokenizer("unmodeled").is_err());
    assert!(COLUMNS.contains("repo_skills_selected"));
    assert!(COLUMNS.contains("user_prompt_utf8"));
    assert!(!COLUMNS.contains("json"));
}
