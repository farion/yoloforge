use super::*;

#[test]
fn windows_raw_screenshot_limit_is_independent_of_compressed_attachment_limit() {
    assert!(clipboard_image_limit(c"image/bmp") >= 1920 * 1080 * 4 + 128);
    assert_eq!(
        clipboard_image_limit(c"image/png"),
        factory_core::IMAGE_BYTES
    );
    assert_eq!(
        clipboard_image_limit(c"image/jpeg"),
        factory_core::IMAGE_BYTES
    );
}
