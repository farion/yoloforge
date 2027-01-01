//! Use the installed compiler cache; never install tools or replace a user wrapper.
use super::*;
use std::{ffi::OsString, io::Write, net::TcpListener};

fn port(cache: &Path) -> Result<u16> {
    let path = cache.join("sccache-server-port");
    match fs::read_to_string(&path) {
        Ok(value) => {
            let port = value.trim().parse::<u16>()?;
            anyhow::ensure!(port != 0, "Invalid sccache port in {}", path.display());
            return Ok(port);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    // Keep a dedicated endpoint across runner restarts. A personal sccache
    // daemon must not silently supply a different cache directory/size limit.
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let selected = listener.local_addr()?.port();
    let mut temporary = tempfile::NamedTempFile::new_in(cache)?;
    write!(temporary, "{selected}")?;
    temporary.as_file().sync_all()?;
    match temporary.persist_noclobber(&path) {
        Ok(_) => Ok(selected),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => port(cache),
        Err(error) => Err(error.error.into()),
    }
}

fn configuration(cache: &Path, binary: &Path) -> Result<Vec<(OsString, OsString)>> {
    let directory = cache.join("sccache");
    factory_platform::private_dir(&directory)?;
    Ok(vec![
        ("RUSTC_WRAPPER".into(), binary.as_os_str().into()),
        ("CARGO_INCREMENTAL".into(), "0".into()),
        (
            "SCCACHE_DIR".into(),
            crate::workspace::git_path(&directory)?.as_ref().into(),
        ),
        ("SCCACHE_CACHE_SIZE".into(), "20G".into()),
        (
            "SCCACHE_SERVER_PORT".into(),
            port(cache)?.to_string().into(),
        ),
        // sccache's documented native fallback executes rustc normally if its
        // optional daemon is unavailable. Compiler errors still propagate.
        ("SCCACHE_IGNORE_SERVER_IO_ERROR".into(), "1".into()),
    ])
}

fn resolve(
    cache: &Path,
    wrapper: Option<OsString>,
    paths: Option<OsString>,
) -> Result<Vec<(OsString, OsString)>> {
    if let Some(wrapper) = wrapper {
        return Ok(vec![("RUSTC_WRAPPER".into(), wrapper)]);
    }
    let Some(paths) = paths else {
        return Ok(Vec::new());
    };
    let executable = if cfg!(windows) {
        "sccache.exe"
    } else {
        "sccache"
    };
    let Some(binary) = std::env::split_paths(&paths)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(executable))
        .find(|path| factory_platform::is_executable(path))
    else {
        return Ok(Vec::new());
    };
    configuration(cache, &binary)
}

pub(crate) fn environment(cache: &Path) -> Vec<(OsString, OsString)> {
    match resolve(
        cache,
        std::env::var_os("RUSTC_WRAPPER"),
        std::env::var_os("PATH"),
    ) {
        Ok(env) => env,
        Err(error) => {
            eprintln!("Optional sccache unavailable; using rustc directly: {error:#}");
            Vec::new()
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/build_cache_compiler.rs"]
mod tests;
