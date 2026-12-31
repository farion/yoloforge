/// Validate a path owned by a runner, not by the host doing the validation.
/// Runner catalogs can contain Unix and Windows paths on every platform.
pub fn absolute_runner_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/')
        || path.starts_with("\\\\")
        || (bytes.first().is_some_and(u8::is_ascii_alphabetic)
            && matches!(bytes.get(1..3), Some(b":\\" | b":/")))
}
