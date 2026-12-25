//! Small, self-contained project artwork. No paths, URLs or active image formats.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

pub const PROJECT_LOGO_SIDE: u32 = 128;
pub const PROJECT_LOGO_MAX_BYTES: usize = 96 * 1024;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectLogo {
    pub png_base64: String,
}

impl ProjectLogo {
    pub fn from_png(bytes: &[u8]) -> Result<Self, &'static str> {
        validate_png(bytes)?;
        Ok(Self {
            png_base64: STANDARD.encode(bytes),
        })
    }

    pub fn png_bytes(&self) -> Result<Vec<u8>, &'static str> {
        if self.png_base64.len() > PROJECT_LOGO_MAX_BYTES.div_ceil(3) * 4 {
            return Err("Project logo exceeds 96 KiB");
        }
        let bytes = STANDARD
            .decode(&self.png_base64)
            .map_err(|_| "Invalid project logo encoding")?;
        validate_png(&bytes)?;
        Ok(bytes)
    }
}

fn validate_png(bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.is_empty() || bytes.len() > PROJECT_LOGO_MAX_BYTES {
        return Err("Project logo exceeds 96 KiB or is empty");
    }
    let mut decoder =
        png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: 512 * 1024 });
    decoder.set_ignore_text_chunk(true);
    let mut reader = decoder
        .read_info()
        .map_err(|_| "Project logo must be a valid PNG")?;
    let info = reader.info();
    if info.width != PROJECT_LOGO_SIDE
        || info.height != PROJECT_LOGO_SIDE
        || info.animation_control.is_some()
    {
        return Err("Project logo must be a static 128 by 128 PNG");
    }
    let size = reader
        .output_buffer_size()
        .filter(|size| *size <= 128 * 128 * 8)
        .ok_or("Project logo is too large")?;
    reader
        .next_frame(&mut vec![0; size])
        .map_err(|_| "Project logo PNG is damaged")?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/project_logo/tests.rs"]
mod tests;
