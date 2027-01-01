#[cfg(test)]
#[test]
fn thumbnail_respects_the_renderer_texture_limit() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(40, 21))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();

    let preview = decode_thumbnail(png.into_inner(), 20, (600, 450)).unwrap();

    assert_eq!(preview.width(), 20);
    assert!(preview.height() <= 20);
}

#[test]
fn thumbnail_decodes_enough_pixels_for_the_larger_preview() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(1200, 900)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();

    let preview = decode_thumbnail(png.into_inner(), 4096, (600, 450)).unwrap();

    assert_eq!((preview.width(), preview.height()), (600, 450));
}
