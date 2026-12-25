use super::*;

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = vec![];
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![80; (width * height * 4) as usize])
            .unwrap();
    }
    bytes
}

#[test]
fn accepts_only_bounded_valid_square_pngs() {
    let bytes = png(128, 128);
    assert_eq!(
        ProjectLogo::from_png(&bytes).unwrap().png_bytes().unwrap(),
        bytes
    );
    assert!(ProjectLogo::from_png(&png(128, 64)).is_err());
    assert!(ProjectLogo::from_png(&png(256, 256)).is_err());
    assert!(ProjectLogo::from_png(b"<svg/>").is_err());
    assert!(ProjectLogo::from_png(&bytes[..bytes.len() / 2]).is_err());
    assert!(ProjectLogo {
        png_base64: "not base64".into()
    }
    .png_bytes()
    .is_err());
    assert!(ProjectLogo {
        png_base64: "A".repeat(PROJECT_LOGO_MAX_BYTES * 2)
    }
    .png_bytes()
    .is_err());
}
