use super::*;
use std::process::{Command, Stdio};

#[test]
fn real_cargo_build_keeps_its_outputs_while_housekeeping_runs() {
    let f = Fixture::new();
    let cache = f.cache('a', 100, HOUR, true);
    fs::create_dir(f.worktree.join("src")).unwrap();
    fs::write(
        f.worktree.join("Cargo.toml"),
        "[package]\nname='cache_lock_probe'\nversion='0.1.0'\nedition='2021'\n[workspace]\n",
    )
    .unwrap();
    fs::write(
        f.worktree.join("src/main.rs"),
        "fn main() { println!(\"correct\"); }\n",
    )
    .unwrap();
    fs::write(
        f.worktree.join("build.rs"),
        r#"
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let root = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    std::fs::write(root.join("ready"), "").unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !root.join("release").exists() {
        assert!(std::time::Instant::now() < deadline, "test did not release build script");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
"#,
    )
    .unwrap();
    let mut child = Command::new("cargo")
        .args(["build", "--offline", "--quiet", "--manifest-path"])
        .arg(f.worktree.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(&cache)
        .env_remove("RUSTC_WRAPPER")
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env_remove("RUSTFLAGS")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !f.worktree.join("ready").exists() && std::time::Instant::now() < deadline {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let ready = f.worktree.join("ready").exists();
    let candidate = storage::inspect(&cache).unwrap().unwrap();
    let pruned = storage::prune(&candidate).unwrap();
    fs::write(f.worktree.join("release"), "").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        ready,
        "Cargo did not start the build script: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!pruned, "Housekeeping must skip native Cargo's held locks");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let binary = cache
        .join("debug")
        .join(format!("cache_lock_probe{}", std::env::consts::EXE_SUFFIX));
    let output = Command::new(binary).output().unwrap();
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "correct");
}
