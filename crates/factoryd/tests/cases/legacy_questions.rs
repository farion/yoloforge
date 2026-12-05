/// Restore the actual pre-75 question schema in fixtures with no questions.
/// Merely changing factory_schema.version would test an impossible mixed schema.
pub fn restore_schema_74(db:&factoryd::database::Connection) {
    assert_eq!(db.query_row("SELECT count(*) FROM questions",[],|r|r.get::<_,u64>(0)).unwrap(),0);
    let legacy=include_str!("../../postgres/071_relational_structured_values.sql");
    for name in ["question_answer_nodes","question_payload_nodes"] {
        let definition=legacy.split(&format!("CREATE TABLE {name}")).nth(1).unwrap()
            .split_once(';').unwrap().0;
        db.execute_batch(&format!("CREATE TABLE {name}{definition};")).unwrap();
    }
    db.execute_batch("ALTER TABLE questions ADD COLUMN clarification_answer text,ADD COLUMN answer_decision text;
        DROP TABLE question_answer_selections,question_answer_values;
        ALTER TABLE questions DROP COLUMN answer_present;
        ALTER TABLE questions ADD COLUMN title text,ADD COLUMN description text,
        ADD COLUMN first_field_title text,ADD COLUMN first_header text,ADD COLUMN first_question text,
        ADD COLUMN clarification_ticket_id text,ADD COLUMN clarification_source_command text,
        ADD COLUMN clarification_stage text,ADD COLUMN permission_action text,
        ADD COLUMN direct_intent_title text,ADD COLUMN direct_intent_prompt text,
        ADD COLUMN direct_intent_enqueue boolean,ADD COLUMN has_attachment boolean NOT NULL DEFAULT false;
        DROP TABLE question_native,question_form_fields,question_form_options,question_form_conditions,
        question_form_default_selections,question_legacy_items,question_legacy_options,
        question_permission_resources,question_permission_save_patterns,
        question_native_answers,question_native_answer_selections;").unwrap();
}
