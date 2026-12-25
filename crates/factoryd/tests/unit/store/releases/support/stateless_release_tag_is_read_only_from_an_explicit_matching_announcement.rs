#[test]
fn stateless_release_tag_is_read_only_from_an_explicit_matching_announcement() {
    assert_eq!(reported_tag(concat!(
        "building v9.9.9\n",
        "Release v1.2.3: Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=v4.5.6 wiederholen.\n",
        "Release v2.3.4: Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=v2.3.4 wiederholen.\n",
    )), Some("v2.3.4"));
    assert_eq!(reported_tag("building v9.9.9"), None);
}
