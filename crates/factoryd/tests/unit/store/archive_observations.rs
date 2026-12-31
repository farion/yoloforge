use super::*;

#[test]
fn stateless_committed_archive_skips_references_without_shifting_native_bodies() {
    let cache = Bodies::default();
    cache.committed(
        vec![12, 15, 16],
        ["first", "shared", "last"].map(String::from).into_iter(),
        vec![
            Some(bytes::Bytes::from_static(br#"{"id":"a"}"#)),
            None,
            Some(bytes::Bytes::from_static(br#"{"id":"c"}"#)),
        ],
    );
    let rows = cache
        .resolve(
            [
                (12, "first".into()),
                (15, "shared".into()),
                (16, "last".into()),
            ],
            |ids| {
                assert_eq!(ids, [15]);
                Ok(BTreeMap::from([(15, serde_json::json!({"id":"b"}))]))
            },
        )
        .unwrap();
    for (seq, id) in [(12, "a"), (15, "b"), (16, "c")] {
        assert_eq!(rows[&seq]["id"], id);
    }
    let corrected = cache
        .resolve([(16, "purged".into())], |ids| {
            assert_eq!(ids, [16]);
            Ok(BTreeMap::from([(16, serde_json::json!({"id":"redacted"}))]))
        })
        .unwrap();
    assert_eq!(corrected[&16]["id"], "redacted");
}

#[test]
fn stateless_archive_observation_is_snapshot_scoped_and_batches_corrections() {
    let cache = Bodies::default();
    let old = (1, "old".to_owned());
    let removed = (2, "deleted".to_owned());
    let original = serde_json::json!({"message":"λ\u{0000}","parts":[{"input":true}]});
    let mut first = cache
        .resolve([old.clone(), removed], |ids| {
            assert_eq!(ids, [1, 2]);
            Ok(BTreeMap::from([
                (1, original.clone()),
                (2, serde_json::json!("gone")),
            ]))
        })
        .unwrap();
    first.get_mut(&1).unwrap()["author"] = serde_json::json!("only in this response");
    let previous = cache
        .resolve([old.clone()], |_| panic!("reloaded unchanged content"))
        .unwrap();
    assert_eq!(previous, BTreeMap::from([(1, original.clone())]));
    let corrected = cache
        .resolve([(1, "new".into()), (3, "another".into())], |ids| {
            assert_eq!(ids, [1, 3]);
            Ok(BTreeMap::from([
                (1, serde_json::json!("fixed")),
                (3, serde_json::json!(42)),
            ]))
        })
        .unwrap();
    assert_eq!(corrected[&1], "fixed");
    assert_eq!(cache.resolve([old], |_| panic!()).unwrap()[&1], original);
    assert!(cache.resolve([], |_| panic!()).unwrap().is_empty());
}
