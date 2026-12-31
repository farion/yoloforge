thread_local! {
    static CHECK_DIAGNOSTIC: std::cell::RefCell<Option<String>> = const {std::cell::RefCell::new(None)};
}

fn capture_check_diagnostic(message: &str) -> bool {
    CHECK_DIAGNOSTIC.with(|capture| {
        let mut capture = capture.borrow_mut();
        if capture.is_none() {
            return false;
        }
        *capture = Some(message.to_owned());
        true
    })
}

pub(in crate::store) fn check_original(
    kind: Option<(&str, &str)>,
    id: &str,
    value: &V,
) -> std::result::Result<(), String> {
    CHECK_DIAGNOSTIC.with(|capture| *capture.borrow_mut() = Some(String::new()));
    let checked = if let Some((kind, aggregate)) = kind {
        validate_event_identity(kind, aggregate, value)
            .and_then(|_| event_variant(kind, value).map(|_| ()))
    } else {
        request_variant(id, value, None).map(|_| ())
    };
    let diagnostic =
        CHECK_DIAGNOSTIC.with(|capture| capture.borrow_mut().take().unwrap_or_default());
    checked.map_err(|_| {
        if diagnostic.is_empty() {
            "historical adapter validation failed".into()
        } else {
            diagnostic
        }
    })
}
