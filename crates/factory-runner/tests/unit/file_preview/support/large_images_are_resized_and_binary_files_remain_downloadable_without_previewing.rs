#[test]
fn large_images_are_resized_and_binary_files_remain_downloadable_without_previewing() {
    use base64::Engine;
    let work = tempfile::tempdir().unwrap();
    let image = image::RgbImage::from_fn(1600, 1400, |x, y| {
        image::Rgb([
            (x.wrapping_mul(37) + y) as u8,
            (y.wrapping_mul(43) + x) as u8,
            (x ^ y) as u8,
        ])
    });
    image.save(work.path().join("large.png")).unwrap();
    let png = std::fs::read(work.path().join("large.png")).unwrap();
    assert!(png.len() > CHUNK_SIZE);
    let Preview::Image { data, .. } = read(work.path(), "large.png") else {
        panic!("image preview");
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap();
    assert!(decoded.width() <= 1280 && decoded.height() <= 1280);

    let original = vec![0u8; LIMIT + 123];
    std::fs::write(work.path().join("model.glb"), &original).unwrap();
    assert!(
        matches!(read(work.path(), "model.glb"), Preview::File { name, bytes }
        if name == "model.glb" && bytes == original.len() as u64)
    );
    let download = |target: &str, expected: &[u8]| {
        let mut downloaded = Vec::new();
        let mut version = None;
        while downloaded.len() < expected.len() {
            let reply = read_request(
                work.path(),
                &Request {
                    target: target.into(),
                    offset: Some(downloaded.len() as u64),
                    version: version.clone(),
                },
            );
            let wire = serde_json::to_vec(&reply).unwrap();
            let Preview::Download {
                data,
                bytes,
                version: received,
            } = serde_json::from_slice(&wire).unwrap()
            else {
                panic!("download chunk");
            };
            assert_eq!(bytes, expected.len() as u64);
            let chunk = base64::engine::general_purpose::STANDARD
                .decode(data)
                .unwrap();
            assert!(!chunk.is_empty() && chunk.len() <= CHUNK_SIZE);
            downloaded.extend(chunk);
            version = Some(received);
        }
        assert!(downloaded == expected);
        (downloaded, version)
    };
    let (downloaded, _) = download("large.png", &png);
    assert!(image::load_from_memory(&downloaded).unwrap().to_rgb8() == image);
    let (_, version) = download("model.glb", &original);
    std::fs::write(work.path().join("model.glb"), b"changed").unwrap();
    assert!(matches!(
        read_request(
            work.path(),
            &Request {
                target: "model.glb".into(),
                offset: Some(0),
                version,
            }
        ),
        Preview::FileUnavailable
    ));
    assert!(matches!(
        read_request(
            work.path(),
            &Request {
                target: "../private".into(),
                offset: Some(0),
                version: None,
            }
        ),
        Preview::FileUnavailable
    ));
}
