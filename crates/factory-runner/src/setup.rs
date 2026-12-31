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
            ensure!(
                args.managed_opencode.is_none(),
                "Externe OpenCode-Registrierung ist auf diesem verwalteten Runner nicht erlaubt"
            );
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
pub(crate) fn workspace_error(reason: String) -> CommandOutput {
    let line = reason.replace(char::is_control, " ");
    CommandOutput::WorkspaceError {
        workspace_error: crate::health::bounded(line, 240),
    }
}

pub async fn prepare(
    j: &Journal,
    record: &mut crate::journal::Record,
    args: &Args,
    startup: &crate::startup::Updates,
    factory: Option<(&factory_protocol::client::FactoryClient, RegistrationId)>,
) -> Result<CommandOutput> {
    // Both initial preparation and recovery must materialize the pinned base
    // before resolving the repository. Chats own their independent main checkout.
    if let Some((client, registration)) =
        factory.filter(|_| !factory_protocol::directs::uses_checkout(&record.command))
    {
        crate::project_sync::fetch_workspace_base(
            client,
            record.command.runner_id,
            registration,
            &record.command,
            args.workspace_root
                .as_deref()
                .context("Workspace root missing")?,
        )
        .await?;
    }
    let result = prepare_local(j, record, args, startup).await;
    Ok(match result {
        CommandOutput::WorkspaceError {
            workspace_error: reason,
        } if record.command.kind == CommandKind::PrepareWorkspace => workspace_error(reason),
        other => other,
    })
}

async fn prepare_local(
    j: &Journal,
    record: &mut crate::journal::Record,
    args: &Args,
    startup: &crate::startup::Updates,
) -> CommandOutput {
    if factory_protocol::directs::uses_checkout(&record.command) {
        let existing = (|| {
            let workspace = workspace::chat_workspace(
                j,
                &record.command,
                args.workspace_root
                    .as_deref()
                    .context("Workspace root missing")?,
            )?;
            if args.managed_opencode.is_some() {
                crate::managed_opencode::validate_workspace(Path::new(&workspace.path))?;
            }
            Ok::<_, anyhow::Error>(workspace)
        })();
        return match existing {
            Ok(workspace) => CommandOutput::Workspace { workspace },
            Err(error) => CommandOutput::WorkspaceError {
                workspace_error: error.to_string(),
            },
        };
    }
    if let Some(spec) = record
        .command
        .workspace_spec
        .as_ref()
        .filter(|s| s.branch == factory_protocol::releases::AGENT_WORKSPACE)
    {
        return match tokio::task::block_in_place(|| crate::releases::agent_workspace(spec)) {
            Ok(mut workspace) => {
                workspace.branch = spec.branch.clone(); // receipt identifies the preparation mode
                CommandOutput::Workspace { workspace }
            }
            Err(error) => {
                eprintln!(
                    "Release Agent checkout preparation for {} failed: {error:#}",
                    record.command.id
                );
                CommandOutput::WorkspaceError {
                    workspace_error: factory_protocol::releases::AGENT_CHECKOUT_UNAVAILABLE.into(),
                }
            }
        };
    }
    if let Some(spec) = record.command.workspace_spec.as_ref().filter(|spec| {
        spec.setup
            .as_ref()
            .is_some_and(|setup| setup.repository_source == CHECKPOINT_RETURN)
    }) {
        let result = tokio::task::block_in_place(|| {
            crate::publication::return_checkpoint(
                args.workspace_root
                    .as_deref()
                    .context("Workspace root missing")?,
                spec,
            )
        });
        return match result {
            Ok(workspace) => CommandOutput::Workspace { workspace },
            Err(error) => CommandOutput::WorkspaceError {
                workspace_error: error.to_string(),
            },
        };
    }
    if let Err(e) = crate::managed::ensure_repository_with_startup(j, record, args, startup).await {
        return CommandOutput::WorkspaceError {
            workspace_error: format!("{e:#}"),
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
        if let Err(e) = tokio::task::block_in_place(|| {
            crate::managed_opencode::validate_workspace(Path::new(&workspace.path))
        }) {
            return CommandOutput::WorkspaceError {
                workspace_error: e.to_string(),
            };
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
        // Recovery is called from agent startup after the registration check.
        if c.kind == CommandKind::RunAgent { return Ok(()); }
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
            anyhow::bail!(factory_opencode::upgrade_required(version));
        }
        ensure!(
            matches!(status, OpenCodeStatus::Ready { .. }),
            "OpenCode nicht erreichbar; benötigt wird OpenCode V2 ab {}", factory_opencode::distribution::VERSION
        );
        Ok::<_, anyhow::Error>(())
    }
    .await;
    match checked {
        Ok(()) => output,
        Err(e) => CommandOutput::WorkspaceError {
            workspace_error: e.to_string(),
        },
    }
}
#[cfg(test)]
#[path = "../tests/unit/setup/tests.rs"]
mod tests;
