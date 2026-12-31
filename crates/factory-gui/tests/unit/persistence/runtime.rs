use super::*;

#[test]
fn embedded_runtime_extracts_privately_and_repairs_damaged_cache() {
    let root = tempfile::tempdir().unwrap();
    let runtime: &[(&str, &[u8])] = &[
        ("factoryd", b"factory fixture"),
        ("opencode", b"open fixture"),
    ];
    let cache = root.path().join("runtime");
    let directory = unpack_runtime(runtime, &cache).unwrap();
    let server = directory.join(format!("factoryd{}", std::env::consts::EXE_SUFFIX));
    factory_platform::ensure_private(&server).unwrap();
    assert_eq!(fs::read(&server).unwrap(), b"factory fixture");
    fs::write(&server, b"bad runtime!!!!").unwrap();
    assert_eq!(unpack_runtime(runtime, &cache).unwrap(), directory);
    assert_eq!(fs::read(&server).unwrap(), b"factory fixture");
}
