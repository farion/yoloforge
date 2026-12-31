use super::*;
use std::future::ready;

fn page(
    sequences: std::ops::RangeInclusive<u64>,
    cursor: u64,
    before: Option<u64>,
) -> ArchiveWindow {
    ArchiveWindow {
        entries: sequences
            .map(|sequence| ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: sequence,
                message: serde_json::json!({"id": sequence.to_string()}),
            })
            .collect(),
        latest_sequence: cursor,
        next_after: cursor,
        next_before: before,
        positions: Default::default(),
        more_newer: false,
        status: None,
    }
}

#[tokio::test]
async fn session_archive_fetches_only_one_page_per_request() {
    let archive = read_session_archive(ArchiveRead::Latest, |after, before| {
        assert_eq!((after, before), (None, None));
        ready(Ok(page(65..=96, 96, Some(65))))
    })
    .await
    .unwrap();
    assert_eq!(archive.entries.len(), 32);
    assert_eq!(archive.next_before, Some(65));
    assert_eq!(archive.next_after, 96);

    let older = read_session_archive(ArchiveRead::Older(archive.next_before), |after, before| {
        assert_eq!((after, before), (None, Some(65)));
        ready(Ok(page(33..=64, 97, Some(33))))
    })
    .await
    .unwrap();
    assert_eq!(older.next_before, Some(33));

    let update = read_session_archive(ArchiveRead::Newer(archive.next_after), |after, before| {
        assert_eq!((after, before), (Some(96), None));
        ready(Ok(page(97..=98, 98, None)))
    })
    .await
    .unwrap();
    assert_eq!(update.entries.len(), 2);
}
