use super::{before_submission, output};
use std::fs;

#[tokio::test]
async fn submission_reads_lfs_configuration_from_the_candidate_commit() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path();
    output(repo, &["init"]).await.unwrap();
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
    ] {
        output(repo, &["config", key, value]).await.unwrap();
    }
    output(repo, &["commit", "--allow-empty", "-m", "No LFS"])
        .await
        .unwrap();
    let plain = output(repo, &["rev-parse", "HEAD"]).await.unwrap();
    fs::write(
        repo.join(".lfsconfig"),
        "[lfs]\nurl = http://forgejo.example/team/game.git/info/lfs\n",
    )
    .unwrap();
    output(repo, &["add", ".lfsconfig"]).await.unwrap();
    output(repo, &["commit", "-m", "Configure LFS"])
        .await
        .unwrap();
    let configured = output(repo, &["rev-parse", "HEAD"]).await.unwrap();
    fs::remove_file(repo.join(".lfsconfig")).unwrap();

    before_submission(repo, &[plain]).await.unwrap();
    let error = before_submission(repo, &[configured]).await.unwrap_err();
    assert!(error.to_string().contains("HTTPS"));
}
