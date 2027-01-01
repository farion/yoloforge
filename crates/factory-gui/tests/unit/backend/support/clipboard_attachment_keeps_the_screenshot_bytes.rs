#[cfg(test)]
#[test]
fn clipboard_attachment_keeps_the_screenshot_bytes() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(2, 2))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let bytes = png.into_inner();
    let InputAttachment::Image(result) =
        clipboard_attachment(crate::tr!("Zwischenablage.png"), &bytes).unwrap()
    else {
        panic!("Expected an image attachment")
    };
    assert_eq!(
        result,
        PromptImage::from_bytes(crate::tr!("Zwischenablage.png").into(), &bytes).unwrap()
    );
    assert!(clipboard_attachment(crate::tr!("Zwischenablage.png"), &bytes[..8]).is_err());
}

#[cfg(test)]
#[test]
fn windows_clipboard_bmp_becomes_a_lossless_png_before_attachment_size_validation() {
    let mut pixels = image::RgbaImage::new(1920, 1080);
    pixels.put_pixel(1919, 1079, image::Rgba([9, 71, 203, 255]));
    let mut bmp = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels.clone())
        .write_to(&mut bmp, image::ImageFormat::Bmp)
        .unwrap();
    assert!(bmp.get_ref().len() > 4 * 1024 * 1024);
    let InputAttachment::Image(result) =
        clipboard_attachment("Windows.bmp", bmp.get_ref()).unwrap()
    else {
        panic!("Expected an image attachment")
    };
    assert_eq!(result.name, "Windows.png");
    assert_eq!(result.mime, "image/png");
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD
        .decode(result.data)
        .unwrap();
    assert!(encoded.len() < factory_core::IMAGE_BYTES);
    let decoded = image::load_from_memory(&encoded).unwrap().to_rgba8();
    assert_eq!(pixels, decoded);
    assert!(clipboard_attachment("Windows.bmp", &bmp.get_ref()[..8]).is_err());
}

#[test]
fn desktop_large_screenshots_stay_images_without_reencoding_or_file_fallback() {
    use base64::Engine;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(2, 2))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let mut bytes = png.into_inner();
    bytes.resize(4 * 1024 * 1024 + 1, 37);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("screenshot.png");
    std::fs::write(&path, &bytes).unwrap();
    for attachment in [
        clipboard_attachment("screenshot.png", &bytes).unwrap(),
        load_attachment(&path).unwrap(),
    ] {
        let InputAttachment::Image(image) = attachment else {
            panic!("Screenshot must remain an image");
        };
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(image.data)
                .unwrap(),
            bytes
        );
    }
    bytes.resize(32 * 1024 * 1024 + 1, 37);
    std::fs::write(&path, &bytes).unwrap();
    let error = load_attachment(&path)
        .err()
        .expect("Oversized images must not become file attachments");
    assert!(error.contains("33554433 Bytes"), "{error}");
    assert!(error.contains("33554432 Bytes (32 MiB)"), "{error}");
}
