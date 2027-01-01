use super::*;

pub(super) fn clipboard_attachment(name: &str, bytes: &[u8]) -> Result<InputAttachment, String> {
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .and_then(|reader| reader.into_dimensions().map_err(std::io::Error::other))
        .map_err(|_| {
            crate::tr!("Das Bild in der Zwischenablage konnte nicht gelesen werden.").to_owned()
        })?;
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err(crate::tr!("Bildgröße ungültig (maximal 8192 × 8192).").into());
    }
    let decoded = image::load_from_memory(bytes).map_err(|error| error.to_string())?;
    let stem = std::path::Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("clipboard");
    let original = if image::guess_format(bytes).ok() == Some(image::ImageFormat::Bmp) {
        let mut png = std::io::Cursor::new(Vec::new());
        decoded
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|error| error.to_string())?;
        PromptImage::from_bytes(format!("{stem}.png"), png.get_ref())
    } else {
        PromptImage::from_bytes(name.into(), bytes)
    }?;
    // JPEG has no alpha channel. Composite onto white, not black or the
    // current UI theme; the untouched original retains its transparency.
    let rgba = decoded.into_rgba8();
    let rgb = image::RgbImage::from_fn(width, height, |x, y| {
        let pixel = rgba.get_pixel(x, y).0;
        let alpha = u32::from(pixel[3]);
        image::Rgb(std::array::from_fn(|channel| {
            ((u32::from(pixel[channel]) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
        }))
    });
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
        .encode_image(&rgb)
        .map_err(|error| error.to_string())?;
    Ok(InputAttachment::ClipboardImage {
        jpeg: PromptImage::from_bytes(format!("{stem}.jpg"), &jpeg)?,
        original,
    })
}

pub(super) fn load_attachment(path: &std::path::Path) -> Result<InputAttachment, String> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(crate::tr!("Ungültiger Dateiname"))?
        .to_string();
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(&mut file, (TASK_FILE_BYTES + 1) as u64),
        &mut bytes,
    )
    .map_err(|e| e.to_string())?;
    if matches!(
        image::guess_format(&bytes).ok(),
        Some(
            image::ImageFormat::Png
                | image::ImageFormat::Jpeg
                | image::ImageFormat::Gif
                | image::ImageFormat::WebP
        )
    ) {
        PromptImage::from_bytes(name, &bytes).map(InputAttachment::Image)
    } else {
        PromptFile::from_bytes(name, &bytes)
            .map(InputAttachment::File)
            .map_err(str::to_string)
    }
}
