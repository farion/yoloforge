use factory_core::{RegistrationId, RunnerId};
use factory_protocol::{
    client::FactoryClient,
    file_preview::{is_local, Job, Preview, Request, CHUNK_SIZE, LIMIT},
};
use percent_encoding::percent_decode_str;
use std::{
    io::{Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
    time::Duration,
};

pub(crate) async fn listen(
    client: FactoryClient,
    runner: RunnerId,
    registration: RegistrationId,
    journal: PathBuf,
) {
    loop {
        match client.poll_file_preview(runner, registration).await {
            Ok(Some(job)) => {
                let id = job.id;
                let journal = journal.clone();
                let result =
                    crate::lifecycle::spawn_blocking(move || resolve(&journal, runner, job))
                        .await
                        .unwrap_or(Preview::WorkspaceUnavailable);
                let _ = client
                    .report_file_preview(runner, registration, id, &result)
                    .await;
            }
            Ok(None) => {}
            Err(error) if super::heartbeat::registration_lost(&error) => return,
            Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
        }
    }
}

fn resolve(journal: &Path, runner: RunnerId, job: Job) -> Preview {
    let Ok(workspace) = super::journal::Journal::preview_workspace(journal, job.command, runner)
    else {
        return Preview::WorkspaceUnavailable;
    };
    read_request(Path::new(&workspace), &job.request)
}

fn path(target: &str) -> Option<PathBuf> {
    if !is_local(target) {
        return None;
    }
    let target = target.split(['#', '?']).next()?;
    let path = if target
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
    {
        let url = reqwest::Url::parse(target).ok()?;
        if url.host_str().is_some_and(|h| h != "localhost") {
            return None;
        }
        url.to_file_path().ok()?
    } else {
        let decoded = percent_decode_str(target).decode_utf8().ok()?;
        if decoded.is_empty()
            || decoded.chars().any(char::is_control)
            || decoded.starts_with("//")
            || decoded.starts_with("\\\\")
        {
            return None;
        }
        PathBuf::from(decoded.as_ref())
    };
    allowed_components(&path).then_some(path)
}

fn allowed_components(path: &Path) -> bool {
    path.components().all(|c| match c {
        Component::ParentDir => false,
        Component::Normal(name) => {
            let name = name.to_string_lossy();
            !name.eq_ignore_ascii_case(".git")
                && !name.eq_ignore_ascii_case(super::input_files::ROOT)
                && !name.contains(':')
                && !name.chars().any(char::is_control)
        }
        _ => true,
    })
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/file_preview/support/read.rs"
));

fn read_request(workspace: &Path, request: &Request) -> Preview {
    let target = &request.target;
    let Ok(root) = workspace.canonicalize() else {
        return Preview::WorkspaceUnavailable;
    };
    if !workspace.is_absolute() || workspace.is_symlink() || !root.is_dir() {
        return Preview::WorkspaceUnavailable;
    }
    let open = || {
        let path = path(target)?;
        // Compare both forms: on Windows canonical paths use a verbatim prefix.
        let path = if path.is_absolute() {
            root.join(
                path.strip_prefix(workspace)
                    .or_else(|_| path.strip_prefix(&root))
                    .ok()?,
            )
        } else {
            root.join(path)
        };
        let path = path.canonicalize().ok()?;
        if !allowed_components(path.strip_prefix(&root).ok()?) {
            return None;
        }
        factory_platform::open_rooted(&path, &[&root]).ok()
    };
    let Some(mut file) = open() else {
        return Preview::FileUnavailable;
    };
    let Ok(metadata) = file.metadata() else {
        return Preview::FileUnavailable;
    };
    let name = path(target)
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "attachment.bin".into());
    let version = format!("{}:{:?}", metadata.len(), metadata.modified().ok());
    if let Some(offset) = request.offset {
        if offset > metadata.len() || request.version.as_ref().is_some_and(|v| v != &version) {
            return Preview::FileUnavailable;
        }
        let mut bytes = Vec::new();
        if file.seek(SeekFrom::Start(offset)).is_err()
            || (&mut file)
                .take(CHUNK_SIZE as u64)
                .read_to_end(&mut bytes)
                .is_err()
            || file.metadata().ok().is_none_or(|m| {
                m.len() != metadata.len() || m.modified().ok() != metadata.modified().ok()
            })
        {
            return Preview::FileUnavailable;
        }
        use base64::Engine;
        return Preview::Download {
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
            bytes: metadata.len(),
            version,
        };
    }
    // Decode by signature, not suffix. Only the preview is resized; downloads
    // always read the original, rooted file in bounded chunks.
    if let Ok(copy) = file.try_clone() {
        if let Ok(mut reader) =
            image::ImageReader::new(std::io::BufReader::new(copy)).with_guessed_format()
        {
            if reader.format().is_some() {
                let mut limits = image::Limits::default();
                limits.max_alloc = Some(128 * 1024 * 1024);
                reader.limits(limits);
                if let Ok(image) = reader.decode() {
                    let mut preview = image.thumbnail(1280, 1280);
                    let alpha = preview.color().has_alpha();
                    loop {
                        let mut data = std::io::Cursor::new(Vec::new());
                        let encoded = if alpha {
                            preview.write_to(&mut data, image::ImageFormat::Png)
                        } else {
                            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 85)
                                .encode_image(&preview.to_rgb8())
                        };
                        if encoded.is_err() {
                            break;
                        }
                        use base64::Engine;
                        let data =
                            base64::engine::general_purpose::STANDARD.encode(data.into_inner());
                        if data.len() <= LIMIT {
                            return Preview::Image {
                                name,
                                mime: if alpha { "image/png" } else { "image/jpeg" }.into(),
                                data,
                            };
                        }
                        preview = preview
                            .thumbnail((preview.width() / 2).max(1), (preview.height() / 2).max(1));
                    }
                }
                return Preview::File {
                    name,
                    bytes: metadata.len(),
                };
            }
        }
    }
    if file.seek(SeekFrom::Start(0)).is_err() {
        return Preview::FileUnavailable;
    }
    let mut bytes = Vec::new();
    if file.take(LIMIT as u64 + 1).read_to_end(&mut bytes).is_err() {
        return Preview::FileUnavailable;
    }
    let truncated = bytes.len() > LIMIT;
    if truncated {
        bytes.truncate(LIMIT);
        // A bounded text preview may end in the middle of a UTF-8 code point.
        if let Err(error) = std::str::from_utf8(&bytes) {
            if error.error_len().is_none() {
                bytes.truncate(error.valid_up_to());
            }
        }
    }
    match String::from_utf8(bytes) {
        Ok(content)
            if !content
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n')) =>
        {
            Preview::Text {
                content: if truncated {
                    format!("{content}\n…")
                } else {
                    content
                },
            }
        }
        _ => Preview::File {
            name,
            bytes: metadata.len(),
        },
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/file_preview/support/large_images_are_resized_and_binary_files_remain_downloadable_without_previewing.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/file_preview/support/transparent_previews_keep_alpha_and_downloads_keep_the_original_encoding.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/file_preview/support/reads_uncommitted_worktree_text_and_rejects_escape_and_binary.rs"));
