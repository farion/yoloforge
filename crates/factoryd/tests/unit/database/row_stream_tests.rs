use super::*;
#[test]
fn stateless_row_stream_bounds_raw_results_and_propagates_completion_errors() {
    let (send,mut rows)=row_channel::<usize>();
    for value in 0..8 {send.try_send(Ok(Some(value))).unwrap();}
    assert!(matches!(send.try_send(Ok(Some(8))),Err(mpsc::TrySendError::Full(_))));
    for value in 0..8 {assert_eq!(rows.next().unwrap(),Some(value));}
    send.send(Err(Error::Conversion)).unwrap();
    assert!(matches!(rows.next(),Err(Error::Conversion)));
    assert_eq!(rows.next().unwrap(),None);
    drop(rows);
    assert!(matches!(send.try_send(Ok(None)),Err(mpsc::TrySendError::Disconnected(_))));
}

#[test]
fn stateless_row_stream_requires_the_workers_final_commit_result() {
    let (send,mut rows)=row_channel::<usize>();
    send.send(Ok(None)).unwrap();
    assert_eq!(rows.next().unwrap(),None);
    assert_eq!(rows.next().unwrap(),None);
    let (send,mut rows)=row_channel::<usize>();
    drop(send);
    assert!(matches!(rows.next(),Err(Error::Closed)));
}
