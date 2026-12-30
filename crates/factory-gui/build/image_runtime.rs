use std::{fs, path::{Path, PathBuf}};

pub fn windows_bin(bundle_bin: Option<PathBuf>, home: Option<PathBuf>, local: Option<PathBuf>) -> Option<PathBuf> {
    bundle_bin.or_else(|| home.map(|path| path.join("bin"))).or_else(|| {
        let version = include_str!("../../../scripts/libvips-version.txt").trim();
        local.map(|path| path.join("yoloforge-build").join(format!("vips-{version}")).join("bin"))
    })
}

/// Every Windows GUI, including a Cargo development build, needs the decoder.
/// Do not silently emit an empty embedded runtime and defer failure to the UI.
pub fn windows_files(bin: Option<&Path>) -> Result<Vec<PathBuf>, String> {
    let setup = "Run python scripts/install-image-runtime.py <directory outside the checkout>, \
        then set YOLOFORGE_VIPS_HOME to that directory before running Cargo.";
    let bin = bin.ok_or_else(|| format!("Missing Windows libvips build input. {setup}"))?;
    let bin = bin.canonicalize()
        .map_err(|error| format!("Cannot read Windows libvips directory {}: {error}. {setup}", bin.display()))?;
    for name in ["vips.exe", "vipsheader.exe", "libvips-42.dll"] {
        if !bin.join(name).is_file() {
            return Err(format!("Missing Windows image runtime file: {}. {setup}", bin.join(name).display()));
        }
    }
    let mut files = fs::read_dir(&bin)
        .map_err(|error| format!("Cannot read {}: {error}", bin.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("Cannot list {}: {error}", bin.display()))?;
    files.retain(|path| {
        path.is_file() && path.file_name().and_then(|name| name.to_str()).is_some_and(|name|
            matches!(name, "vips.exe" | "vipsheader.exe") || name.ends_with(".dll"))
    });
    files.sort();
    Ok(files)
}
