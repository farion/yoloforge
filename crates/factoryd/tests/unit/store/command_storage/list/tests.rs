use super::*;

#[test]
fn stateless_command_list_reads_metadata_not_execution_inputs() {
    for sql in [AGENT_COLUMNS,PROGRESS_COLUMNS,RESULT_COLUMNS] {
        for forbidden in ["json","prompt_utf8","user_prompt","toolchain","start_command","test_command",
            "input_blobs","content","local_mcps"] {
            assert!(!sql.contains(forbidden));
        }
    }
    for sql in [PROGRESS_COLUMNS,RESULT_COLUMNS] {assert!(sql.contains("FROM 1 FOR 644"));}
    assert!(PROGRESS_COLUMNS.contains(" AS progress_id"));
    assert!(RESULT_COLUMNS.contains(" AS result_id"));
    assert!(RESULT_COLUMNS.contains(" AS result_preview"));
    assert!(!RESULT_COLUMNS.contains(" AS preview"));
}

#[test]
fn stateless_command_list_previews_preserve_unicode_boundaries_nuls_and_publication_markers() {
    for text in ["Original\0λ\\u0000".to_owned(),"🙂".repeat(200),"λ".repeat(400)] {
        let prefix=text.as_bytes().iter().take(644).copied().collect();
        let expected=if text.chars().count()>160 {
            text.chars().take(159).chain(std::iter::once('…')).collect()
        } else {text.clone()};
        assert_eq!(preview(prefix).unwrap(),expected);
    }
    assert_eq!(preview(vec![b'a',0xf0,0x9f]).unwrap(),"a");
    assert!(preview(vec![0xff,b'a']).is_err());
    assert_eq!(markers(None,true,true),format!("\n{MERGER_RECOVERY_PROMPT_MARKER}\n{REVIEWED_MERGER_POLICY}"));
    let id=CommandId::new().to_string();
    assert_eq!(markers(Some(id.clone()),false,false),format!("{DIRECT_MERGE_PREFIX}{id}"));
}
