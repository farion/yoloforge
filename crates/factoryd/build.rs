use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf, time::Duration};
#[path = "../windows-icon.rs"]
mod windows_icon;
#[path = "tests/unit/bundle_target.rs"]
mod bundle_target;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    windows_icon::embed();
    const VERSION: &str = "16.16.0";
    println!("cargo:rerun-if-changed=postgres/bundles.sha256");
    println!("cargo:rerun-if-env-changed=FACTORY_POSTGRES_ARCHIVE");
    let target = env::var("TARGET")?;
    let target = bundle_target::bundle_target(&target);
    let stem = format!("postgresql-{VERSION}-{target}");
    let filename = format!("{stem}.tar.gz");
    let checksum = include_str!("postgres/bundles.sha256")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find_map(|(hash, name)| (name == filename).then_some(hash))
        .ok_or_else(|| format!("No embedded PostgreSQL bundle pinned for target {target}"))?;

    let source = if let Some(path) = env::var_os("FACTORY_POSTGRES_ARCHIVE") {
        let path = PathBuf::from(path);
        println!("cargo:rerun-if-changed={}", path.display());
        path
    } else {
        let cache = env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
            .ok_or("Cannot find Cargo cache; set FACTORY_POSTGRES_ARCHIVE")?
            .join("factory-postgres");
        fs::create_dir_all(&cache)?;
        let path = cache.join(&filename);
        if !path.exists() {
            let url = format!("https://github.com/theseus-rs/postgresql-binaries/releases/download/{VERSION}/{filename}");
            let client = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(300))
                .build()?;
            let mut download = client.get(url).send()?.error_for_status()?;
            let mut staged = tempfile::NamedTempFile::new_in(&cache)?;
            std::io::copy(&mut download, &mut staged)?;
            let bytes = fs::read(staged.path())?;
            if format!("{:x}", Sha256::digest(&bytes)) != checksum {
                return Err("Downloaded PostgreSQL bundle checksum mismatch".into());
            }
            staged.as_file().sync_all()?;
            if let Err(error) = staged.persist_noclobber(&path) {
                if error.error.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(error.error.into());
                }
            }
        }
        path
    };
    let bytes = fs::read(&source)?;
    if format!("{:x}", Sha256::digest(&bytes)) != checksum {
        return Err(format!("PostgreSQL bundle checksum mismatch: {}", source.display()).into());
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").ok_or("OUT_DIR missing")?);
    fs::write(output.join("postgresql.tar.gz"), bytes)?;
    println!("cargo:rustc-env=FACTORY_POSTGRES_STEM={stem}");
    println!("cargo:rustc-env=FACTORY_POSTGRES_HASH={checksum}");
    Ok(())
}
