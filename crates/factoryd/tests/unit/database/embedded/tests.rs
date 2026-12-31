use super::*;

#[cfg(windows)]
#[test]
fn stateless_postgres_tools_receive_drive_or_unc_paths_without_verbatim_prefix() {
    for (input, expected) in [
        (
            r"\\?\C:\Users\runneradmin\AppData\Local\Temp\factory.postgres",
            r"C:\Users\runneradmin\AppData\Local\Temp\factory.postgres",
        ),
        (
            r"\\?\UNC\server\share\Projekt Grüße\factory.postgres",
            r"\\server\share\Projekt Grüße\factory.postgres",
        ),
        (
            r"C:\Project with spaces\factory.postgres",
            r"C:\Project with spaces\factory.postgres",
        ),
    ] {
        assert_eq!(
            postgres_windows_directory(Path::new(input)).unwrap(),
            Path::new(expected)
        );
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
    let directory = tempfile::Builder::new()
        .prefix("yf postgres with spaces-")
        .tempdir()
        .unwrap();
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
