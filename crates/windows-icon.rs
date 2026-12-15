//! Shared executable branding; compiled by each native application's build script.
pub fn embed() {
    let path = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../deploy/yoloforge.ico");
    println!("cargo:rerun-if-changed={}", path.display());
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon(path.to_str().expect("Icon path must be UTF-8"))
            .compile()
            .expect("Embed YoloForge executable icon");
    }
}
