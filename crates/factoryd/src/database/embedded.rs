//! Offline PostgreSQL lifecycle. Only build.rs downloads; this module uses bytes
//! linked into the Factory executable and keeps the cluster across restarts.
use super::{Connection, Error, Result};
use fs2::FileExt;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

const ARCHIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/postgresql.tar.gz"));
const STEM: &str = env!("FACTORY_POSTGRES_STEM");
const HASH: &str = env!("FACTORY_POSTGRES_HASH");
const START_TIMEOUT: Duration = Duration::from_secs(60);

fn fail(message: impl std::fmt::Display) -> Error {
    Error::Configuration(message.to_string())
}
fn io(error: std::io::Error) -> Error {
    fail(error)
}

pub(super) struct Server {
    install: PathBuf,
    data: PathBuf,
    log: PathBuf,
    control_log: PathBuf,
    // Held until the owned server is stopped, including on startup errors.
    _lock: File,
}

impl Server {
    pub(super) fn start(prefix: &Path) -> Result<(String, Arc<Self>)> {
        let mut root = prefix.as_os_str().to_os_string();
        root.push(".postgres");
        let root = PathBuf::from(root);
        fs::create_dir_all(&root).map_err(io)?;
        let root = fs::canonicalize(root).map_err(io)?;
        // PostgreSQL's native Windows tools do not accept Rust's extended-length
        // canonical paths (\\?\C:\... / \\?\UNC\...). Keep an absolute path, but
        // use the ordinary drive or UNC spelling in every subprocess argument.
        #[cfg(windows)]
        let root = postgres_windows_directory(&root)?;
        private_directory(&root)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(root.join("owner.lock"))
            .map_err(io)?;
        lock.try_lock_exclusive().map_err(|_| fail(format!(
            "Local PostgreSQL is already owned by another Factory: {}. Use a different --database prefix or stop that Factory.",
            root.display()
        )))?;
        let install = install(&root)?;
        let log = root.join("postgres.log");
        let control_log = root.join("control.log");
        let data = root.join("data");
        let password_path = root.join("password");
        let password = if password_path.exists() {
            let password = fs::read_to_string(&password_path).map_err(io)?;
            if password.len() != 64 || !password.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(fail(
                    "Invalid local PostgreSQL password file; restore it from the cluster backup",
                ));
            }
            password
        } else {
            if data.exists() {
                return Err(fail("Local PostgreSQL data exists without its password file; restore the password from backup"));
            }
            use ring::rand::{SecureRandom, SystemRandom};
            let mut secret = [0u8; 32];
            SystemRandom::new()
                .fill(&mut secret)
                .map_err(|_| fail("Cannot generate PostgreSQL password"))?;
            let password = secret
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            let mut file = tempfile::NamedTempFile::new_in(&root).map_err(io)?;
            file.write_all(password.as_bytes()).map_err(io)?;
            file.as_file().sync_all().map_err(io)?;
            file.persist_noclobber(&password_path)
                .map_err(|e| io(e.error))?;
            password
        };
        if !data.exists() {
            // initdb is staged too: interruption never turns a half-built cluster
            // into the persistent data directory.
            let stage = tempfile::tempdir_in(&root).map_err(io)?;
            let staged_data = stage.path().join("data");
            let mut init = command(&install, "initdb")?;
            init.arg("-D")
                .arg(&staged_data)
                .arg("--username=postgres")
                .arg("--encoding=UTF8")
                .arg("--locale=C")
                .arg("--auth-host=scram-sha-256")
                .arg("--auth-local=scram-sha-256")
                .arg("--pwfile")
                .arg(&password_path);
            run(&mut init, &log, START_TIMEOUT)?;
            fs::rename(staged_data, &data).map_err(io)?;
        }
        let major = fs::read_to_string(data.join("PG_VERSION")).map_err(io)?;
        if major.trim() != "16" {
            return Err(fail("Local PostgreSQL cluster requires a different major version; upgrade it explicitly before starting"));
        }

        // A killed Factory can leave PostgreSQL alive. The exclusive owner lock
        // proves no other Factory owns this prefix; use PostgreSQL's own control
        // tool to stop that cluster, never delete PID files or signal guessed PIDs.
        let mut status = command(&install, "pg_ctl")?;
        status.arg("status").arg("-D").arg(&data);
        let status = run_status(&mut status, &control_log, Duration::from_secs(10))?;
        match status.code() {
            Some(0) => stop(&install, &data, &control_log)?,
            Some(3) => {}
            _ => {
                return Err(fail(format!(
                    "Cannot inspect local PostgreSQL; see {}",
                    log.display()
                )))
            }
        }

        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(io)?;
        let port = listener.local_addr().map_err(io)?.port();
        let server = Self {
            install,
            data,
            log,
            control_log,
            _lock: lock,
        };
        // pg_ctl is not just a convenience wrapper: on Windows it removes
        // administrator privileges before launching postgres. A direct spawn
        // is rejected by postgres on elevated desktops and GitHub's runners.
        // Use the same lifecycle on every platform so local tests cover it.
        let mut start = command(&server.install, "pg_ctl")?;
        start.arg("start").arg("-D").arg(&server.data)
            .arg("-l").arg(&server.log).arg("-w")
            .arg("-t").arg(START_TIMEOUT.as_secs().to_string())
            .arg("-o").arg(format!(
                "-p {port} -h 127.0.0.1 -c unix_socket_directories= -c fsync=on -c full_page_writes=on -c synchronous_commit=on"
            ));
        // Keep ownership through startup failures too: Drop stops only this
        // locked cluster, even if pg_ctl times out after spawning the server.
        drop(listener);
        // Keep pg_ctl output separate: cmd.exe owns the server log handle on
        // Windows, so reopening it for controller output can hit sharing locks.
        run(&mut start, &server.control_log, START_TIMEOUT + Duration::from_secs(5))
            .map_err(|error| log_error(error, &server.log))?;
        let url = format!("postgresql://postgres:{password}@127.0.0.1:{port}/postgres?sslmode=disable&connect_timeout=2");
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            if let Ok(connection) = Connection::connect(url.clone()) {
                let exists: bool = connection.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pg_database WHERE datname='factory')",
                    [],
                    |row| row.get(0),
                )?;
                if !exists {
                    connection.execute_batch("CREATE DATABASE factory")?;
                }
                let url = url.replace("/postgres?", "/factory?");
                return Ok((url, Arc::new(server)));
            }
            if Instant::now() >= deadline {
                return Err(log_error("Local PostgreSQL did not become ready", &server.log));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[cfg(windows)]
fn postgres_windows_directory(path: &Path) -> Result<PathBuf> {
    let text = path.to_str().ok_or_else(|| fail("PostgreSQL requires a Unicode directory path"))?;
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        Ok(PathBuf::from(format!(r"\\{unc}")))
    } else if let Some(drive) = text.strip_prefix(r"\\?\") {
        Ok(PathBuf::from(drive))
    } else {
        Ok(path.to_path_buf())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if stop(&self.install, &self.data, &self.control_log).is_err() {
            // PostgreSQL resolves the PID from this exact owned cluster.
            // Never signal a guessed PID or another Factory's database.
            let _ = stop_mode(&self.install, &self.data, &self.control_log, "immediate");
        }
    }
}

fn private_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(io)?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn install(root: &Path) -> Result<PathBuf> {
    let destination = root.join(format!("{STEM}-{}", &HASH[..12]));
    if !destination.exists() {
        let stage = tempfile::tempdir_in(root).map_err(io)?;
        let gzip = flate2::read::GzDecoder::new(ARCHIVE);
        tar::Archive::new(gzip).unpack(stage.path()).map_err(io)?;
        let extracted = stage.path().join(STEM);
        for binary in ["postgres", "initdb", "pg_ctl"] {
            if !executable(&extracted, binary).is_file() {
                return Err(fail(format!(
                    "Embedded PostgreSQL archive is missing {binary}"
                )));
            }
        }
        fs::rename(extracted, &destination).map_err(io)?;
    }
    Ok(destination)
}

fn executable(install: &Path, binary: &str) -> PathBuf {
    install
        .join("bin")
        .join(format!("{binary}{}", std::env::consts::EXE_SUFFIX))
}

fn command(install: &Path, binary: &str) -> Result<Command> {
    let mut command = Command::new(executable(install, binary));
    for key in [
        "PGDATA",
        "PGHOST",
        "PGPORT",
        "PGSERVICE",
        "PGSERVICEFILE",
        "PGPASSFILE",
        "PGPASSWORD",
    ] {
        command.env_remove(key);
    }
    let mut paths = vec![install.join("bin")];
    if let Some(path) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&path));
    }
    command.env("PATH", std::env::join_paths(paths).map_err(fail)?);
    #[cfg(target_os = "linux")]
    {
        let mut paths = vec![install.join("lib")];
        if let Some(path) = std::env::var_os("LD_LIBRARY_PATH") {
            paths.extend(std::env::split_paths(&path));
        }
        command.env(
            "LD_LIBRARY_PATH",
            std::env::join_paths(paths).map_err(fail)?,
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command.stdin(Stdio::null());
    Ok(command)
}

fn redirect(command: &mut Command, log: &Path) -> Result<()> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(io)?;
    command.stdout(file.try_clone().map_err(io)?).stderr(file);
    Ok(())
}

fn log_error(message: impl std::fmt::Display, log: &Path) -> Error {
    // Test tempdirs disappear during unwinding. Include a bounded log tail in
    // the diagnostic before that happens, rather than a now-useless path.
    let tail = (|| -> std::io::Result<String> {
        let mut file = File::open(log)?;
        let length = file.metadata()?.len();
        file.seek(SeekFrom::Start(length.saturating_sub(8192)))?;
        let mut bytes = Vec::new();
        file.take(8192).read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })().unwrap_or_else(|error| format!("Cannot read PostgreSQL log: {error}"));
    fail(format!("{message}; see {}\nPostgreSQL log (last 8192 bytes):\n{tail}", log.display()))
}

fn run_status(
    command: &mut Command,
    log: &Path,
    timeout: Duration,
) -> Result<std::process::ExitStatus> {
    redirect(command, log)?;
    let mut child = command.spawn().map_err(io)?;
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().map_err(io)? {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(log_error("PostgreSQL command timed out", log));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn run(command: &mut Command, log: &Path, timeout: Duration) -> Result<()> {
    let status = run_status(command, log, timeout)?;
    if !status.success() {
        return Err(log_error(format!("PostgreSQL command failed ({status})"), log));
    }
    Ok(())
}

fn stop(install: &Path, data: &Path, log: &Path) -> Result<()> {
    stop_mode(install, data, log, "fast")
}

fn stop_mode(install: &Path, data: &Path, log: &Path, mode: &str) -> Result<()> {
    let mut command = command(install, "pg_ctl")?;
    command
        .arg("stop")
        .arg("-D")
        .arg(data)
        .arg("-m")
        .arg(mode)
        .arg("-w")
        .arg("-t")
        .arg("30");
    run(&mut command, log, Duration::from_secs(35))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn stateless_postgres_tools_receive_drive_or_unc_paths_without_verbatim_prefix() {
        for (input, expected) in [
            (r"\\?\C:\Users\runneradmin\AppData\Local\Temp\factory.postgres", r"C:\Users\runneradmin\AppData\Local\Temp\factory.postgres"),
            (r"\\?\UNC\server\share\Projekt Grüße\factory.postgres", r"\\server\share\Projekt Grüße\factory.postgres"),
            (r"C:\Project with spaces\factory.postgres", r"C:\Project with spaces\factory.postgres"),
        ] {
            assert_eq!(postgres_windows_directory(Path::new(input)).unwrap(), Path::new(expected));
        }
    }

    #[test]
    fn stateless_configured_errors_never_initialize_a_local_cluster() {
        let directory = tempfile::tempdir().unwrap();
        let prefix = directory.path().join("factory");
        for value in ["", "  ", "not a connection string"] {
            assert!(Connection::configured(&prefix, Ok(value.into())).is_err());
            assert!(!directory.path().join("factory.postgres").exists());
        }
    }

    #[test]
    fn bundled_cluster_keeps_data_and_rejects_a_second_owner() {
        let directory = tempfile::Builder::new().prefix("yf postgres with spaces-").tempdir().unwrap();
        let prefix = directory.path().join("factory");
        let (url, server) = Server::start(&prefix).unwrap();
        assert!(Server::start(&prefix).is_err());
        let connection = Connection::connect(url).unwrap();
        connection
            .execute_batch("CREATE TABLE retained(value BIGINT); INSERT INTO retained VALUES(42)")
            .unwrap();
        drop(connection);
        drop(server);
        let (url, server) = Server::start(&prefix).unwrap();
        let connection = Connection::connect(url).unwrap();
        let value: i64 = connection
            .query_row("SELECT value FROM retained", [], |row| row.get(0))
            .unwrap();
        assert_eq!(value, 42);
        drop(connection);
        drop(server);
    }

    #[test]
    fn startup_failure_reports_postgres_log_and_releases_ownership() {
        let directory = tempfile::tempdir().unwrap();
        let prefix = directory.path().join("factory");
        let (_, server) = Server::start(&prefix).unwrap();
        let config = server.data.join("postgresql.conf");
        drop(server);
        let original = fs::read(&config).unwrap();
        let mut file = OpenOptions::new().append(true).open(&config).unwrap();
        writeln!(file, "\nyoloforge_invalid_setting = on").unwrap();
        drop(file);
        let error = match Server::start(&prefix) {
            Ok(_) => panic!("invalid configuration must prevent startup"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("yoloforge_invalid_setting"), "{error}");
        assert!(error.contains("PostgreSQL log"), "{error}");
        fs::write(config, original).unwrap();
        // A failed launch must not leak the owner lock or a server process.
        let (_, server) = Server::start(&prefix).unwrap();
        drop(server);
    }

    #[test]
    fn stateless_log_diagnostics_are_bounded_and_survive_deleted_tempdirs() {
        let directory = tempfile::tempdir().unwrap();
        let log = directory.path().join("postgres.log");
        fs::write(&log, format!("{}fatal startup detail", "x".repeat(20000))).unwrap();
        let error = log_error("startup failed", &log).to_string();
        drop(directory);
        assert!(error.ends_with("fatal startup detail"));
        assert!(error.len() < 9000);
    }
}
