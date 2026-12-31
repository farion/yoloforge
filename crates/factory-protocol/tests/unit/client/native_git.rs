use super::*;

#[test]
fn graph_damage_survives_sanitization_for_checkout_repair() {
    let err = transfer_failure(
        "fetch",
        128,
        b"unable to find all commit-graph files: private",
    );
    assert!(recovery::object_failure(&err));
    assert!(err.is::<GraphFailure>());
    assert!(!format!("{err:#}").contains("private"));
}

#[test]
fn git_identifiers_are_not_http_status_codes() {
    let err = transfer_failure(
        "fetch",
        128,
        b"fatal: couldn't find remote ref refs/factory/commits/401403404",
    );
    assert!(recovery::object_failure(&err));
    assert!(!err.is::<GraphFailure>());
    assert!(err.to_string().contains("Git-Referenz"));
}

#[test]
fn transport_errors_hide_secrets_and_do_not_trigger_object_repair() {
    for (diagnostic, expected) in [
        ("The requested URL returned error: 503", "HTTP 503"),
        ("RPC failed; HTTP 403 curl 22", "Projektzugriff"),
        ("fatal: early EOF", "Verbindung"),
        ("cannot lock ref", "sperren"),
        ("No space left on device", "Speicherplatz"),
        ("fatal: unknown", "Übertragung abgebrochen"),
    ] {
        let mut bytes = format!("https://secret@factory/401404 {diagnostic}").into_bytes();
        bytes.push(0xff);
        let err = transfer_failure("fetch", 128, &bytes);
        assert!(err.to_string().contains(expected), "{err}");
        assert!(!format!("{err:#}").contains("secret"));
        assert!(!recovery::object_failure(&err));
    }
}
