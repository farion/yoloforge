#[cfg(test)]
#[test]
fn clipboard_attachment_keeps_the_screenshot_bytes() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(2, 2))
        .write_to(&mut png, image::ImageFormat::Png).unwrap();
    let bytes = png.into_inner();
    let InputAttachment::Image(result) = clipboard_attachment(crate::tr!("Zwischenablage.png"), &bytes).unwrap()
        else { panic!("Expected an image attachment") };
    assert_eq!(result, PromptImage::from_bytes(crate::tr!("Zwischenablage.png").into(), &bytes).unwrap());
    assert!(clipboard_attachment(crate::tr!("Zwischenablage.png"), &bytes[..8]).is_err());
}
