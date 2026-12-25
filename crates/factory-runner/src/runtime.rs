//! Keep the runner independent of the platform's default main/worker stack size.
use anyhow::{Context, Result};
use std::future::Future;

const STACK_BYTES: usize = 16 * 1024 * 1024;

pub(crate) fn run<F>(make_future: impl FnOnce() -> F + Send + 'static) -> Result<()>
where
    F: Future<Output = Result<()>>,
{
    // Construct the future here, too: boxing a large async state machine can
    // still require stack space for temporaries before it reaches the heap.
    let thread = std::thread::Builder::new()
        .name("factory-runner".into())
        .stack_size(STACK_BYTES)
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .thread_stack_size(STACK_BYTES)
                .enable_all()
                .build()
                .context("Cannot create runner async runtime")?;
            runtime.block_on(Box::pin(make_future()))
        })
        .context("Cannot create runner runtime thread")?;
    match thread.join() {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

#[cfg(test)]
#[path = "../tests/unit/runtime/tests.rs"]
mod tests;
