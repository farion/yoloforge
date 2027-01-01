fn clipboard_variants(name: &str, bytes: &[u8]) -> (PromptImage, PromptImage) {
    let InputAttachment::ClipboardImage { jpeg, original } =
        clipboard_attachment(name, bytes).unwrap()
    else {
        panic!("Expected both clipboard variants")
    };
    (jpeg, original)
}

fn image_bytes(image: &PromptImage) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(&image.data)
        .unwrap()
}

fn screenshot_png() -> Vec<u8> {
    // Recreate what an image clipboard supplies: lossless pixels from the
    // checked-in application screenshot, not its existing JPEG file encoding.
    let screenshot =
        image::load_from_memory(include_bytes!("../../../../../../screenshot2.jpg")).unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    screenshot
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    png.into_inner()
}

#[test]
fn clipboard_attachment_keeps_the_screenshot_bytes() {
    let bytes = screenshot_png();
    let (jpeg, original) = clipboard_variants("Zwischenablage.png", &bytes);
    assert_eq!(image_bytes(&original), bytes);
    assert_eq!(original.name, "Zwischenablage.png");
    assert_eq!(original.mime, "image/png");
    assert_eq!(jpeg.name, "Zwischenablage.jpg");
    assert_eq!(jpeg.mime, "image/jpeg");
    let compressed = image_bytes(&jpeg);
    let source = image::load_from_memory(&bytes).unwrap().to_rgb8();
    let decoded = image::load_from_memory(&compressed).unwrap().to_rgb8();
    assert_eq!(decoded.dimensions(), source.dimensions());
    assert!(
        compressed.len() * 2 < bytes.len(),
        "{} vs {}",
        compressed.len(),
        bytes.len()
    );
    // Independent image fidelity gate: small average error and preserved
    // high-contrast edges (the screenshot includes small text and colored pills).
    let average_error = source
        .as_raw()
        .iter()
        .zip(decoded.as_raw())
        .map(|(a, b)| f64::from(a.abs_diff(*b)))
        .sum::<f64>()
        / source.as_raw().len() as f64;
    assert!(
        average_error < 8.0,
        "Average channel error: {average_error}"
    );
    let brightness = |pixel: &image::Rgb<u8>| {
        pixel
            .0
            .iter()
            .map(|channel| u16::from(*channel))
            .sum::<u16>()
            / 3
    };
    let mut text_edges = 0;
    let mut preserved_edges = 0;
    for y in 0..source.height() {
        for x in 1..source.width() {
            if brightness(source.get_pixel(x, y)) >= 160
                && brightness(source.get_pixel(x - 1, y)) <= 70
            {
                text_edges += 1;
                if brightness(decoded.get_pixel(x, y))
                    .saturating_sub(brightness(decoded.get_pixel(x - 1, y)))
                    >= 60
                {
                    preserved_edges += 1;
                }
            }
        }
    }
    assert!(
        text_edges > 1000,
        "Fixture must contain detailed high-contrast text"
    );
    assert!(preserved_edges * 100 >= text_edges * 99);
    eprintln!(
        "Screenshot {}x{}: PNG {} bytes, JPEG {} bytes, average channel error {average_error:.3}",
        source.width(),
        source.height(),
        bytes.len(),
        compressed.len()
    );
    if let Some(directory) = std::env::var_os("YOLOFORGE_CLIPBOARD_TEST_IMAGES") {
        let directory = std::path::Path::new(&directory);
        std::fs::write(directory.join("original.png"), &bytes).unwrap();
        std::fs::write(directory.join("compressed.jpg"), &compressed).unwrap();
    }
    assert!(clipboard_attachment("broken.png", &bytes[..8]).is_err());
}

#[test]
fn clipboard_supported_encodings_keep_original_bytes_and_send_jpeg_by_default() {
    let pixels = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        24,
        16,
        image::Rgb([39, 114, 203]),
    ));
    for (format, extension, mime) in [
        (image::ImageFormat::Png, "png", "image/png"),
        (image::ImageFormat::Jpeg, "jpeg", "image/jpeg"),
        (image::ImageFormat::Gif, "gif", "image/gif"),
        (image::ImageFormat::WebP, "webp", "image/webp"),
    ] {
        let mut bytes = std::io::Cursor::new(Vec::new());
        pixels.write_to(&mut bytes, format).unwrap();
        let name = format!("source.{extension}");
        let (jpeg, original) = clipboard_variants(&name, bytes.get_ref());
        assert_eq!(original.name, name);
        assert_eq!(original.mime, mime);
        assert_eq!(image_bytes(&original), *bytes.get_ref());
        assert_eq!(jpeg.mime, "image/jpeg");
        assert_eq!(jpeg.name, "source.jpg");
        assert_eq!(
            image::load_from_memory(&image_bytes(&jpeg))
                .unwrap()
                .width(),
            24
        );
    }
}

#[test]
fn clipboard_transparency_is_white_in_jpeg_and_unchanged_in_original() {
    let pixels = image::RgbaImage::from_fn(64, 32, |x, _| {
        if x < 32 {
            image::Rgba([255, 0, 0, 0])
        } else {
            image::Rgba([0, 0, 0, 128])
        }
    });
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels.clone())
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let (jpeg, original) = clipboard_variants("transparent.png", png.get_ref());
    assert_eq!(image_bytes(&original), *png.get_ref());
    assert_eq!(
        image::load_from_memory(&image_bytes(&original))
            .unwrap()
            .to_rgba8(),
        pixels
    );
    let decoded = image::load_from_memory(&image_bytes(&jpeg))
        .unwrap()
        .to_rgb8();
    for channel in decoded.get_pixel(8, 8).0 {
        assert!(channel >= 250);
    }
    for channel in decoded.get_pixel(48, 8).0 {
        assert!((124..=131).contains(&channel));
    }
}

#[test]
fn windows_clipboard_bmp_becomes_a_lossless_png_before_attachment_size_validation() {
    let mut pixels = image::RgbaImage::new(1920, 1080);
    pixels.put_pixel(1919, 1079, image::Rgba([9, 71, 203, 255]));
    let mut bmp = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(pixels.clone())
        .write_to(&mut bmp, image::ImageFormat::Bmp)
        .unwrap();
    let (jpeg, original) = clipboard_variants("Windows.bmp", bmp.get_ref());
    assert_eq!(original.name, "Windows.png");
    assert_eq!(original.mime, "image/png");
    assert_eq!(
        image::load_from_memory(&image_bytes(&original))
            .unwrap()
            .to_rgba8(),
        pixels
    );
    assert_eq!(
        image::load_from_memory(&image_bytes(&jpeg))
            .unwrap()
            .to_rgb8()
            .dimensions(),
        (1920, 1080)
    );
    assert!(clipboard_attachment("Windows.bmp", &bmp.get_ref()[..8]).is_err());
}

#[test]
fn clipboard_switches_survive_save_reload_without_cumulative_compression() {
    let (jpeg, original) = clipboard_variants("screenshot.png", &screenshot_png());
    let crate::dialogs::Dialog::Task(dialog) =
        crate::dialogs::Dialog::task(String::new(), ProjectId::new(), None)
    else {
        panic!("Expected editor")
    };
    let mut draft = dialog.draft;
    draft.add_clipboard_image(jpeg.clone(), original.clone());
    assert_eq!(draft.images, [jpeg.clone()]);
    for _ in 0..10 {
        assert!(draft.select_clipboard_original(0, true));
        assert_eq!(draft.images, [original.clone()]);
        draft = serde_json::from_value(serde_json::to_value(draft).unwrap()).unwrap();
        assert!(!draft.select_clipboard_original(0, true));
        assert!(draft.select_clipboard_original(0, false));
        assert_eq!(draft.images, [jpeg.clone()]);
    }
    draft.add_clipboard_image(jpeg.clone(), original.clone());
    draft.remove_image(0);
    assert!(draft.select_clipboard_original(0, true));
    assert_eq!(draft.images, [original]);
    draft.remove_image(0);
    assert!(draft.clipboard_images.is_empty());
}

#[test]
fn desktop_file_attachments_stay_unchanged() {
    let mut bytes = include_bytes!("../../../../../../assets/intents.png").to_vec();
    bytes.resize(4 * 1024 * 1024 + 1, 37);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("screenshot.png");
    std::fs::write(&path, &bytes).unwrap();
    let InputAttachment::Image(image) = load_attachment(&path).unwrap() else {
        panic!("File picker must not convert")
    };
    assert_eq!(image_bytes(&image), bytes);
    bytes.resize(32 * 1024 * 1024 + 1, 37);
    std::fs::write(&path, &bytes).unwrap();
    assert!(load_attachment(&path).is_err());
}
