use super::*;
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
