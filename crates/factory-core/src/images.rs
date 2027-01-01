use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
pub const IMAGE_BYTES: usize = 32 * 1024 * 1024;
pub const TASK_FILES_CAPABILITY: &str = "task-files-v2";
pub const TASK_FILE_BYTES: usize = 64 * 1024 * 1024;
/// Base64 for 64 MiB files + 32 MiB images, padding per attachment,
/// and 8 MiB for JSON, prompts and transport envelopes.
pub const TASK_INPUT_BODY_BYTES: usize =
    (TASK_FILE_BYTES + IMAGE_BYTES) / 3 * 4 + 20 * 4 + 8 * 1024 * 1024;

/// Explicit user-provided input, never an arbitrary path on a runner host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PromptFile {
    pub name: String,
    pub mime: String,
    pub data: String,
}
impl PromptFile {
    pub fn from_bytes(name: String, bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > TASK_FILE_BYTES {
            return Err("Dateien insgesamt höchstens 64 MiB");
        }
        if name.is_empty()
            || name.len() > 255
            || name.contains(['/', '\\'])
            || name.chars().any(char::is_control)
        {
            return Err("Ungültiger Dateiname");
        }
        let mime = match name
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "pdf" => "application/pdf",
            "json" => "application/json",
            "csv" => "text/csv",
            "mkv" => "video/x-matroska",
            "mp4" | "m4v" => "video/mp4",
            "webm" => "video/webm",
            "mov" => "video/quicktime",
            "avi" => "video/x-msvideo",
            "md" => "text/markdown",
            "txt" | "rs" | "py" | "js" | "ts" | "toml" | "yaml" | "yml" | "log" => "text/plain",
            _ => "application/octet-stream",
        };
        Ok(Self {
            name,
            mime: mime.into(),
            data: STANDARD.encode(bytes),
        })
    }
    pub fn uri(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data)
    }
}

pub fn validate_files(files: &[PromptFile]) -> Result<(), &'static str> {
    if files.len() > 16 {
        return Err("Höchstens 16 Dateien pro Aufgabe");
    }
    let mut total = 0;
    for file in files {
        if file.data.len() > TASK_FILE_BYTES * 4 / 3 + 4 {
            return Err("Datei zu groß");
        }
        let bytes = STANDARD
            .decode(&file.data)
            .map_err(|_| "Ungültige Dateidaten")?;
        total += bytes.len();
        if total > TASK_FILE_BYTES {
            return Err("Dateien insgesamt höchstens 64 MiB");
        }
        let expected = PromptFile::from_bytes(file.name.clone(), &bytes)?;
        // Older persisted tasks classified videos as opaque binaries.
        if expected != *file
            && !(file.mime == "application/octet-stream"
                && expected.mime.starts_with("video/")
                && expected.data == file.data)
        {
            return Err("Dateityp oder Kodierung stimmt nicht");
        }
    }
    Ok(())
}
pub fn files_digest(files: &[PromptFile]) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(files).expect("file serialization"))
    )
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PromptImage {
    pub name: String,
    pub mime: String,
    pub data: String,
}
impl PromptImage {
    pub fn from_bytes(name: String, bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > IMAGE_BYTES {
            return Err(image_size_error(bytes.len()));
        }
        if name.len() > 255 || name.chars().any(char::is_control) {
            return Err("Ungueltiger Bildname".into());
        }
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            "image/jpeg"
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            "image/gif"
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            "image/webp"
        } else {
            return Err("PNG, JPEG, GIF oder WebP erforderlich".into());
        };
        Ok(Self {
            name,
            mime: mime.into(),
            data: STANDARD.encode(bytes),
        })
    }
    pub fn uri(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data)
    }
}
fn image_size_error(size: usize) -> String {
    format!(
        "YoloForge-Bildlimit überschritten: {size} Bytes ({:.2} MiB) insgesamt; maximal {} Bytes (32 MiB)",
        size as f64 / (1024.0 * 1024.0),
        IMAGE_BYTES
    )
}

pub fn validate_images(images: &[PromptImage]) -> Result<(), String> {
    if images.len() > 4 {
        return Err("Hoechstens vier Bilder pro Aufgabe".into());
    }
    // Count decoded bytes across the complete input before rejecting its size.
    // Base64 padding must not make the reported total larger than the original.
    let size = images.iter().fold(0usize, |total, image| {
        let padding = image
            .data
            .as_bytes()
            .iter()
            .rev()
            .take_while(|&&b| b == b'=')
            .count()
            .min(2);
        total.saturating_add((image.data.len() / 4 * 3).saturating_sub(padding))
    });
    if size > IMAGE_BYTES {
        return Err(image_size_error(size));
    }
    for image in images {
        let bytes = STANDARD
            .decode(&image.data)
            .map_err(|_| "Ungueltige Bilddaten")?;
        if PromptImage::from_bytes(image.name.clone(), &bytes)? != *image {
            return Err("Bildtyp oder Kodierung stimmt nicht".into());
        }
    }
    Ok(())
}

/// A Factory execution may combine several independently admitted user inputs.
/// Submission count/aggregate limits belong to each input, not their combined
/// transport snapshot. Still validate every image's size, name, encoding and MIME.
pub fn validate_assembled_images(images: &[PromptImage]) -> Result<(), String> {
    for image in images {
        validate_images(std::slice::from_ref(image))?;
    }
    Ok(())
}

pub fn image_digest(images: &[PromptImage]) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(images).expect("image serialization"))
    )
}

#[cfg(test)]
#[path = "../tests/unit/images/tests.rs"]
mod tests;
