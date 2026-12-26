use super::*;
use std::sync::{atomic::{AtomicUsize,Ordering},mpsc,Barrier};

struct FakeManager {
    connects:Arc<AtomicUsize>,
    unavailable:bool,
}

impl r2d2::ManageConnection for FakeManager {
    type Connection=usize;
    type Error=Error;
    fn connect(&self)->Result<usize> {
        if self.unavailable {return Err(Error::Configuration("Database unavailable".into()));}
        Ok(self.connects.fetch_add(1,Ordering::SeqCst))
    }
    fn is_valid(&self,_:&mut usize)->Result<()> {Ok(())}
    fn has_broken(&self,_:&mut usize)->bool {false}
}

#[test]
fn stateless_projection_workers_wait_for_the_single_reserved_connection_without_retrying_work() {
    let connects=Arc::new(AtomicUsize::new(0));
    let pool=pool_builder().max_size(1).min_idle(Some(0))
        .connection_timeout(Duration::from_secs(2))
        .build(FakeManager {connects:connects.clone(),unavailable:false}).unwrap();
    let held=acquire_projection(&pool).unwrap();
    let identity=*held;
    let started=Arc::new(Barrier::new(4));
    let active=Arc::new(AtomicUsize::new(0));
    let (send,receive)=mpsc::channel();
    let mut workers=vec![];
    for _ in 0..3 {
        let (pool,started,active,send)=(pool.clone(),started.clone(),active.clone(),send.clone());
        workers.push(std::thread::spawn(move || {
            started.wait();
            let connection=acquire_projection(&pool).unwrap();
            assert_eq!(active.fetch_add(1,Ordering::SeqCst),0);
            assert_eq!(*connection,identity);
            std::thread::yield_now();
            assert_eq!(active.fetch_sub(1,Ordering::SeqCst),1);
            drop(connection);
            send.send(()).unwrap();
        }));
    }
    started.wait();
    assert!(matches!(receive.recv_timeout(Duration::from_millis(20)),Err(mpsc::RecvTimeoutError::Timeout)),
        "Occupied projection capacity must wait, not fail the job or open another connection");
    // Independent request capacity remains available while projectors wait.
    let requests=pool_builder().max_size(1).min_idle(Some(0))
        .connection_timeout(Duration::from_secs(2))
        .build(FakeManager {connects:Arc::new(AtomicUsize::new(0)),unavailable:false}).unwrap();
    drop(requests.get().unwrap());
    drop(held);
    for _ in 0..3 {receive.recv_timeout(Duration::from_secs(2)).unwrap();}
    for worker in workers {worker.join().unwrap();}
    assert_eq!(connects.load(Ordering::SeqCst),1,"Existing capacity is shared, not increased");
}

#[test]
fn stateless_projection_connection_failure_remains_a_concrete_database_error() {
    let pool=pool_builder().max_size(1).min_idle(Some(0))
        .connection_timeout(Duration::from_millis(30))
        .build_unchecked(FakeManager {connects:Arc::new(AtomicUsize::new(0)),unavailable:true});
    let error=match acquire_projection(&pool) {
        Ok(_)=>panic!("An unavailable database must not produce a lease"),
        Err(error)=>error,
    };
    assert!(matches!(&error,Error::Configuration(message) if message.contains("projection connection acquisition failed")));
}

#[test]
fn stateless_projection_consumers_share_reserved_capacity_without_contention_reschedules() {
    for source in [
        include_str!("../../../../src/store/statistics.rs"),
        include_str!("../../../../src/store/direct_decisions.rs"),
        include_str!("../../../../src/store/usage_totals.rs"),
        include_str!("../../../../src/store/input_purges.rs"),
    ] {
        assert!(source.contains("self.0.projection()?"));
        assert!(!source.contains("try_projection()"));
    }
    let decisions=include_str!("../../../../src/store/direct_decisions.rs");
    assert!(decisions.find("drop(db)").unwrap()<decisions.find("self.0.background_write()").unwrap(),
        "Waiting for a workflow writer must not reserve projection capacity");
    let tokens=include_str!("../../../../src/store/usage_totals.rs");
    assert!(tokens.find("drop(db)").unwrap()<tokens.find(".replace(changed_ids,fresh").unwrap(),
        "CPU-only aggregation releases the connection before computing");
    assert!(tokens.contains("command_id=$1 AND revision=$2"));
    assert!(decisions.contains("command_id=$1 AND revision=$2"));
}

#[test]
fn stateless_background_writes_use_the_existing_lock_and_reserved_connection_not_error_requeues() {
    let source=include_str!("../../../../src/database/pool.rs");
    let background=source.split("pub(crate) fn background_write(").nth(1).unwrap()
        .split("/// Background maintenance").next().unwrap();
    assert!(background.contains("Self::writer(acquire_projection(&self.projections)?)"));
    assert!(!background.contains(".general"));
    let writer=source.split("fn writer(").nth(1).unwrap().split("/// Background mutations").next().unwrap();
    assert!(writer.contains("SELECT pg_advisory_lock("));
    assert!(writer.contains("writer: true"));
    assert!(source.contains("SELECT pg_advisory_unlock("));
    for source in [
        include_str!("../../../../src/store/direct_decisions.rs"),
        include_str!("../../../../src/store/statistics.rs"),
        include_str!("../../../../src/store/input_purges.rs"),
        include_str!("../../../../src/store/scheduler/tick.rs"),
        include_str!("../../../../src/store/desktop_observations.rs"),
    ] {
        assert!(source.contains("self.0.background_write()?"));
        assert!(!source.contains("self.0.try_write()"));
    }
}
