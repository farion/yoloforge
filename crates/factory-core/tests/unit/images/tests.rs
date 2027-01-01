use super::*;

fn png_payload(size: usize) -> Vec<u8> {
    let mut bytes = vec![37; size];
    bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    bytes
}

#[test]
fn images_over_four_mib_and_four_images_at_32_mib_keep_original_bytes() {
    for (count, size) in [
        (1, 4 * 1024 * 1024 + 1),
        (1, 32 * 1024 * 1024),
        (4, 8 * 1024 * 1024),
    ] {
        let bytes = png_payload(size);
        let images = (0..count)
            .map(|index| PromptImage::from_bytes(format!("{index}.png"), &bytes).unwrap())
            .collect::<Vec<_>>();
        validate_images(&images).unwrap();
        let wire = serde_json::to_vec(&images).unwrap();
        let forwarded: Vec<PromptImage> = serde_json::from_slice(&wire).unwrap();
        validate_assembled_images(&forwarded).unwrap();
        assert_eq!(images, forwarded);
        for image in forwarded {
            assert_eq!(STANDARD.decode(image.data).unwrap(), bytes);
        }
    }
}

#[test]
fn image_limit_errors_report_complete_aggregate_and_exact_maximum() {
    let mut images =
        vec![PromptImage::from_bytes("first.png".into(), &png_payload(32 * 1024 * 1024)).unwrap()];
    images.push(PromptImage::from_bytes("second.png".into(), &png_payload(1024)).unwrap());
    images.push(PromptImage::from_bytes("third.png".into(), &png_payload(512)).unwrap());
    let error = validate_images(&images).unwrap_err();
    assert!(error.contains("33555968 Bytes (32.00 MiB)"), "{error}");
    assert!(error.contains("33554432 Bytes (32 MiB)"), "{error}");
    let error = PromptImage::from_bytes("large.png".into(), &png_payload(32 * 1024 * 1024 + 1))
        .unwrap_err();
    assert!(error.contains("33554433 Bytes"), "{error}");
    assert!(error.contains("33554432 Bytes (32 MiB)"), "{error}");
}

#[test]
fn mixed_attachment_transport_budget_includes_base64_padding_and_json() {
    let image =
        PromptImage::from_bytes("large.png".into(), &png_payload(32 * 1024 * 1024)).unwrap();
    let file = PromptFile::from_bytes("large.pdf".into(), &vec![13; 64 * 1024 * 1024]).unwrap();
    let body = serde_json::to_vec(
        &serde_json::json!({"images":[image], "files":[file], "prompt":"inspect"}),
    )
    .unwrap();
    assert!(
        body.len() > 128 * 1024 * 1024,
        "Base64 padding and JSON exceed 128 MiB"
    );
    assert!(body.len() < TASK_INPUT_BODY_BYTES);
}
#[test]
fn assembled_requirements_keep_all_images_without_relaxing_submission_validation() {
    let image = PromptImage::from_bytes("requirement.png".into(), b"\x89PNG\r\n\x1a\n").unwrap();
    let images = vec![image; 5];
    assert!(validate_images(&images).is_err());
    validate_assembled_images(&images).unwrap();
    let mut corrupt = images.clone();
    corrupt[4].mime = "text/plain".into();
    assert!(validate_assembled_images(&corrupt).is_err());
    corrupt[4].data = "not-base64".into();
    assert!(validate_assembled_images(&corrupt).is_err());
    let mut oversized = images;
    oversized[4].data = "A".repeat(IMAGE_BYTES * 4 / 3 + 5);
    assert!(validate_assembled_images(&oversized).is_err());
}

#[test]
fn task_files_have_safe_names_limits_and_exact_bytes() {
    let file = PromptFile::from_bytes("notizen.md".into(), "Grüße 界".as_bytes()).unwrap();
    validate_files(std::slice::from_ref(&file)).unwrap();
    assert!(file.uri().starts_with("data:text/markdown;base64,"));
    assert_eq!(STANDARD.decode(&file.data).unwrap(), "Grüße 界".as_bytes());
    for name in ["../escape", "foo/bar", "foo\\bar", "", "line\n"] {
        assert!(PromptFile::from_bytes(name.into(), b"x").is_err());
    }
    let mut corrupt = file.clone();
    corrupt.mime = "text/plain".into();
    assert!(validate_files(&[corrupt]).is_err());
    assert!(PromptFile::from_bytes("large.pdf".into(), &vec![0; TASK_FILE_BYTES + 1]).is_err());
    assert_ne!(files_digest(&[file]), files_digest(&[]));
}

#[test]
fn videos_have_mime_types_and_legacy_payloads_remain_valid() {
    let mut file = PromptFile::from_bytes("clip.mkv".into(), b"video").unwrap();
    assert_eq!(file.mime, "video/x-matroska");
    validate_files(&[file.clone()]).unwrap();
    file.mime = "application/octet-stream".into();
    validate_files(&[file]).unwrap();
    let large = PromptFile::from_bytes("clip.mp4".into(), &vec![0; IMAGE_BYTES + 1]).unwrap();
    validate_files(&[large]).unwrap();
}
