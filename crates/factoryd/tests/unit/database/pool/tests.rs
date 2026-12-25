use super::*;

#[test]
fn stateless_pool_reuses_healthy_connections_without_a_database_health_query_and_replaces_broken_ones() {
    use std::sync::atomic::{AtomicUsize,Ordering};
    struct Counts {connected:AtomicUsize,validated:AtomicUsize,checked:AtomicUsize}
    struct FakeManager(Arc<Counts>);
    struct FakeConnection {id:usize,closed:bool}
    impl r2d2::ManageConnection for FakeManager {
        type Connection=FakeConnection;
        type Error=Error;
        fn connect(&self)->Result<FakeConnection> {
            Ok(FakeConnection {id:self.0.connected.fetch_add(1,Ordering::SeqCst),closed:false})
        }
        fn is_valid(&self,_:&mut FakeConnection)->Result<()> {
            self.0.validated.fetch_add(1,Ordering::SeqCst);
            Ok(())
        }
        fn has_broken(&self,connection:&mut FakeConnection)->bool {
            self.0.checked.fetch_add(1,Ordering::SeqCst);
            connection.closed
        }
    }
    let counts=Arc::new(Counts {connected:AtomicUsize::new(0),validated:AtomicUsize::new(0),checked:AtomicUsize::new(0)});
    let pool=pool_builder().max_size(1).min_idle(Some(0)).connection_timeout(Duration::from_secs(2))
        .build(FakeManager(counts.clone())).unwrap();
    let first=pool.get().unwrap().id;
    for _ in 0..100 {assert_eq!(pool.get().unwrap().id,first);}
    assert_eq!(counts.validated.load(Ordering::SeqCst),0);
    assert!(counts.checked.load(Ordering::SeqCst)>=100,"Broken-connection checks must remain active");
    pool.get().unwrap().closed=true;
    assert_ne!(pool.get().unwrap().id,first,"A closed connection must never be reused");
    assert_eq!(counts.validated.load(Ordering::SeqCst),0);
}

fn pool() -> Arc<Pool> {
    let connection = Connection::open_test(":memory:").unwrap();
    connection
        .execute_batch(
            "CREATE TABLE projects(id text PRIMARY KEY,rowid bigint,revision bigint,key text,name text,
                repository text,base_branch text,created_ms bigint,deleted boolean,paused boolean,
                max_sessions smallint,mapping_kind text,mapping_runner text);
         CREATE TABLE probe(id INTEGER PRIMARY KEY,value INTEGER NOT NULL);
         INSERT INTO probe VALUES(1,10);",
        )
        .unwrap();
    Arc::new(Pool::new(connection).unwrap())
}

#[test]
fn writer_locks_are_shared_by_durable_schema_not_by_runtime_or_database() {
    let first=pool();
    let connection={
        let reader=first.read().unwrap();
        let durable:String=reader.query_row(
            "SELECT (current_schemas(false))[array_length(current_schemas(false),1)]",
            [],|r|r.get(0)).unwrap();
        let connection=Connection::connect(reader.url.clone()).unwrap();
        connection.execute_batch(&format!("SET search_path TO \"{}\"",durable.replace('"',"\"\""))).unwrap();
        connection
    };
    let reopened=Pool::new(connection).unwrap();
    let independent=pool();
    let held=first.get().unwrap();
    assert!(reopened.try_write().unwrap().is_none(),"Same durable data must serialize across instances");
    let other=independent.try_write().unwrap().expect("Unrelated schemas must not block each other");
    drop(other);
    drop(held);
    assert!(reopened.try_write().unwrap().is_some(),"Returning a lease must release its scoped lock");
}

#[test]
fn background_writer_yields_instead_of_waiting_for_a_foreground_writer() {
    let pool = pool();
    let foreground = pool.get().unwrap();
    let started = std::time::Instant::now();
    assert!(pool.try_write().unwrap().is_none());
    assert!(started.elapsed() < Duration::from_secs(1));
    drop(foreground);
    let maintenance = pool.try_write().unwrap().expect("Returned writer is reusable");
    drop(maintenance);
    // A successful maintenance lease must release its session advisory lock.
    let reader = pool.read().unwrap();
    let unlocked: bool = reader.query_row("SELECT pg_try_advisory_lock(hashtextextended((current_schemas(false))[array_length(current_schemas(false),1)],74320001))",
        [], |r| r.get(0)).unwrap();
    assert!(unlocked);
    reader.execute_batch("SELECT pg_advisory_unlock(hashtextextended((current_schemas(false))[array_length(current_schemas(false),1)],74320001))").unwrap();
}

#[test]
fn reader_finishes_while_writer_has_uncommitted_changes() {
    let pool = pool();
    let mut writer = pool.get().unwrap();
    let tx = writer.transaction().unwrap();
    tx.execute("UPDATE probe SET value=20 WHERE id=1", [])
        .unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    let readers = pool.clone();
    let thread = std::thread::spawn(move || {
        let reader = readers.read().unwrap();
        let value: i64 = reader
            .query_row("SELECT value FROM probe WHERE id=1", [], |r| r.get(0))
            .unwrap();
        send.send(value).unwrap();
    });
    assert_eq!(receive.recv_timeout(Duration::from_secs(5)).unwrap(), 10);
    tx.commit().unwrap();
    drop(writer);
    thread.join().unwrap();
}

#[test]
fn snapshot_is_consistent_and_returned_lease_has_no_stale_transaction() {
    let pool = pool();
    let read = |db: &Connection| {
        db.query_row("SELECT value FROM probe WHERE id=1", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    let reader = pool.read().unwrap();
    assert_eq!(read(&reader), 10);
    {
        let writer = pool.get().unwrap();
        writer
            .execute("UPDATE probe SET value=20 WHERE id=1", [])
            .unwrap();
    }
    assert_eq!(read(&reader), 10);
    drop(reader);
    let next = pool.read().unwrap();
    assert_eq!(read(&next), 20);
    assert!(next
        .execute("UPDATE probe SET value=30 WHERE id=1", [])
        .is_err());
    drop(next);
    assert_eq!(read(&pool.read().unwrap()), 20);
}

#[test]
fn live_state_is_shared_across_connections_and_isolated_between_instances() {
    let pool = pool();
    let writer = pool.get().unwrap();
    let url = writer.url.clone();
    writer
        .execute(
            "INSERT INTO automatic_runner_contacts(runner_id,seen_ms) VALUES('runner',1)",
            [],
        )
        .unwrap();
    let writer_pid: i64 = writer
        .query_row("SELECT pg_backend_pid()", [], |r| r.get(0))
        .unwrap();
    let reader = pool.read().unwrap();
    let reader_pid: i64 = reader
        .query_row("SELECT pg_backend_pid()", [], |r| r.get(0))
        .unwrap();
    assert_ne!(writer_pid, reader_pid);
    let count: i64 = reader
        .query_row("SELECT count(*) FROM automatic_runner_contacts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 1);
    let durable: String = reader
        .query_row(
            "SELECT table_schema FROM information_schema.tables
         WHERE table_name='probe' AND table_schema=ANY(current_schemas(false))",
            [],
            |r| r.get(0),
        )
        .unwrap();
    drop(reader);
    drop(writer);
    let connection = Connection::connect(url).unwrap();
    connection
        .execute_batch(&format!(
            "SET search_path TO \"{}\"",
            durable.replace('"', "\"\"")
        ))
        .unwrap();
    let other = Pool::new(connection).unwrap();
    let reader = other.read().unwrap();
    let count: i64 = reader
        .query_row("SELECT count(*) FROM automatic_runner_contacts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
    let value: i64 = reader
        .query_row("SELECT value FROM probe WHERE id=1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(value, 10);
}
