use super::*;
use futures_util::stream;

#[test]
fn stateless_native_row_stream_propagates_errors_once_and_stops() {
    let mut rows = RowStream {
        rows: Box::pin(stream::iter([Ok(1), Ok(2), Err(Error::Conversion), Ok(3)])),
        finished: false,
        timed: true,
    };
    assert_eq!(rows.next().unwrap(), Some(1));
    assert_eq!(rows.next().unwrap(), Some(2));
    assert!(matches!(rows.next(), Err(Error::Conversion)));
    assert_eq!(rows.next().unwrap(), None);
    let mut empty = RowStream::<usize> {
        rows: Box::pin(stream::empty()),
        finished: false,
        timed: true,
    };
    assert_eq!(empty.next().unwrap(), None);
}

#[test]
fn stateless_native_row_stream_drop_drops_the_underlying_stream_without_a_worker() {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct StreamDrop(std::sync::Arc<AtomicBool>);
    impl Drop for StreamDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let dropped = std::sync::Arc::new(AtomicBool::new(false));
    let guard = StreamDrop(dropped.clone());
    let native = stream::once(async move {
        let _guard = guard;
        std::future::pending::<Result<usize>>().await
    });
    let rows = RowStream {
        rows: Box::pin(native),
        finished: false,
        timed: true,
    };
    drop(rows);
    assert!(dropped.load(Ordering::SeqCst));
}
