use super::*;

/// Serve Wayland text on its own data-control connection/thread, not from the
/// rendering event loop. This also keeps ownership when focus moves to a peer.
/// Compositors without data-control and other platforms retain the SDL path.
pub(super) fn copy_text(text: &str, video: &sdl3::VideoSubsystem) -> Result<(), String> {
    // An empty selection must not clear a previously useful clipboard.
    if text.is_empty() {
        return Ok(());
    }
    if text.contains('\0') {
        return Err(
            crate::tr!("Der markierte Text enthält ein nicht unterstütztes Nullzeichen.").into(),
        );
    }
    #[cfg(target_os = "linux")]
    if video.current_video_driver() == "wayland" {
        use wl_clipboard_rs::copy::{MimeType, Options, Source};
        if Options::new()
            .copy(Source::Bytes(text.as_bytes().into()), MimeType::Text)
            .is_ok()
        {
            return Ok(());
        }
    }
    video
        .clipboard()
        .set_clipboard_text(text)
        .map_err(|e| e.to_string())
}

pub(super) fn clipboard_file_paths(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.starts_with('#') {
                return None;
            }
            url::Url::parse(line).ok()?.to_file_path().ok()
        })
        .take(20)
        .collect()
}

pub(super) fn clipboard_files() -> Option<Vec<PathBuf>> {
    use sdl3::sys::{clipboard::*, stdinc::SDL_free};
    // Access clipboard data on the SDL video thread and free the returned buffer.
    for mime in [c"text/uri-list", c"x-special/gnome-copied-files"] {
        let mut len = 0;
        unsafe {
            if !SDL_HasClipboardData(mime.as_ptr()) {
                continue;
            }
            let data = SDL_GetClipboardData(mime.as_ptr(), &mut len);
            if data.is_null() {
                continue;
            }
            let paths = if len <= 64 * 1024 {
                std::str::from_utf8(std::slice::from_raw_parts(data.cast::<u8>(), len))
                    .ok()
                    .map(|text| clipboard_file_paths(text.trim_end_matches('\0')))
                    .filter(|paths| !paths.is_empty())
            } else {
                None
            };
            SDL_free(data);
            if paths.is_some() {
                return paths;
            }
        }
    }
    None
}

pub(super) fn clipboard_image() -> Result<Option<ClipboardImage>, String> {
    use sdl3::sys::{clipboard::*, stdinc::SDL_free};
    let mut error = None;
    // Prefer lossless source material. JPEG is prepared off the video thread,
    // while these bytes remain available for the draft's Original selection.
    for (mime, name) in [
        (c"image/png", crate::tr!("Zwischenablage.png")),
        (c"image/jpeg", crate::tr!("Zwischenablage.jpg")),
        (c"image/webp", crate::tr!("Zwischenablage.webp")),
        (c"image/gif", crate::tr!("Zwischenablage.gif")),
        (c"image/bmp", crate::tr!("Zwischenablage.bmp")),
    ] {
        let mut len = 0;
        // SAFETY: called only on SDL's video thread. SDL owns the clipboard,
        // MIME strings are NUL-terminated, and the result is freed with SDL_free.
        unsafe {
            if !SDL_HasClipboardData(mime.as_ptr()) {
                continue;
            }
            let data = SDL_GetClipboardData(mime.as_ptr(), &mut len);
            if data.is_null() {
                error = Some(crate::tr!(
                    "Das Bild konnte nicht aus der Zwischenablage gelesen werden."
                ));
                continue;
            }
            let bytes = match len {
                0 => {
                    error = Some(crate::tr!("Das Bild in der Zwischenablage ist leer."));
                    None
                }
                _ if len <= clipboard_image_limit(mime) => {
                    Some(std::slice::from_raw_parts(data.cast::<u8>(), len).to_vec())
                }
                _ => {
                    SDL_free(data);
                    return Err(crate::tr!(
                        "Zwischenablage: {actual} Bytes; maximal {maximum} Bytes.",
                        actual = len,
                        maximum = clipboard_image_limit(mime)
                    ));
                }
            };
            SDL_free(data);
            if let Some(bytes) = bytes {
                return Ok(Some(ClipboardImage { name, bytes }));
            }
        }
    }
    error.map_or(Ok(None), |message| Err(message.into()))
}

fn clipboard_image_limit(mime: &std::ffi::CStr) -> usize {
    // SDL maps Windows CF_DIB/CF_DIBV5 to BMP. Its raw pixels are not the
    // compressed attachment: enforce the normal attachment limit after encoding.
    if mime == c"image/bmp" {
        8192 * 8192 * 4 + 65536
    } else {
        factory_core::IMAGE_BYTES
    }
}

pub(super) fn deliver_clipboard_image(
    app: &mut App,
    target: crate::backend::AttachmentTarget,
    image: Result<ClipboardImage, String>,
) {
    match image {
        Ok(image) => {
            app.backend
                .attach_clipboard_image(app.server.clone(), target, image.name, image.bytes)
        }
        Err(error) => app.notice_error(error),
    }
}

/// Some(true) denotes the plain-text variant (Ctrl/Cmd+Shift+V).
pub(super) fn paste_shortcut(event: &Event, window: u32) -> Option<bool> {
    match event {
        Event::KeyDown {
            window_id,
            keycode: Some(Keycode::V),
            keymod,
            repeat: false,
            ..
        } if *window_id == window => {
            let mods = modifiers(*keymod);
            (mods.command && !mods.alt).then_some(mods.shift)
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../tests/unit/native/clipboard_bmp.rs"]
mod tests;
