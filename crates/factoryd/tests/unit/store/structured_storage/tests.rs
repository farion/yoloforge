#[test]
fn stateless_node_batches_bound_bytes_and_preserve_oversized_scalars() {
    let value=serde_json::json!({"native":"x".repeat(300_000)});
    let rows=(0..100).flat_map(|id|super::flatten_value(&value).into_iter()
        .map(move |node|(id.to_string(),node))).collect::<Vec<_>>();
    let mut rest=rows.as_slice();
    let mut visited=0;
    while !rest.is_empty() {
        let count=super::node_batch_len(rest);
        assert!(count>0&&count<=256);
        let (batch,next)=rest.split_at(count);
        let bytes=batch.iter().map(|(_,n)|n.text_utf8.as_ref().map_or(0,|v|v.len()*2)).sum::<usize>();
        assert!(bytes<=1_048_576);
        visited+=count;
        rest=next;
    }
    assert_eq!(visited,rows.len());
    let huge=super::flatten_value(&serde_json::json!("z".repeat(3_604_839)));
    let scalar=vec![("event".to_owned(),huge[0].clone()),("other".to_owned(),huge[0].clone())];
    assert_eq!(super::node_batch_len(&scalar),1);
    assert_eq!(scalar[0].1.text_utf8.as_ref().unwrap().len(),3_604_839);
}
use super::*;

#[test]
fn stateless_structured_tree_round_trips_scalars_nuls_exact_u64_and_nested_collections() {
    let complex = serde_json::json!({
        "id": "msg_1",
        "type": "assistant",
        "null_field": null,
        "bool_true": true,
        "bool_false": false,
        "signed_min": i64::MIN,
        "unsigned_max": u64::MAX,
        "float_val": 0.012345,
        "nul_text": "Original\0λ\\u0000🦀",
        "empty_array": [],
        "empty_object": {},
        "content": [
            {"type": "text", "text": "First"},
            {"type": "tool", "name": "read", "state": {"status": "completed", "input": {"offset": 1, "paths": ["a", "b"]}}}
        ]
    });
    let nodes = flatten_value(&complex);
    assert_eq!(unflatten_nodes(&nodes).unwrap(), complex);
    assert!(!value_has_attachment(&complex));
    let with_att = serde_json::json!({"files": [{"name": "a.png", "mime": "image/png", "data": "eA=="}]});
    assert!(value_has_attachment(&with_att));
}
