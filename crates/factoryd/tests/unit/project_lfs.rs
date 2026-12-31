use super::HELPER;
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn credentials(request: &str, action: &str) -> String {
    let mut child = Command::new("sh")
        .args(["-c", &format!("{} \"$1\"", &HELPER[1..]), "helper", action])
        .env("YOLO_LFS_HOST", "forgejo.example")
        .env("YOLO_LFS_PATH", "team/game.git")
        .env("YOLO_LFS_USER", "factory-reader")
        .env("YOLO_LFS_TOKEN", "test-token")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn helper_only_returns_credentials_for_the_exact_https_endpoint() {
    let request = "protocol=https\nhost=forgejo.example\npath=team/game.git/info/lfs\n\n";
    assert_eq!(
        credentials(request, "get"),
        "username=factory-reader\npassword=test-token\n"
    );
    assert_eq!(
        credentials(&request.replace("/info/lfs", ""), "get"),
        "username=factory-reader\npassword=test-token\n"
    );
    for wrong in [
        request.replace("https", "http"),
        request.replace("forgejo.example", "other.example"),
        request.replace("team/game", "team/other"),
    ] {
        assert!(credentials(&wrong, "get").is_empty());
    }
    assert!(credentials(request, "store").is_empty());
}
