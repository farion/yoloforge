#[cfg(test)]
#[test]
fn full_preview_respects_the_renderer_texture_limit() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(40, 21))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();

    let preview = decode_preview(png.into_inner(), true, 20).unwrap();

    assert_eq!(preview.width(), 20);
    assert!(preview.height() <= 20);
}
