use super::*;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

#[tokio::test]
async fn mcp_registration_survives_dispatch_pass_and_stops_with_runner_cycle() {
    let task = scope(async {
        let (resume, wait) = oneshot::channel();
        let (started, ready) = oneshot::channel();
        let task = spawn_blocking(move || {
            spawn_in_scope(async move {
                wait.await.unwrap();
                started.send(()).unwrap();
                std::future::pending::<()>().await;
            })
        })
        .await
        .unwrap();
        resume.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(2), ready)
            .await
            .unwrap()
            .unwrap();
        Ok(task)
    })
    .await
    .unwrap();
    assert!(task.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn completion_wakes_only_after_the_join_result_is_available_and_survives_late_subscription() {
    let early = Arc::new(Notify::new());
    let task = spawn(async { 17 });
    task.notify_when_finished(&early);
    tokio::time::timeout(Duration::from_secs(1), early.notified())
        .await
        .unwrap();
    assert!(task.is_finished());
    let late = Arc::new(Notify::new());
    task.notify_when_finished(&late);
    tokio::time::timeout(Duration::from_millis(50), late.notified())
        .await
        .unwrap();
    assert_eq!(task.await.unwrap(), 17);
}

struct Active(Arc<AtomicUsize>);
impl Drop for Active {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[test]
fn shutdown_joins_blocking_timer_work_before_runtime_drop_on_every_exit() {
    for exit in [
        "dispatch error",
        "registration change",
        "GUI end",
        "SIGTERM",
        "Ctrl+C",
    ] {
        let active = Arc::new(AtomicUsize::new(0));
        let counter = active.clone();
        crate::runtime::run(move || async move {
            let (entered, started) = oneshot::channel();
            let (release, released) = oneshot::channel();
            let (cancelled, stopping) = oneshot::channel();
            let mut shutdown = Box::pin(scope(async {
                // This nested cycle is dropped by the same select used by serve.
                tokio::select! {
                    result = scope(async {
                        let (_stop, stop) = oneshot::channel::<()>();
                        spawn_blocking(move || {
                            tokio::runtime::Handle::current().block_on(async move {
                                counter.fetch_add(1, Ordering::SeqCst);
                                let _active = Active(counter);
                                let timer = tokio::time::sleep(Duration::from_secs(3600));
                                tokio::pin!(timer);
                                std::future::poll_fn(|cx| {
                                    assert!(timer.as_mut().poll(cx).is_pending());
                                    Poll::Ready(())
                                }).await;
                                entered.send(()).unwrap();
                                let _ = stop.await;
                                cancelled.send(()).unwrap();
                                released.await.unwrap();
                                // Query a timer after cancellation, before the runtime exits.
                                timer.as_mut().reset(tokio::time::Instant::now());
                                timer.await;
                            });
                        });
                        std::future::pending::<Result<()>>().await
                    }) => result,
                    _ = started => {
                        if exit == "dispatch error" { anyhow::bail!("dispatch error"); }
                        Ok(())
                    }
                }
            }));
            // Drain must wait for the blocking job even after run/cycle was dropped.
            tokio::select! {
                result = &mut shutdown => panic!("shutdown finished before blocking work: {result:?}"),
                _ = stopping => (),
            }
            assert_eq!(active_count(&active), 1);
            release.send(()).unwrap();
            let result = shutdown.await;
            assert_eq!(result.is_err(), exit == "dispatch error");
            assert_eq!(active_count(&active), 0);
            Ok(())
        }).unwrap();
    }
}

fn active_count(active: &Arc<AtomicUsize>) -> usize {
    active.load(Ordering::SeqCst)
}

#[tokio::test]
async fn repeated_cycles_join_all_descendants_and_release_timer_futures() {
    let active = Arc::new(AtomicUsize::new(0));
    scope(async {
        for _ in 0..32 {
            let worker_active = active.clone();
            let (entered, started) = oneshot::channel();
            scope(async {
                spawn(async move {
                    spawn(async move {
                        worker_active.fetch_add(1, Ordering::SeqCst);
                        let _active = Active(worker_active);
                        let timer = tokio::time::sleep(Duration::from_secs(3600));
                        tokio::pin!(timer);
                        std::future::poll_fn(|cx| {
                            assert!(timer.as_mut().poll(cx).is_pending());
                            Poll::Ready(())
                        })
                        .await;
                        entered.send(()).unwrap();
                        timer.await;
                    });
                    std::future::pending::<()>().await;
                });
                started.await.unwrap();
                Ok(())
            })
            .await?;
            assert_eq!(active_count(&active), 0);
            let group = CURRENT.with(Arc::clone);
            let state = group.state.lock().unwrap();
            assert!(state.tasks.is_empty() && state.children.is_empty());
        }
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn repeated_maintenance_and_interrupt_cycles_leave_no_blocking_jobs() {
    let active = Arc::new(AtomicUsize::new(0));
    for _ in 0..32 {
        scope(async {
            let mut stops = Vec::new();
            for _ in ["maintenance", "interrupts"] {
                let active = active.clone();
                let (stop, cancelled) = oneshot::channel::<()>();
                let (entered, started) = oneshot::channel();
                stops.push(stop);
                crate::spawn_maintenance(move || {
                    tokio::runtime::Handle::current().block_on(async {
                        active.fetch_add(1, Ordering::SeqCst);
                        let _active = Active(active);
                        let timer = tokio::time::sleep(Duration::from_secs(3600));
                        tokio::pin!(timer);
                        std::future::poll_fn(|cx| {
                            assert!(timer.as_mut().poll(cx).is_pending());
                            Poll::Ready(())
                        })
                        .await;
                        entered.send(()).unwrap();
                        tokio::select! { _ = cancelled => (), _ = timer => () }
                    });
                });
                started.await.unwrap();
            }
            assert_eq!(active_count(&active), 2);
            drop(stops);
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(active_count(&active), 0);
    }
}

#[tokio::test]
async fn joining_a_replaced_task_also_joins_its_descendants() {
    let active = Arc::new(AtomicUsize::new(0));
    let worker_active = active.clone();
    scope(async {
        let (entered, started) = oneshot::channel();
        let task = spawn(async {
            spawn(async move {
                worker_active.fetch_add(1, Ordering::SeqCst);
                let _active = Active(worker_active);
                entered.send(()).unwrap();
                tokio::time::sleep(Duration::from_secs(3600)).await;
            });
            std::future::pending::<()>().await;
        });
        started.await.unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert_eq!(active_count(&active), 0);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn descendant_panic_interrupts_a_still_running_parent_and_drains_it() {
    let active = Arc::new(AtomicUsize::new(0));
    let worker_active = active.clone();
    let error = scope(async {
        spawn(async move {
            worker_active.fetch_add(1, Ordering::SeqCst);
            let _active = Active(worker_active);
            spawn(async {
                panic!("descendant failure");
            });
            std::future::pending::<()>().await;
        });
        std::future::pending::<Result<()>>().await
    })
    .await
    .unwrap_err();
    assert!(format!("{error:#}").contains("descendant failure"));
    assert_eq!(active_count(&active), 0);
}

#[tokio::test]
async fn detached_panics_fail_the_scope_instead_of_being_lost() {
    for blocking in [false, true] {
        let error = scope(async {
            if blocking {
                drop(spawn_blocking(|| panic!("blocking failure")));
            } else {
                drop(spawn(async {
                    panic!("async failure");
                }));
            }
            std::future::pending::<Result<()>>().await
        })
        .await
        .unwrap_err();
        assert!(format!("{error:#}").contains("failure"));
    }
}
