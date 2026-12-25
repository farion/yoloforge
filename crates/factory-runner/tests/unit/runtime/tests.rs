use super::*;

async fn large_future() -> Result<()> {
    let mut state = [0u8; 512 * 1024];
    std::hint::black_box(&mut state);
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    tokio::task::block_in_place(|| {
        assert_eq!(std::hint::black_box(&state).len(), 512 * 1024);
    });
    Ok(())
}

#[test]
fn large_futures_run_from_a_small_caller_stack() {
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            run(|| async {
                assert_eq!(std::thread::current().name(), Some("factory-runner"));
                large_future().await?;
                // Worker threads need the same stack budget as the entry thread.
                tokio::spawn(large_future()).await??;
                Ok(())
            })
        })
        .unwrap()
        .join()
        .unwrap()
        .unwrap();
}
