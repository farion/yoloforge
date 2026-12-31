//! Explicit reviewed-result publication. External writes are journaled before dispatch.
//! An uncertain PR creation is reconciled by identity, never blindly repeated.
use crate::{
    workspace::{git, git_network},
    Args,
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_protocol::client::FactoryClient;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::OpenOptions,
    path::{Path, PathBuf},
};
#[path = "hosting_receipts.rs"]
pub(crate) mod receipts;
#[cfg(test)]
#[path = "../tests/unit/hosting_receipts_tests.rs"]
mod receipts_tests;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Provider {
    Github,
    Forgejo,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    provider: Provider,
    api_url: String,
    repository: String,
    git_remote: String,
    token_file: PathBuf,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Destination {
    provider: Provider,
    api_url: String,
    repository: String,
    git_remote: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    server: String,
    runner: RunnerId,
    review: CommandId,
    destination: Destination,
    repository: PathBuf,
    base: String,
    commit: String,
    head: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    request_id: RequestId,
    identity: Identity,
    push_attempted: bool,
    #[serde(default)]
    push_connection_failed: bool,
    create_attempted: bool,
    url: Option<String>,
}
fn validate(config: &Config) -> Result<Destination> {
    let url = reqwest::Url::parse(&config.api_url)?;
    ensure!(
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Hosting API requires a credential-free HTTPS URL"
    );
    let parts = config.repository.split('/').collect::<Vec<_>>();
    ensure!(
        parts.len() == 2
            && parts.iter().all(|p| !p.is_empty()
                && !matches!(*p, "." | "..")
                && p.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))),
        "Repository must be owner/name"
    );
    let expected_host = if url.host_str() == Some("api.github.com") {
        "github.com"
    } else {
        url.host_str().unwrap()
    };
    // Both Git and hosting API must address the same host and repository.
    let (host, path) =
        if config.git_remote.starts_with("https://") || config.git_remote.starts_with("ssh://") {
            let remote = reqwest::Url::parse(&config.git_remote)?;
            ensure!(
                remote.password().is_none()
                    && remote.query().is_none()
                    && remote.fragment().is_none()
                    && (remote.scheme() == "ssh" || remote.username().is_empty()),
                "Git URL must not contain credentials"
            );
            (
                remote.host_str().context("Git host missing")?.to_string(),
                remote.path().trim_start_matches('/').to_string(),
            )
        } else {
            let (host, path) = config
                .git_remote
                .split_once(':')
                .context("Use an explicit SSH or HTTPS Git remote URL")?;
            ensure!(
                host.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-@".contains(&c)),
                "Invalid SSH Git remote host"
            );
            (
                host.rsplit('@').next().unwrap_or(host).to_string(),
                path.into(),
            )
        };
    ensure!(
        !config.git_remote.starts_with('-')
            && !config.git_remote.chars().any(|c| c.is_control())
            && host == expected_host
            && path.strip_suffix(".git").unwrap_or(&path) == config.repository,
        "Git remote differs from hosting API repository"
    );
    Ok(Destination {
        provider: config.provider.clone(),
        api_url: config.api_url.trim_end_matches('/').into(),
        repository: config.repository.clone(),
        git_remote: config.git_remote.clone(),
    })
}
fn store(db: &rusqlite::Connection, receipt: &Receipt) -> Result<()> {
    receipts::save(db, receipt)
}
fn branch_tip(identity: &Identity) -> Result<Option<String>> {
    let reference = format!("refs/heads/{}", identity.head);
    let output = git_network(
        &identity.repository,
        &[
            "ls-remote",
            "--refs",
            "--",
            &identity.destination.git_remote,
            &reference,
        ],
    )?;
    let rows = output.lines().collect::<Vec<_>>();
    ensure!(rows.len() <= 1, "Ambiguous hosted branch");
    rows.first()
        .map(|row| {
            let (hash, name) = row
                .split_once('\t')
                .context("Invalid Git remote response")?;
            ensure!(name == reference, "Unexpected remote ref");
            Ok(hash.into())
        })
        .transpose()
}
fn push(path: &rusqlite::Connection, receipt: &mut Receipt) -> Result<()> {
    if let Some(commit) = branch_tip(&receipt.identity)? {
        ensure!(
            commit == receipt.identity.commit,
            "Publication branch changed remotely; refusing to overwrite it"
        );
        return Ok(());
    }
    ensure!(
        !receipt.push_attempted || receipt.push_connection_failed,
        "Publication branch has no safe retry receipt; inspect remote and access before pushing"
    );
    receipt.push_attempted = true;
    receipt.push_connection_failed = false;
    store(path, receipt)?;
    let i = &receipt.identity;
    // An absent-ref lease prevents racing another writer. No target-branch update.
    if let Err(error) = git_network(
        &i.repository,
        &[
            "push",
            &format!("--force-with-lease=refs/heads/{}:", i.head),
            "--",
            &i.destination.git_remote,
            &format!("{}:refs/heads/{}", i.commit, i.head),
        ],
    ) {
        receipt.push_connection_failed = error
            .downcast_ref::<crate::workspace::GitNetworkFailure>()
            == Some(&crate::workspace::GitNetworkFailure::Connection);
        store(path, receipt)?;
        return Err(error);
    }
    ensure!(
        branch_tip(i)?.as_deref() == Some(i.commit.as_str()),
        "Remote publication not confirmed"
    );
    Ok(())
}
fn marker(i: &Identity) -> String {
    format!("<!-- yoloforge-review:{} commit:{} -->", i.review, i.commit)
}
fn match_pull(i: &Identity, value: &Value) -> Result<Option<String>> {
    if value["head"]["ref"] != i.head || value["base"]["ref"] != i.base {
        return Ok(None);
    }
    ensure!(
        value["body"]
            .as_str()
            .is_some_and(|b| b.contains(&marker(i))),
        "Existing pull request has different publication provenance"
    );
    ensure!(
        value["head"]["sha"] == i.commit
            && value["head"]["repo"]["full_name"] == i.destination.repository,
        "Pull request head no longer matches reviewed candidate"
    );
    let raw = value["html_url"]
        .as_str()
        .context("Pull request URL missing")?;
    let url = reqwest::Url::parse(raw)?;
    let api = reqwest::Url::parse(&i.destination.api_url)?;
    let host = if api.host_str() == Some("api.github.com") {
        Some("github.com")
    } else {
        api.host_str()
    };
    ensure!(
        url.scheme() == api.scheme()
            && url.host_str() == host
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url
                .path()
                .starts_with(&format!("/{}/pull", i.destination.repository)),
        "Unexpected pull request URL"
    );
    Ok(Some(raw.into()))
}
async fn decode(mut response: reqwest::Response) -> Result<Value> {
    ensure!(
        response.status().is_success(),
        "Hosting API returned HTTP {}",
        response.status().as_u16()
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= 2 * 1024 * 1024,
            "Hosting response too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&bytes)?)
}
async fn lookup(client: &reqwest::Client, token: &str, i: &Identity) -> Result<Option<String>> {
    let endpoint = format!(
        "{}/repos/{}/pulls",
        i.destination.api_url, i.destination.repository
    );
    for page in 1..=100 {
        let mut request = client
            .get(&endpoint)
            .bearer_auth(token)
            .query(&[("state", "all"), ("page", &page.to_string())]);
        request = match i.destination.provider {
            Provider::Github => request.query(&[
                ("per_page", "100"),
                (
                    "head",
                    &format!(
                        "{}:{}",
                        i.destination.repository.split('/').next().unwrap(),
                        i.head
                    ),
                ),
                ("base", &i.base),
            ]),
            Provider::Forgejo => request.query(&[("limit", "100")]),
        };
        let value = decode(request.send().await?).await?;
        let pulls = value.as_array().context("Invalid pull request list")?;
        let mut found = None;
        for pull in pulls {
            if let Some(url) = match_pull(i, pull)? {
                ensure!(found.is_none(), "Multiple matching pull requests");
                found = Some(url);
            }
        }
        if found.is_some() {
            return Ok(found);
        }
        if pulls.len() < 100 {
            return Ok(None);
        }
    }
    anyhow::bail!("Pull request search exceeded page limit; publication remains unconfirmed")
}
async fn publish_pull(
    client: &reqwest::Client,
    token: &str,
    path: &rusqlite::Connection,
    receipt: &mut Receipt,
) -> Result<String> {
    if let Some(url) = &receipt.url {
        return Ok(url.clone());
    }
    if let Some(url) = lookup(client, token, &receipt.identity).await? {
        receipt.url = Some(url.clone());
        store(path, receipt)?;
        return Ok(url);
    }
    ensure!(!receipt.create_attempted,"Previous PR creation is uncertain. No matching PR found; refusing a duplicate POST. Inspect the hosting provider before manual recovery.");
    receipt.create_attempted = true;
    store(path, receipt)?;
    let i = &receipt.identity;
    let response=client.post(format!("{}/repos/{}/pulls",i.destination.api_url,i.destination.repository)).bearer_auth(token).json(&json!({"title":format!("YoloForge review {}",i.review),"head":i.head,"base":i.base,"body":format!("Reviewed candidate `{}`.\n\n{}",i.commit,marker(i))})).send().await?;
    let value = decode(response).await?;
    let url = match_pull(i, &value)?.context("Created pull request identity differs")?;
    receipt.url = Some(url.clone());
    store(path, receipt)?;
    Ok(url)
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ReviewEvidence {
    pub(crate) job: ReviewJob,
    pub(crate) repository: PathBuf,
    pub(crate) exit: Option<i32>,
    pub(crate) removed: Option<RemovalProof>,
}

impl ReviewEvidence {
    fn hosting_source(&self) -> Result<(PathBuf, String)> {
        ensure!(
            self.removed.is_some() && self.exit == Some(0),
            "Review tests not confirmed"
        );
        let ReviewJob::Review { target_branch, .. } = &self.job else {
            anyhow::bail!("Not a review candidate");
        };
        Ok((self.repository.clone(), target_branch.clone()))
    }
}

pub async fn publish(args: &Args, client: &FactoryClient, id: CommandId) -> Result<()> {
    publish_pinned(args, client, id, None).await
}
async fn publish_pinned(
    args: &Args,
    client: &FactoryClient,
    id: CommandId,
    pinned: Option<&Destination>,
) -> Result<()> {
    let config: Config = serde_json::from_slice(&std::fs::read(
        args.hosting_config
            .as_ref()
            .context("Hosting configuration missing")?,
    )?)?;
    let destination = validate(&config)?;
    ensure!(
        pinned.is_none_or(|expected| expected == &destination),
        "Hosting destination changed before publication"
    );
    let journal = args
        .journal
        .clone()
        .unwrap_or_else(|| PathBuf::from(format!(".factory-data/runner-{}.sqlite3", args.id)));
    let record = crate::attach::read_record(&journal, &args.server, args.id, id)?;
    ensure!(
        !record.recovery_required,
        "Review journal requires recovery"
    );
    let ctx = client.command_execution_context(id).await?;
    let current = &ctx.command;
    ensure!(
        current.kind == CommandKind::ReviewCheckpoint
            && current.state == CommandState::Succeeded
            && current.result == record.result,
        "Only a centrally confirmed successful review can be published"
    );
    let owner = &ctx.stream;
    ensure!(
        owner.runner_id == args.id
            && current.runner_id == args.id
            && owner.ownership_epoch == current.ownership_epoch
            && current.ownership_epoch == record.command.ownership_epoch,
        "Review ownership changed"
    );
    let Some(CommandOutput::Review { review }) = &record.result else {
        anyhow::bail!("Review result missing");
    };
    ensure!(review.test_exit_code == 0, "Review tests failed");
    let (repository, base) = record
        .review
        .as_ref()
        .context("Local review evidence missing")?
        .hosting_source()?;
    let identity = Identity {
        server: args.server.trim_end_matches('/').into(),
        runner: args.id,
        review: id,
        destination,
        repository,
        base,
        commit: review.candidate_commit.clone(),
        head: format!("yoloforge/review-{id}"),
    };
    ensure!(
        git(
            &identity.repository,
            &[
                "rev-parse",
                "--verify",
                &format!("{}^{{commit}}", identity.commit)
            ]
        )?
        .trim()
            == identity.commit,
        "Reviewed candidate missing locally"
    );
    let directory = journal.parent().unwrap_or(Path::new(".")).join("hosting");
    std::fs::create_dir_all(&directory)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join(format!("{id}.lock")))?;
    lock.try_lock_exclusive()
        .context("This review publication is already running")?;
    let path = receipts::open(&journal, &args.server, args.id)?;
    let mut receipt = match receipts::load(&path, id)? {
        Some(receipt) => receipt,
        None => {
            match std::fs::symlink_metadata(directory.join(format!("{id}.json"))) {
                Err(e) if e.kind()==std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
                Ok(_) => anyhow::bail!("Unmigrated hosting receipt exists; restore and migrate its original Runner journal before publication"),
            }
            Receipt {
                request_id: RequestId::new(),
                identity: identity.clone(),
                push_attempted: false,
                push_connection_failed: false,
                create_attempted: false,
                url: None,
            }
        }
    };
    ensure!(
        receipt.identity == identity,
        "Publication destination or review changed; refusing to retarget journaled writes"
    );
    store(&path, &receipt)?;
    if let Some(url) = &receipt.url {
        report(client, &receipt, current.ownership_epoch).await?;
        println!("{url}");
        return Ok(());
    }
    let token =
        std::fs::read_to_string(config.token_file).context("Hosting token file not readable")?;
    let token = token.trim();
    ensure!(
        !token.is_empty() && !token.chars().any(|c| c.is_control()),
        "Invalid hosting token file"
    );
    let http = reqwest::Client::builder()
        .user_agent("YoloForge")
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    tokio::task::block_in_place(|| push(&path, &mut receipt))?;
    let url = publish_pull(&http, token, &path, &mut receipt).await?;
    report(client, &receipt, current.ownership_epoch).await?;
    println!("{url}");
    Ok(())
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/hosting/support/candidates.rs"
));

/// Separate helper lifecycle: Git/API latency cannot interrupt execution heartbeats.
/// Per-review receipts are the durable deduplication source; retries only reconcile
/// uncertain PR creation and never issue a second creation POST.
pub async fn watch(args: &Args, client: &FactoryClient, project: ProjectId) -> Result<()> {
    let config: Config = serde_json::from_slice(&std::fs::read(
        args.hosting_config
            .as_ref()
            .context("Hosting configuration missing")?,
    )?)?;
    let pinned = validate(&config)?;
    let mut completed = std::collections::BTreeSet::new();
    let mut retry_at = std::collections::BTreeMap::new();
    loop {
        let current: Config =
            serde_json::from_slice(&std::fs::read(args.hosting_config.as_ref().unwrap())?)?;
        ensure!(
            validate(&current)? == pinned,
            "Hosting destination changed; restart helper explicitly to select a new destination"
        );
        if let Ok(ids) = client.hosting_candidates(project, args.id).await {
            for id in ids {
                if completed.contains(&id)
                    || retry_at
                        .get(&id)
                        .is_some_and(|t| std::time::Instant::now() < *t)
                {
                    continue;
                }
                match publish_pinned(args, client, id, Some(&pinned)).await {
                    Ok(()) => {
                        completed.insert(id);
                        retry_at.remove(&id);
                    }
                    Err(_) => {
                        eprintln!("Publication {id} deferred; inspect review evidence, hosting receipt and configured credentials. Retrying reconciliation in 120 seconds.");
                        retry_at.insert(
                            id,
                            std::time::Instant::now() + std::time::Duration::from_secs(120),
                        );
                    }
                }
                break;
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
}
async fn report(client: &FactoryClient, receipt: &Receipt, ownership_epoch: u64) -> Result<()> {
    let i = &receipt.identity;
    client
        .report_hosted_review(
            i.review,
            &factory_protocol::ReportHostedReview {
                request_id: receipt.request_id,
                ownership_epoch,
                result: HostedReview {
                    review_command: i.review,
                    candidate_commit: i.commit.clone(),
                    target_branch: i.base.clone(),
                    publication_branch: i.head.clone(),
                    repository: i.destination.repository.clone(),
                    url: receipt.url.clone().context("Hosting URL missing")?,
                },
            },
        )
        .await?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/hosting/tests.rs"]
mod tests;
