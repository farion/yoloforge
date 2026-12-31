#[test]
fn stateless_chat_reference_never_accepts_a_failed_reservation() {
    let id = "12345678-1234-4234-8234-123456789abc".parse().unwrap();
    assert_eq!(
        chat_reference("DEMO", id, std::iter::repeat(id), |_| Ok::<_, ()>(false)),
        Ok(None)
    );
    let mut attempts = 0;
    assert_eq!(
        chat_reference("DEMO", id, std::iter::repeat(id), |_| {
            attempts += 1;
            Err("storage error")
        }),
        Err("storage error")
    );
    assert_eq!(
        attempts, 1,
        "Storage errors must propagate without further writes"
    );
}
