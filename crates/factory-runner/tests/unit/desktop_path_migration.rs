use super::*;
use clap::Parser;
use factory_core::ProjectId;

#[test]
fn desktop_root_rename_rebinds_settings_and_retries_locked_files() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let temp = tempfile::tempdir()?;
    // An ordinary DOS path like the launcher's, but without the short names of a Windows temp root.
    let base = temp.path().canonicalize()?;
    let base = Path::new(base.to_str().unwrap().trim_start_matches(r"\\?\"));
    let runner = RunnerId::new();
    let project = ProjectId::new();
    let previous = base.join("runners").join(runner.to_string());
    let workspace = previous.join("w");
    let old = workspace.join(".project-main").join(project.to_string());
    fs::create_dir_all(&old)?;
    fs::write(old.join("local"), "user")?;
    let settings = previous.join("managed-opencode.json");
    let token = previous.join("runner.token");
    let config = previous.join("custom.jsonc");
    fs::write(
        &config,
        format!("// custom\n{{\"cwd\":{},}}", serde_json::to_string(&old)?),
    )?;
    fs::write(&token, "unchanged")?;
    fs::write(
        &settings,
        serde_json::to_vec(
            &serde_json::json!({"model_key_file":token,"port":4421,"config":config}),
        )?,
    )?;
    let journal = Journal::open(&previous.join("runner.sqlite3"), "http://localhost", runner)?;
    git(&old, &["init", "-b", "main"])?;
    {
        let lock = factory_platform::checkout::lock(&git_path(&old)?)?;
        factory_platform::checkout_claims::reconcile(
            &lock,
            &journal.path().to_string_lossy(),
            true,
        )?;
    }
    drop(journal);
    let root = base.join("yf/r/abcdef12");
    fs::create_dir_all(root.parent().unwrap())?;
    fs::rename(&previous, &root)?;
    let root = root.canonicalize()?;
    let journal = Journal::open(&root.join("runner.sqlite3"), "http://localhost", runner)?;
    let mut args = Args::parse_from(["runner", "--id", &runner.to_string(), "--name", "test"]);
    args.managed_opencode = Some(root.join("managed-opencode.json"));
    let run = || migrate(&journal, runner, &root, &root, &previous, &args, true);
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(root.join("managed-opencode.json"))?;
    assert!(run().is_err());
    assert!(root.join(".relocate.json").is_file());
    drop(held);
    let lock = run()?;
    assert!(run().is_err());
    drop(lock);
    run()?;
    let settings: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("managed-opencode.json"))?)?;
    assert_eq!(settings["port"], 4421);
    let custom = fs::read_to_string(settings["config"].as_str().unwrap())?;
    assert!(custom.starts_with("// custom\n"));
    let parsed = crate::managed_opencode::scan_jsonc(custom.as_bytes(), |_| {})?;
    let checkout = paths::main(&root, project)?;
    let lock = factory_platform::checkout::lock(&git_path(&checkout)?)?;
    assert!(factory_platform::checkout_claims::active(&lock)?);
    assert!(!factory_platform::checkout_claims::reconcile(
        &lock,
        &journal.path().to_string_lossy(),
        false
    )?);
    assert_eq!(
        Path::new(parsed["cwd"].as_str().unwrap()).canonicalize()?,
        paths::main(&root, project)?
    );
    assert_eq!(
        fs::read_to_string(settings["model_key_file"].as_str().unwrap())?,
        "unchanged"
    );
    assert_eq!(
        fs::read_to_string(paths::main(&root, project)?.join("local"))?,
        "user"
    );
    assert!(!root.join("w").exists());
    assert!(!root.join(".relocate.json").exists());
    Ok(())
}
