use crate::{journal::Journal, Args};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{
    client::FactoryClient,
    directs::{DirectWorktreeDiscard, ROLE},
};

pub(crate) async fn step(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
) -> Result<crate::maintenance_queues::Step> {
    let Some(job) = client.pending_direct_discard(args.id, registration).await? else {
        return Ok(crate::maintenance_queues::Step::Empty);
    };
    let Some(_claim) = journal.claim_record(job.prepare_id)? else {
        return Ok(crate::maintenance_queues::Step::Busy);
    };
    let outcome = discard(client, journal, args, registration, &job).await;
    ensure!(
        client
            .report_direct_discard(args.id, registration, job.request_id, outcome.is_ok())
            .await?,
        "Missing Direct discard receipt"
    );
    outcome.map(|_| crate::maintenance_queues::Step::Completed)
}

async fn discard(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    job: &DirectWorktreeDiscard,
) -> Result<()> {
    let mut prepare = tokio::task::block_in_place(|| journal.record(job.prepare_id))?
        .context("Direct worktree is not journaled")?;
    let Some(CommandOutput::Workspace { workspace }) = prepare.result.clone() else {
        anyhow::bail!("Direct worktree preparation not confirmed")
    };
    let last = tokio::task::block_in_place(|| journal.record(job.last_command_id))?
        .context("Direct turn is not journaled")?;
    ensure!(
        prepare.reported
            && last.reported
            && !prepare.recovery_required
            && !last.recovery_required
            && prepare.command.kind == CommandKind::PrepareWorkspace
            && prepare.command.runner_id == args.id
            && last.command.runner_id == args.id
            && last.command.stream_id == prepare.command.stream_id
            && last.command.ownership_epoch == prepare.command.ownership_epoch
            && (last.command.id == prepare.command.id
                || (last
                    .command
                    .agent_spec
                    .as_ref()
                    .is_some_and(|s| s.role == ROLE)
                    && last.archive.finished
                    && last.archive.blobs.iter().all(|b| b.offset == b.file.bytes))),
        "Direct execution or archive receipt differs from discard order"
    );
    if last.command.id != prepare.command.id {
        let effective = crate::setup::effective(args, &last.command)?;
        let execution = last
            .agent
            .as_ref()
            .context("Direct execution is not journaled")?;
        let api = OpenCodeClient::from_registration(
            effective
                .opencode_registration
                .as_ref()
                .context("Missing Direct OpenCode registration")?,
        )?;
        ensure!(
            execution.runtime.is_none()
                && execution.endpoint == api.endpoint()
                && execution.workspace == workspace,
            "Direct runtime or worktree binding changed"
        );
        crate::archive::delete_final_children(
            client,
            &api,
            journal,
            &last,
            &effective,
            registration,
        )
        .await?;
    }
    if !job.remove_worktree {
        return Ok(());
    }
    let effective = crate::setup::effective(args, &prepare.command)?;
    let root = effective
        .workspace_root
        .as_deref()
        .context("Worktree root missing")?;
    let verified = prepare.draft_reset_verified == Some(job.request_id);
    ensure!(
        verified || prepare.draft_reset_verified.is_none(),
        "Direct discard receipt changed"
    );
    tokio::task::block_in_place(|| {
        crate::workspace::discard(journal, &prepare.command, &workspace, root, verified, false)?;
        if std::path::Path::new(&workspace.path).try_exists()? {
            crate::publication::verify_direct_discard_tree(
                journal,
                last.command.id,
                &workspace,
                root,
            )?;
        }
        prepare.draft_reset_verified = Some(job.request_id);
        journal.save(&prepare)?;
        crate::workspace::discard(journal, &prepare.command, &workspace, root, true, true)
    })
}
