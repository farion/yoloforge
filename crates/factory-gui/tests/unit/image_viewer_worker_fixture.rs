impl Worker {
    pub(super) fn idle_fixture() -> Self {
        let (requests, _) = mpsc::sync_channel(1);
        let (_, replies) = mpsc::sync_channel(1);
        Self {
            requests,
            replies,
            cancelled: CancelToken::new(),
        }
    }
}

#[test]
fn image_viewer_png_strips_keep_row_order_and_stop_on_close() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("screenshot.png");
    let original = image::RgbImage::from_fn(11, 9, |x, y| image::Rgb([x as u8, y as u8, 77]));
    original.save(&path).unwrap();
    let stop = CancelToken::new();
    let strips = png_strips::PngStrips::open(&path, &stop).unwrap().unwrap();
    let first = strips.render_strip(0, 3).unwrap();
    assert_eq!(&first.data()[..4], &[0, 0, 77, 255]);
    let second = strips.render_strip(3, 5).unwrap();
    assert_eq!(&second.data()[second.data().len() - 4..], &[10, 7, 77, 255]);
    stop.cancel();
    assert!(matches!(
        strips.render_strip(8, 1),
        Err(libviprs::EngineError::Cancelled)
    ));
}
