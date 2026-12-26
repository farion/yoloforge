use super::*;

pub(super) fn clipboard_attachment(name: &str, bytes: &[u8]) -> Result<InputAttachment, String> {
    let image = PromptImage::from_bytes(name.into(), bytes).map_err(str::to_string)?;
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .and_then(|reader| reader.into_dimensions().map_err(std::io::Error::other))
        .map_err(|_| crate::tr!("Das Bild in der Zwischenablage konnte nicht gelesen werden.").to_owned())?;
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err(crate::tr!("Bildgröße ungültig (maximal 8192 × 8192).").into());
    }
    Ok(InputAttachment::Image(image))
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
    if let Ok(image) = PromptImage::from_bytes(name.clone(), &bytes) {
        Ok(InputAttachment::Image(image))
    } else {
        PromptFile::from_bytes(name, &bytes)
            .map(InputAttachment::File)
            .map_err(str::to_string)
    }
}
