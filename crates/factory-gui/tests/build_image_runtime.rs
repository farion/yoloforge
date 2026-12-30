#[path = "../build/image_runtime.rs"]
mod image_runtime;

use std::{fs, path::PathBuf};

struct RuntimeFixture(PathBuf);

impl RuntimeFixture {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "yoloforge-vips-build-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        for name in ["vips.exe", "vipsheader.exe", "libvips-42.dll", "libjpeg.dll"] {
            fs::write(path.join(name), b"runtime fixture").unwrap();
        }
        Self(path)
    }
}

impl Drop for RuntimeFixture {
    fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); }
}

#[test]
fn windows_build_prefers_bundle_then_explicit_home_then_local_install() {
    let local = PathBuf::from("local");
    let home = PathBuf::from("custom");
    let bundle = PathBuf::from("bundle/vips/bin");
    let resolve = |bin, root| image_runtime::windows_bin(bin, root, Some(local.clone()));
    assert_eq!(resolve(Some(bundle.clone()), Some(home.clone())), Some(bundle));
    assert_eq!(resolve(None, Some(home.clone())), Some(home.join("bin")));
    let version = include_str!("../../../scripts/libvips-version.txt").trim();
    assert_eq!(resolve(None, None), Some(local.join(format!("yoloforge-build/vips-{version}/bin"))));
    assert_eq!(image_runtime::windows_bin(None, None, None), None);
}

#[test]
fn windows_build_cannot_silently_omit_the_image_runtime() {
    let error = image_runtime::windows_files(None).unwrap_err();
    assert!(error.contains("Missing Windows libvips build input"), "{error}");
    assert!(error.contains("install-image-runtime.py"), "{error}");
    assert!(error.contains("YOLOFORGE_VIPS_HOME"), "{error}");
}

#[test]
fn windows_build_requires_both_tools_and_the_library() {
    for name in ["vips.exe", "vipsheader.exe", "libvips-42.dll"] {
        let fixture = RuntimeFixture::new();
        fs::remove_file(fixture.0.join(name)).unwrap();
        let error = image_runtime::windows_files(Some(&fixture.0)).unwrap_err();
        assert!(error.contains(name), "{error}");
    }
}

#[test]
fn windows_build_embeds_all_dynamic_libraries_in_stable_order() {
    let fixture = RuntimeFixture::new();
    fs::write(fixture.0.join("README.txt"), b"not a runtime binary").unwrap();
    fs::create_dir(fixture.0.join("not-a-library.dll")).unwrap();
    let files = image_runtime::windows_files(Some(&fixture.0)).unwrap();
    let names: Vec<_> = files.iter().map(|path| path.file_name().unwrap().to_str().unwrap()).collect();
    assert_eq!(names, ["libjpeg.dll", "libvips-42.dll", "vips.exe", "vipsheader.exe"]);
    assert!(files.iter().all(|path| path.is_absolute()));
}

#[test]
fn windows_build_rejects_a_missing_runtime_directory() {
    let fixture = RuntimeFixture::new();
    let error = image_runtime::windows_files(Some(&fixture.0.join("missing"))).unwrap_err();
    assert!(error.contains("Cannot read Windows libvips directory"), "{error}");
}
