#[test]
fn transparent_previews_keep_alpha_and_downloads_keep_the_original_encoding() {
    use base64::Engine;
    let work = tempfile::tempdir().unwrap();
    image::RgbaImage::from_pixel(32, 24, image::Rgba([255, 0, 0, 64]))
        .save(work.path().join("alpha.png"))
        .unwrap();
    let Preview::Image { mime, data, .. } = read(work.path(), "alpha.png") else {
        panic!("image preview");
    };
    assert_eq!(mime, "image/png");
    let decoded = image::load_from_memory(
        &base64::engine::general_purpose::STANDARD
            .decode(data)
            .unwrap(),
    )
    .unwrap()
    .to_rgba8();
    assert_eq!(decoded.get_pixel(0, 0).0[3], 64);
    let Preview::Download { data, .. } = read_request(
        work.path(),
        &Request {
            target: "alpha.png".into(),
            offset: Some(0),
            version: None,
        },
    ) else {
        panic!("original download");
    };
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .unwrap(),
        std::fs::read(work.path().join("alpha.png")).unwrap()
    );
}
