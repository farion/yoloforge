use super::*;
#[test]
fn frames_handle_split_crlf_and_multiple_events() {
    let mut f = Frames::default();
    assert!(f.push("data: one\r").unwrap().is_empty());
    assert_eq!(
        f.push("\n\r\ndata: two\n\npartial").unwrap(),
        vec!["data: one", "data: two"]
    );
    assert_eq!(f.push("\n\n").unwrap(), vec!["partial"]);
}
#[test]
fn refuses_remote_plaintext_and_url_credentials() {
    for url in [
        "http://example.com",
        "http://secret@localhost",
        "http://localhost/?token=secret",
    ] {
        assert!(Api::new(Registration {
            url: url.into(),
            password: "secret".into()
        })
        .is_err());
    }
}
