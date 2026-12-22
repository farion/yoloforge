use crate::{journal::Journal, workspace, Args};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub fn effective(args: &Args, c: &RunnerCommand) -> Result<Args> {
    let mut args = args.clone();
    if c.kind == CommandKind::TargetGit {
        return Ok(args);
    }
    if let Some(s) = c.workspace_spec.as_ref().and_then(|s| s.setup.as_ref()) {
        ensure!(
            s.runner_id == c.runner_id,
            "Project setup belongs to another runner"
        );
        if !s.service_registration.is_empty() {
            ensure!(args.managed_opencode.is_none(), "Externe OpenCode-Registrierung ist auf diesem verwalteten Runner nicht erlaubt");
            args.opencode_registration = Some(PathBuf::from(&s.service_registration));
        }
    }
    Ok(args)
}
fn harness(path: &Path, value: &serde_json::Value) -> Result<()> {
    let target = path.join("opencode.json");
    // A generated harness must never silently merge over an existing project harness.
    for other in [
        "opencode.jsonc",
        ".opencode/opencode.json",
        ".opencode/opencode.jsonc",
    ] {
        ensure!(fs::symlink_metadata(path.join(other)).is_err(),"Repository already has OpenCode config; select repository configuration in project setup");
    }
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    if fs::symlink_metadata(&target).is_ok() {
        ensure!(!fs::symlink_metadata(&target)?.file_type().is_symlink() && fs::read(&target)?==bytes,"Existing opencode.json differs; select repository configuration instead of replacing it");
        return Ok(());
    }
    let mut temp = tempfile::NamedTempFile::new_in(path)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(&target)
        .map_err(|_| anyhow::anyhow!("Harness path occupied during setup"))?;
    factory_platform::sync_dir(path)?;
    Ok(())
}
pub async fn prepare(
    j: &Journal,
    record: &mut crate::journal::Record,
    args: &Args,
    startup: &crate::startup::Updates,
) -> CommandOutput {
    if factory_protocol::directs::uses_checkout(&record.command) {
        let existing = (|| {
            let workspace = workspace::chat_workspace(&record.command)?;
            if args.managed_opencode.is_some() {
                crate::managed_opencode::validate_workspace(Path::new(&workspace.path))?;
            }
            Ok::<_, anyhow::Error>(workspace)
        })();
        return match existing {
            Ok(workspace) => CommandOutput::Workspace { workspace },
            Err(error) => CommandOutput::WorkspaceError {
                workspace_error: error.to_string().chars().take(240).collect(),
            },
        };
    }
    if let Some(spec) = record.command.workspace_spec.as_ref()
        .filter(|s| s.branch == factory_protocol::releases::AGENT_WORKSPACE) {
        return match tokio::task::block_in_place(|| crate::releases::agent_workspace(spec)) {
            Ok(mut workspace) => {
                workspace.branch = spec.branch.clone(); // receipt identifies the preparation mode
                CommandOutput::Workspace { workspace }
            }
            Err(error) => {
                eprintln!("Release Agent checkout preparation for {} failed: {error:#}", record.command.id);
                CommandOutput::WorkspaceError { workspace_error: factory_protocol::releases::AGENT_CHECKOUT_UNAVAILABLE.into() }
            }
        };
    }
    if let Some(spec) = record.command.workspace_spec.as_ref().filter(|spec| spec.setup.as_ref()
        .is_some_and(|setup| setup.repository_source == CHECKPOINT_RETURN))
    {
        let result = tokio::task::block_in_place(|| {
            crate::publication::return_checkpoint(
                args.workspace_root.as_deref().context("Workspace root missing")?, spec,
            )
        });
        return match result {
            Ok(workspace) => CommandOutput::Workspace { workspace },
            Err(error) => CommandOutput::WorkspaceError { workspace_error: error.to_string().chars().take(240).collect() },
        };
    }
    if let Err(e) = crate::managed::ensure_repository_with_startup(j, record, args, startup).await {
        return CommandOutput::WorkspaceError {
            workspace_error: e.to_string().chars().take(240).collect(),
        };
    }
    let c = &record.command;
    let output = tokio::task::block_in_place(|| {
        workspace::prepare_with_startup(
            j,
            c,
            args.repositories.as_deref(),
            args.workspace_root
                .as_deref()
                .expect("workspace root initialized"),
            || startup.show("worktree", ""),
        )
    });
    let CommandOutput::Workspace { workspace } = &output else {
        return output;
    };
    if args.managed_opencode.is_some() {
        if let Err(e) = tokio::task::block_in_place(|| crate::managed_opencode::validate_workspace(Path::new(&workspace.path))) {
            return CommandOutput::WorkspaceError { workspace_error: e.to_string().chars().take(240).collect() };
        }
    }
    let Some(s) = c.workspace_spec.as_ref().and_then(|s| s.setup.as_ref()) else {
        return output;
    };
    let checked = async {
        if let Some(config) = &s.harness {
            startup.show("harness", "");
            tokio::task::block_in_place(|| {
                let path = Path::new(&workspace.path);
                if args.managed_opencode.is_some() {
                    crate::managed_opencode::validate_config(Path::new("Factory-Harness"), config)?;
                }
                harness(path, config)
            })?;
        } else {
            for relative in ["opencode.json","opencode.jsonc",".opencode"] {
                if !s.repository_path.is_empty() && fs::symlink_metadata(Path::new(&s.repository_path).join(relative)).is_ok() {
                    ensure!(fs::symlink_metadata(Path::new(&workspace.path).join(relative)).is_ok(),"Project harness is absent from the checkout; commit its config or provide harness JSON in the wizard");
                }
            }
        }
        let path = args
            .opencode_registration
            .as_ref()
            .context("OpenCode registration missing")?;
        // A Direct checks the effective OpenCode registration immediately before
        // starting its agent, not again in this independent Git command.
        if startup.enabled() { return Ok(()); }
        let status = async {
            match factory_opencode::OpenCodeClient::from_registration(path) {
                Ok(client) => client.status().await,
                Err(_) => OpenCodeStatus::Unavailable,
            }
        }.await;
        if let OpenCodeStatus::Unsupported { version } = &status {
            anyhow::bail!("OpenCode {version} wird nicht unterstützt; benötigt wird OpenCode V2 ab 2.0.27. Der Dienst wurde nicht verändert.");
        }
        ensure!(
            matches!(status, OpenCodeStatus::Ready { .. }),
            "OpenCode nicht erreichbar oder inkompatibel; benötigt wird OpenCode V2 ab 2.0.27"
        );
        Ok::<_, anyhow::Error>(())
    }
    .await;
    match checked {
        Ok(()) => output,
        Err(e) => CommandOutput::WorkspaceError {
            workspace_error: e.to_string().chars().take(240).collect(),
        },
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(flavor = "multi_thread")]
    async fn chat_opens_existing_dirty_directory_without_git_preparation_or_artifacts() {
        use clap::Parser;
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let checkout = dir.path().join("checkout");
        fs::create_dir(&checkout).unwrap();
        // An intentionally unreadable Git repository would fail any implicit
        // Git probe. Chat binding only needs the existing directory.
        fs::write(checkout.join(".git"), "do not inspect or rewrite this Git state").unwrap();
        fs::write(checkout.join("dirty.txt"), "uncommitted work").unwrap();
        fs::write(checkout.join("opencode.json"), "{}").unwrap();
        let runner = RunnerId::new();
        let journal = Journal::open(&dir.path().join("journal"), "http://127.0.0.1:1", runner).unwrap();
        let mut record = journal.receive(serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
            "kind":"prepare_workspace","state":"accepted","created_unix_ms":1,
            "workspace_spec":{"project_id":ProjectId::new(),"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,
                "base_branch":"not-the-current-branch","setup":{"runner_id":runner,
                    "repository_source":"","repository_path":checkout,"service_registration":""}}
        })).unwrap()).unwrap();
        let root = dir.path().join("must-not-be-created");
        let args = Args::try_parse_from(["factory-runner","--id",&runner.to_string(),"--name","test",
            "--workspace-root",root.to_str().unwrap()]).unwrap();
        let output = prepare(&journal, &mut record, &args, &crate::startup::Updates::default()).await;
        let CommandOutput::Workspace { workspace } = output else { panic!("{output:?}"); };
        assert_eq!(Path::new(&workspace.path).canonicalize().unwrap(), checkout.canonicalize().unwrap());
        assert!(workspace.base_commit.is_empty(), "Chat does not inspect or pin HEAD");
        assert!(!root.exists());
        assert!(!workspace::has_plan(&journal, &record.command).unwrap(), "Chat creates no worktree plan");
        let mut command = record.command.clone();
        command.id = CommandId::new();
        command.kind = CommandKind::RunAgent;
        command.agent_spec = Some(serde_json::from_value(json!({
            "role":factory_protocol::directs::ROLE,"prompt":"hello","profile":ExecutionProfile::default()
        })).unwrap());
        record = journal.receive(command).unwrap();
        assert_eq!(crate::publication::execution_workspace(&journal, &record, &args, true).unwrap(), workspace);
        assert!(record.checkpoint.is_none());
        assert!(record.publication_notice.is_none());
        assert_eq!(fs::read_to_string(checkout.join(".git")).unwrap(), "do not inspect or rewrite this Git state");
        assert_eq!(fs::read_to_string(checkout.join("dirty.txt")).unwrap(), "uncommitted work");
        assert_eq!(fs::read_to_string(checkout.join("opencode.json")).unwrap(), "{}");
        // Even a historical Runner-managed folder must no longer impose main
        // branch admission. It is just an existing directory, never Git work.
        let old_main = dir.path().join(".project-main").join("project");
        fs::create_dir_all(&old_main).unwrap();
        fs::write(old_main.join(".git"), "not a readable Git repository").unwrap();
        let mut historical = record.command.clone();
        historical.workspace_spec.as_mut().unwrap().setup.as_mut().unwrap().repository_path =
            old_main.to_str().unwrap().into();
        assert!(workspace::chat_workspace(&historical).is_ok(), "The current branch is not a Chat prerequisite");
        record.agent = Some(serde_json::from_value(json!({
            "workspace":{"path":dir.path().join("factory-old-chat"),"branch":"factory/old-chat","base_commit":"old"},
            "endpoint":"http://127.0.0.1:1",
            "session_attempted":true,"prompt_attempted":true
        })).unwrap());
        record.reported = true;
        journal.save(&record).unwrap();
        let mut next = record.command.clone();
        next.id = CommandId::new();
        next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id:record.command.id, previous_command_id:record.command.id,
        });
        assert_eq!(workspace::chat_workspace(&next).unwrap(), workspace,
            "A historical Factory execution must not override the project checkout");
        let current_checkout = dir.path().join("current-checkout");
        fs::create_dir(&current_checkout).unwrap();
        next.workspace_spec.as_mut().unwrap().setup.as_mut().unwrap().repository_path = current_checkout.to_str().unwrap().into();
        // Continuations use current project configuration, never a predecessor's
        // directory, Git branch or workspace plan.
        fs::write(checkout.join(".git"), "user explicitly changed the branch").unwrap();
        let current = workspace::chat_workspace(&next).unwrap();
        assert_eq!(Path::new(&current.path).canonicalize().unwrap(), current_checkout.canonicalize().unwrap());
        assert_eq!(current.branch, factory_protocol::directs::CHECKOUT_WORKSPACE);
        assert!(current.base_commit.is_empty());
        next.workspace_spec.as_mut().unwrap().branch = "factory/old-chat".into();
        assert!(workspace::chat_workspace(&next).is_err(), "Chat cannot fall back to a Factory workspace");
        assert!(!record.archive.finished);
        assert!(!journal.has_conversation_archive(record.command.id));
        fs::remove_dir_all(&checkout).unwrap();
        assert!(workspace::chat_workspace(&record.command).is_err(), "Missing directory is not recreated");
        assert!(!root.exists());
    }

    #[test]
    fn harness_replay_never_overwrites_existing_configuration_or_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let config = serde_json::json!({"mcp":{"servers":{}},"instructions":["RULES.md"]});
        harness(dir.path(), &config).unwrap();
        harness(dir.path(), &config).unwrap();
        fs::write(dir.path().join("opencode.json"), "user changes").unwrap();
        assert!(harness(dir.path(), &config).is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join("opencode.json")).unwrap(),
            "user changes"
        );
        let second = tempfile::tempdir().unwrap();
        fs::write(second.path().join("opencode.jsonc"), "{}").unwrap();
        assert!(harness(second.path(), &config).is_err());
        let third = tempfile::tempdir().unwrap();
        crate::test_symlink_file(
            dir.path().join("opencode.json"),
            third.path().join("opencode.json"),
        )
        .unwrap();
        assert!(harness(third.path(), &config).is_err());
    }
}
