//! Compile the bilingual catalog into type-checked Rust format expressions.
use std::{collections::BTreeMap, env, fs, path::PathBuf};
#[path = "../windows-icon.rs"]
mod windows_icon;

fn main() {
    windows_icon::embed();
    println!("cargo:rerun-if-env-changed=YOLOFORGE_BUILD_SOURCE");
    embed_factory_runtime();
    let mut messages = read_catalog("locales/messages.json");
    // The shared catalog takes precedence if it already defines a release message.
    for (key, translation) in read_catalog("locales/releases.json") {
        messages.entry(key).or_insert(translation);
    }
    let mut source = String::from(
        "// Generated from locale catalogs; do not edit.\n\
         macro_rules! tr {\n",
    );
    for (key, [de, en]) in &messages {
        assert!(!de.is_empty() && !en.is_empty(), "Missing translation for {key}");
        assert_eq!(fields(de), fields(en), "Format placeholders differ for {key}");
        // Arguments are forwarded verbatim so Rust checks formatting in both languages.
        // Templates cannot accidentally be rendered as literal "{placeholder}" text.
        if !de.contains('{') {
            source.push_str(&format!(
                "({key:?}) => {{ if $crate::i18n::is_german() {{ {de:?} }} else {{ {en:?} }} }};\n"
            ));
        }
        source.push_str(&format!(
            "({key:?}, $($args:tt)*) => {{ if $crate::i18n::is_german() {{ \
             format!({de:?}, $($args)*) }} else {{ format!({en:?}, $($args)*) }} }};\n"
        ));
    }
    source.push_str("}\npub(crate) use tr;\n");
    source.push_str("pub const CATALOG: &[(&str, &str, &str)] = &[\n");
    for (key, [de, en]) in &messages {
        source.push_str(&format!("({key:?}, {de:?}, {en:?}),\n"));
    }
    source.push_str("];\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("messages.rs"),
        source,
    )
    .unwrap();
}

fn read_catalog(path: &str) -> BTreeMap<String, [String; 2]> {
    // Validation checkouts can share a Cargo target directory with the desktop.
    // Track the actual source path, not a relative path from another checkout.
    let path=PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join(path);
    println!("cargo:rerun-if-changed={}",path.display());
    let contents = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}",path.display()));
    serde_json::from_str(&contents).unwrap_or_else(|error| panic!("{}: {error}",path.display()))
}

fn embed_factory_runtime() {
    println!("cargo:rerun-if-env-changed=YOLOFORGE_BUNDLE_DIR");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("factory_runtime.rs");
    let mut source = String::from("const EMBEDDED_RUNTIME: &[(&str, &[u8])] = &[\n");
    let mut image_bin = None;
    if let Some(directory) = env::var_os("YOLOFORGE_BUNDLE_DIR") {
        let directory = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
            .join("../..").join(directory);
        let suffix = if env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" { ".exe" } else { "" };
        if suffix == ".exe" { image_bin = Some(directory.join("vips/bin")); }
        for name in ["factoryd", "factory-runner", "opencode"] {
            let path = directory.join(format!("{name}{suffix}")).canonicalize()
                .unwrap_or_else(|error| panic!("Missing runtime binary {name}: {error}"));
            println!("cargo:rerun-if-changed={}", path.display());
            source.push_str(&format!("    ({name:?}, include_bytes!({:?})),\n", path.to_str().unwrap()));
        }
    }
    source.push_str("];\nconst EMBEDDED_VIPS: &[(&str, &[u8])] = &[\n");
    println!("cargo:rerun-if-env-changed=YOLOFORGE_VIPS_HOME");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
        if let Some(bin) = image_bin.or_else(|| env::var_os("YOLOFORGE_VIPS_HOME").map(|p| PathBuf::from(p).join("bin"))) {
            let bin = bin.canonicalize().expect("Stage libvips with scripts/install-image-runtime.py");
            println!("cargo:rerun-if-changed={}", bin.display());
            for name in ["vips.exe", "vipsheader.exe", "libvips-42.dll"] {
                assert!(bin.join(name).is_file(), "Missing Windows image runtime file: {name}");
            }
            let mut files: Vec<_> = fs::read_dir(bin).unwrap().map(|entry| entry.unwrap().path()).collect();
            files.sort();
            for path in files {
                let name = path.file_name().unwrap().to_str().unwrap();
                if matches!(name, "vips.exe" | "vipsheader.exe") || name.ends_with(".dll") {
                    source.push_str(&format!("    ({name:?}, include_bytes!({:?})),\n", path.to_str().unwrap()));
                }
            }
        }
    }
    source.push_str("];\n");
    fs::write(out, source).unwrap();
}

fn fields(text: &str) -> Vec<&str> {
    let mut fields = Vec::new();
    let mut remaining = text;
    while let Some(start) = remaining.find('{') {
        remaining = &remaining[start + 1..];
        if remaining.starts_with('{') {
            remaining = &remaining[1..];
            continue;
        }
        let end = remaining.find('}').expect("Unclosed format placeholder");
        fields.push(&remaining[..end]);
        remaining = &remaining[end + 1..];
    }
    fields.sort_unstable();
    fields
}
