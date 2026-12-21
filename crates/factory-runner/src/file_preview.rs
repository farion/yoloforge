use factory_core::{RegistrationId, RunnerId};
use factory_protocol::{
    client::FactoryClient,
    file_preview::{is_local, Job, Preview, LIMIT},
};
use percent_encoding::percent_decode_str;
use std::{
    io::Read,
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
                let result = crate::lifecycle::spawn_blocking(move || resolve(&journal, runner, job))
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
    read(Path::new(&workspace), &job.request.target)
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

fn read(workspace: &Path, target: &str) -> Preview {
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
    let Some(file) = open() else {
        return Preview::FileUnavailable;
    };
    if file.metadata().is_ok_and(|m| m.len() > LIMIT as u64) {
        return Preview::TooLarge;
    }
    let mut bytes = Vec::new();
    if file.take(LIMIT as u64 + 1).read_to_end(&mut bytes).is_err() {
        return Preview::FileUnavailable;
    }
    if bytes.len() > LIMIT {
        return Preview::TooLarge;
    }
    match String::from_utf8(bytes) {
        Ok(content)
            if !content
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n')) =>
        {
            Preview::Text { content }
        }
        _ => Preview::NotText,
    }
}

#[test]
fn reads_uncommitted_worktree_text_and_rejects_escape_and_binary() {
    let work = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let doc = work.path().join("new report.md");
    std::fs::write(&doc, "new worktree text\n").unwrap();
    std::fs::write(other.path().join("private"), "not for preview").unwrap();
    crate::test_symlink_file(&other.path().join("private"), &work.path().join("escape")).unwrap();
    for link in [
        "new%20report.md#L1".into(),
        reqwest::Url::from_file_path(&doc).unwrap().to_string(),
    ] {
        assert!(
            matches!(read(work.path(), &link), Preview::Text { content } if content == "new worktree text\n")
        );
    }
    for link in [
        "escape",
        "%2e%2e/private",
        "file://remote/private",
        ".git",
        ".factory-inputs/capture",
    ] {
        assert!(matches!(read(work.path(), link), Preview::FileUnavailable));
    }
    std::fs::write(&doc, [0, 159]).unwrap();
    assert!(matches!(
        read(work.path(), "new%20report.md"),
        Preview::NotText
    ));
    std::fs::write(&doc, vec![b'x'; LIMIT + 1]).unwrap();
    assert!(matches!(
        read(work.path(), "new%20report.md"),
        Preview::TooLarge
    ));
}
