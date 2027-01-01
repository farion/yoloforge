use super::*;

#[test]
fn statistics_final_snapshot_keeps_net_counts_across_missing_intermediate_capture() {
    let initial = FileState::from_bytes(b"keep\nold\n");
    let edited = FileState::from_bytes(b"keep\nintermediate\n");
    let saved = FileState::from_bytes(b"keep\nnew\nextra\n");
    let mut ledger = LocalFileLedger {
        initial: None,
        latest: (String::new(), false, FileState::from_bytes(b"")),
        revision: 0,
    };
    ledger.record(
        "001".into(),
        true,
        true,
        initial.clone(),
        edited.clone(),
        false,
    );
    // The final snapshot has an arbitrary placeholder before-state. It must
    // supply only the endpoint, not replace the original user baseline.
    ledger.record(
        "003".into(),
        false,
        true,
        FileState::from_bytes(b""),
        saved.clone(),
        true,
    );
    let summary = ledger.summary("src/result.rs").unwrap();
    assert_eq!((summary.added, summary.removed), (2, 1));
    assert_eq!(summary.before_hash, initial.identity(true));
    assert_eq!(summary.after_hash, saved.identity(true));
    let links = [
        crate::statistics_native::FileChainLink {
            before: Some(summary.before_hash.clone()),
            after: Some(edited.identity(true)),
            final_boundary: false,
        },
        crate::statistics_native::FileChainLink {
            before: None,
            after: None,
            final_boundary: false,
        },
        crate::statistics_native::FileChainLink {
            before: Some(FileState::from_bytes(b"").identity(false)),
            after: Some(summary.after_hash),
            final_boundary: true,
        },
    ];
    assert!(crate::statistics_native::file_net_complete(&links, true));
    assert!(!crate::statistics_native::file_net_complete(&links, false));
}

#[test]
fn statistics_nonempty_text_cannot_silently_lose_its_local_fingerprints() {
    let mut wire = serde_json::to_value(FileState::from_bytes(b"existing\n")).unwrap();
    wire["dictionary"] = serde_json::json!([]);
    wire["order"] = serde_json::json!([]);
    assert!(serde_json::from_value::<FileState>(wire).is_err());
    let empty = FileState::from_bytes(b"");
    assert_eq!(
        serde_json::from_value::<FileState>(serde_json::to_value(&empty).unwrap()).unwrap(),
        empty
    );
}
#[test]
fn statistics_compact_dictionary_has_the_same_line_semantics_as_complete_local_bytes() {
    let texts = [
        "",
        "a",
        "a\n",
        "a\nb\n",
        "b\na\n",
        "a\na\nb",
        "b\nb\na\n",
        "\r\nx\n",
    ];
    for before in texts {
        for after in texts {
            let a = FileState::from_bytes(before.as_bytes());
            let b = FileState::from_bytes(after.as_bytes());
            let raw = crate::statistics::file_observations(
                &serde_json::json!({"content":[{
                    "type":"tool","id":"edit","state":{"status":"completed","metadata":{
                        "filediff":{"path":"a","before":before,"after":after}
                    }}
                }]}),
                None,
            );
            assert_eq!(a.delta(&b), raw[0].delta());
            assert_eq!(
                serde_json::from_value::<FileState>(serde_json::to_value(&a).unwrap()).unwrap(),
                a
            );
        }
    }
}
#[test]
fn statistics_local_fingerprints_keep_reverts_reordering_and_user_baselines_without_contents() {
    let state = FileState::from_bytes;
    let user = state(b"user\n");
    let edit = state(b"user\nagent\n");
    assert_eq!(user.delta(&edit), (1, 0));
    let mut ledger = LocalFileLedger {
        initial: None,
        latest: ("".into(), false, state(b"")),
        revision: 0,
    };
    ledger.record("002".into(), true, true, edit.clone(), user.clone(), false);
    ledger.record("001".into(), true, true, user.clone(), edit.clone(), false);
    let summary = ledger.summary("a.rs").unwrap();
    assert_eq!((summary.added, summary.removed), (0, 0));
    let revision = summary.revision;
    assert!(!ledger.record("001".into(), true, true, user.clone(), edit.clone(), false));
    assert_eq!(ledger.revision, revision);
    let serialized = serde_json::to_string(&summary).unwrap();
    for forbidden in [
        "user\\n",
        "agent\\n",
        "lines",
        "before_content",
        "after_content",
    ] {
        assert!(!serialized.contains(forbidden));
    }
    assert_eq!(state(b"\0").delta(&state(b"binary")), (0, 0));
    assert_ne!(state(b"").identity(false), state(b"").identity(true));
    assert_eq!(state(b"a\nb").delta(&state(b"a\nb\n")), (1, 1));
}
