//! Execute only the typed plan against the user-selected local project checkout.
use crate::{
    journal::{Journal, Record},
    publication,
    workspace::{git, git_network, GitNetworkFailure},
};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

/// Write-ahead receipt: retries keep the exact commit, tag and destination.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Execution {
    pub(crate) spec: WorkspaceSpec,
    pub(crate) path: std::path::PathBuf,
    pub(crate) before: String,
    pub(crate) commit: Option<String>,
    pub(crate) tag: Option<String>,
    pub(crate) push: Option<(String, String)>,
    pub(crate) push_url: Option<String>,
    pub(crate) expected: Option<String>,
    #[serde(default)]
    pub(crate) publication: PushState,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) enum PushState {
    #[default]
    Unknown,
    Fresh,
    Retryable {
        baseline: Option<String>,
    },
    Blocked,
}

fn remote_refs(
    path: &Path,
    url: &str,
    branch: &str,
    tag: Option<&str>,
) -> Result<(Option<String>, Option<String>)> {
    let mut args = vec![
        "-c",
        "protocol.allow=never",
        "-c",
        "protocol.ssh.allow=always",
        "-c",
        "protocol.https.allow=always",
        "ls-remote",
        "--refs",
        "--",
        url,
        branch,
    ];
    args.extend(tag);
    let mut refs = (None, None);
    for line in git_network(path, &args)?.lines() {
        let (object, reference) = line.split_once('\t').context("Ungültige Remote-Antwort")?;
        ensure!(
            matches!(object.len(), 40 | 64) && object.bytes().all(|b| b.is_ascii_hexdigit()),
            "Ungültiger Remote-Commit"
        );
        let entry = if reference == branch {
            &mut refs.0
        } else if Some(reference) == tag {
            &mut refs.1
        } else {
            anyhow::bail!("Unerwartete Remote-Referenz")
        };
        ensure!(
            entry.replace(object.to_owned()).is_none(),
            "Mehrdeutige Remote-Referenz"
        );
    }
    Ok(refs)
}

fn publication_matches(
    observed: &(Option<String>, Option<String>),
    head: &str,
    has_tag: bool,
) -> bool {
    observed.0.as_deref() == Some(head) && (!has_tag || observed.1.as_deref() == Some(head))
}

fn push_baseline(
    state: &PushState,
    observed: &(Option<String>, Option<String>),
    head: &str,
    has_tag: bool,
) -> Result<bool> {
    if publication_matches(observed, head, has_tag) {
        return Ok(false);
    }
    ensure!(
        observed.1.is_none(),
        "Remote-Tag existiert bereits; kein Überschreiben"
    );
    match state {
        PushState::Fresh => Ok(true),
        PushState::Retryable { baseline } if baseline == &observed.0 => Ok(true),
        PushState::Retryable { .. } => {
            anyhow::bail!("Remote-Branch wurde verändert; kein erneuter Push")
        }
        _ => anyhow::bail!(
            "Kein sicher wiederholbarer Push belegt; Git-Remote und Schreibrechte prüfen"
        ),
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/target_git/support/uncertain_push_checks_both_exact_refs_and_only_retries_an_unchanged_baseline.rs"));

fn version(tag: &str) -> Option<([u64; 3], bool)> {
    let bare = tag.strip_prefix('v').unwrap_or(tag);
    let mut fields = bare.split('.');
    let mut parts = [0; 3];
    for part in &mut parts {
        let field = fields.next()?;
        if !field.bytes().all(|b| b.is_ascii_digit()) || (field.len() > 1 && field.starts_with('0'))
        {
            return None;
        }
        *part = field.parse().ok()?;
    }
    fields.next().is_none().then_some((parts, bare != tag))
}

fn next_tag(tags: &str, bump: &TargetTag) -> Result<String> {
    let field = match bump {
        TargetTag::Named { name } => return Ok(name.clone()),
        TargetTag::Major => 0,
        TargetTag::Minor => 1,
        TargetTag::Patch => 2,
    };
    let Some((mut parts, prefix)) = tags.lines().filter_map(version).max() else {
        return Ok("v0.1.0".into());
    };
    parts[field] = parts[field]
        .checked_add(1)
        .context("Versionsnummer zu groß")?;
    parts[field + 1..].fill(0);
    let [major, minor, patch] = parts;
    Ok(format!(
        "{}{major}.{minor}.{patch}",
        if prefix { "v" } else { "" }
    ))
}

fn target_head(path: &Path, branch: &str) -> Result<String> {
    ensure!(
        git(path, &["symbolic-ref", "HEAD"])? == branch,
        "Zielbranch ist nicht ausgecheckt"
    );
    git(path, &["rev-parse", "--verify", "HEAD"])
}

fn push_destination(
    path: &Path,
    spec: &WorkspaceSpec,
    plan: &TargetGitPlan,
    branch: &str,
) -> Result<(String, String)> {
    let (remote, dest) = match &plan.remote {
        Some(remote) => (remote.clone(), branch.to_string()),
        None => {
            let setting = |key| {
                git(
                    path,
                    &[
                        "config",
                        "--get-all",
                        &format!("branch.{}.{key}", spec.base_branch),
                    ],
                )
                .context("Kein eindeutiger Upstream für den Zielbranch konfiguriert")
            };
            (setting("remote")?, setting("merge")?)
        }
    };
    ensure!(
        remote != "." && git(path, &["remote"])?.lines().any(|name| name == remote),
        "Kein eindeutiger konfigurierter Push-Remote"
    );
    ensure!(dest.starts_with("refs/heads/"), "Upstream ist kein Branch");
    git(path, &["check-ref-format", &dest]).context("Ungültiger Push-Zielbranch")?;
    let urls = git(
        path,
        &["remote", "get-url", "--push", "--all", "--", &remote],
    )?;
    ensure!(
        !urls.is_empty() && urls.lines().count() == 1,
        "Remote hat kein eindeutiges Push-Ziel"
    );
    let mirror = git(
        path,
        &[
            "config",
            "--type=bool",
            "--default=false",
            "--get",
            &format!("remote.{remote}.mirror"),
        ],
    )?;
    ensure!(
        mirror == "false",
        "Mirror-Remotes sind für geplante Pushes nicht zulässig"
    );
    Ok((remote, dest))
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/target_git/support/execute_inner.rs"
));

fn execute_saved(
    spec: &WorkspaceSpec,
    intent_key: Option<&str>,
    expected: Option<&str>,
    steps: &mut Vec<String>,
    saved: &mut Option<Execution>,
    mut persist: impl FnMut(&Execution) -> Result<()>,
) -> Result<()> {
    let plan = spec
        .target_git
        .as_ref()
        .filter(|p| p.valid())
        .context("Ungültiger Git-Plan")?;
    let setup = spec
        .setup
        .as_ref()
        .filter(|s| s.has_local_target())
        .context("Lokaler Ziel-Checkout fehlt")?;
    let path = fs::canonicalize(&setup.repository_source).context("Projektordner fehlt")?;
    ensure!(
        fs::canonicalize(git(&path, &["rev-parse", "--show-toplevel"])?)
            .ok()
            .as_ref()
            == Some(&path),
        "Projektordner ist nicht die Wurzel eines Git-Checkouts"
    );
    let branch = format!("refs/heads/{}", spec.base_branch);
    git(&path, &["check-ref-format", &branch])?;
    let current = target_head(&path, &branch)?;
    if let Some(previous) = saved.as_ref() {
        ensure!(
            previous.spec == *spec
                && previous.path == path
                && previous.expected.as_deref() == expected,
            "Git-Recovery gehört zu einer anderen Projektkonfiguration"
        );
        ensure!(
            current == previous.before || previous.commit.as_deref() == Some(current.as_str()),
            "Zielbranch wurde seit dem Git-Auftrag verändert; keine automatische Wiederholung"
        );
        if let Some((remote, _)) = &previous.push {
            ensure!(
                Some(push_destination(&path, spec, plan, &branch)?) == previous.push
                    && Some(git(
                        &path,
                        &["remote", "get-url", "--push", "--all", "--", remote]
                    )?) == previous.push_url,
                "Push-Ziel wurde seit dem Git-Auftrag verändert; keine automatische Wiederholung"
            );
        }
    } else {
        if let Some(expected) = expected {
            ensure!(
                current == expected,
                "Zielbranch wurde seit der Übernahme verändert"
            );
        }
        // Check the push destination and tag before making staging/ref changes.
        let push = plan
            .push
            .then(|| push_destination(&path, spec, plan, &branch))
            .transpose()?;
        let tag = if let Some(bump) = &plan.tag {
            let tags = git(&path, &["tag", "--merged", &current, "--list"])?;
            let tag = format!("refs/tags/{}", next_tag(&tags, bump)?);
            git(&path, &["check-ref-format", &tag]).context("Ungültiger Tag-Name")?;
            ensure!(
                !git(&path, &["for-each-ref", "--format=%(refname)", &tag])?
                    .lines()
                    .any(|r| r == tag),
                "Tag existiert bereits und wird nicht überschrieben: {tag}"
            );
            Some(tag)
        } else {
            None
        };
        let initial = Execution {
            spec: spec.clone(),
            path: path.clone(),
            before: current.clone(),
            push_url: push
                .as_ref()
                .map(|(remote, _)| {
                    git(
                        &path,
                        &["remote", "get-url", "--push", "--all", "--", remote],
                    )
                })
                .transpose()?,
            commit: None,
            tag,
            push,
            expected: expected.map(str::to_string),
            publication: PushState::Fresh,
        };
        persist(&initial)?;
        *saved = Some(initial);
    }
    let receipt = saved.as_mut().context("Git-Ausführungsjournal fehlt")?;
    if receipt.commit.is_none() && plan.commit && expected.is_none() {
        for marker in [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-merge",
            "rebase-apply",
            "sequencer",
        ] {
            let marker = git(
                &path,
                &["rev-parse", "--path-format=absolute", "--git-path", marker],
            )?;
            ensure!(
                !Path::new(&marker).try_exists()?,
                "Im Ziel-Checkout läuft bereits eine Git-Operation"
            );
        }
        ensure!(
            git(&path, &["ls-files", "--unmerged"])?.is_empty(),
            "Im Ziel-Checkout bestehen ungelöste Git-Konflikte"
        );
        // A direct commit request covers the current project checkout, not
        // only an index that the user would have to prepare manually. Respect
        // ignore rules; never force-add generated files or private data.
        git(&path, &["add", "--all", "--", "."])
            .context("Änderungen im Ziel-Checkout konnten nicht gestagt werden")?;
        let tree = git(&path, &["write-tree"]).context("Änderungen sind nicht commitbar")?;
        if tree
            != git(
                &path,
                &["rev-parse", &format!("{}^{{tree}}", receipt.before)],
            )?
        {
            let message = plan
                .commit_message
                .as_deref()
                .unwrap_or("Commit project changes");
            let message = publication::intent_commit_message(message, intent_key);
            receipt.commit = Some(publication::commit_tree(
                &path,
                &path,
                &["commit-tree", &tree, "-p", &receipt.before, "-m", &message],
            )?);
        } else {
            receipt.commit = Some(receipt.before.clone());
        }
        // Persist the chosen object before updating the branch. A crash after
        // update-ref can then be reconciled without making a second commit.
        persist(receipt)?;
    }
    if receipt.commit.is_none() {
        receipt.commit = Some(receipt.before.clone());
        persist(receipt)?;
    }
    let committed = receipt.commit.clone().context("Git-Commit fehlt")?;
    let head = &committed;
    let current = target_head(&path, &branch)?;
    if current != *head {
        ensure!(
            current == receipt.before,
            "Zielbranch wurde inzwischen verändert"
        );
        git(
            &path,
            &[
                "update-ref",
                "-m",
                "YoloForge: commit project changes",
                &branch,
                head,
                &receipt.before,
            ],
        )?;
    }
    steps.push(
        if plan.commit && expected.is_none() && *head == receipt.before {
            format!("Keine offenen Änderungen; vorhandener Commit: {head}")
        } else {
            format!("Commit: {head}")
        },
    );
    if let Some(tag) = &receipt.tag {
        ensure!(
            target_head(&path, &branch)? == *head,
            "Zielbranch wurde inzwischen verändert"
        );
        let exists = git(&path, &["for-each-ref", "--format=%(objectname)", tag])?;
        if exists.is_empty() {
            git(&path, &["update-ref", tag, head, &"0".repeat(head.len())])
                .context("Tag konnte nicht sicher angelegt werden")?;
        } else {
            ensure!(
                exists == *head,
                "Geplanter Tag zeigt auf einen anderen Commit; kein Überschreiben"
            );
        }
        steps.push(format!("Tag: {}", tag.trim_start_matches("refs/tags/")));
    }
    if let Some((remote, dest)) = receipt.push.clone() {
        ensure!(
            target_head(&path, &branch)? == *head,
            "Zielbranch wurde inzwischen verändert"
        );
        let url = receipt
            .push_url
            .clone()
            .context("Push-Ziel fehlt im Journal")?;
        let tag = receipt.tag.clone();
        let branch_spec = format!("{head}:{dest}");
        for attempt in 0..2 {
            let observed = remote_refs(&path, &url, &dest, tag.as_deref())
                .context("Commit lokal gespeichert; Remote-Stand konnte nicht gelesen werden")?;
            if !push_baseline(&receipt.publication, &observed, head, tag.is_some())? {
                break;
            }
            if let Some(tip) = &observed.0 {
                git(&path, &["merge-base", "--is-ancestor", tip, head]).context(
                    "Remote-Commit ist kein nachgewiesener Vorgänger; Remote prüfen, kein Push",
                )?;
            }
            ensure!(
                target_head(&path, &branch)? == *head,
                "Zielbranch wurde inzwischen verändert"
            );
            if let Some(tag) = &tag {
                ensure!(
                    git(&path, &["for-each-ref", "--format=%(objectname)", tag])? == *head,
                    "Lokaler Tag wurde inzwischen verändert; kein Push"
                );
            }
            let branch_lease = format!(
                "--force-with-lease={dest}:{}",
                observed.0.as_deref().unwrap_or("")
            );
            let tag_lease;
            let mut args = vec![
                "-c",
                "protocol.allow=never",
                "-c",
                "protocol.ssh.allow=always",
                "-c",
                "protocol.https.allow=always",
                "push",
                "--no-follow-tags",
                "--no-mirror",
                "--no-force",
                "--no-prune",
                "--no-push-option",
                "--recurse-submodules=no",
                "--no-verify",
                &branch_lease,
            ];
            let tag_spec;
            if let Some(tag) = &tag {
                args.push("--atomic");
                tag_lease = format!("--force-with-lease={tag}:");
                args.push(&tag_lease);
            }
            args.extend(["--", &url, &branch_spec]);
            if let Some(tag) = &tag {
                tag_spec = format!("{head}:{tag}");
                args.push(&tag_spec);
            }
            // A crash before recording a classified outcome permits read-only reconciliation, never a resend.
            receipt.publication = PushState::Unknown;
            persist(receipt)?;
            match git_network(&path, &args) {
                Ok(_) => break,
                Err(error) => {
                    let connection = error.downcast_ref::<GitNetworkFailure>()
                        == Some(&GitNetworkFailure::Connection);
                    receipt.publication = if connection {
                        PushState::Retryable {
                            baseline: observed.0.clone(),
                        }
                    } else {
                        PushState::Blocked
                    };
                    persist(receipt)?;
                    if connection && attempt == 0 {
                        continue;
                    }
                    match remote_refs(&path, &url, &dest, tag.as_deref()) {
                        Ok(actual) if publication_matches(&actual, head, tag.is_some()) => break,
                        Ok(actual) if actual.0 != observed.0 || actual.1.is_some() => {
                            receipt.publication = PushState::Blocked;
                            persist(receipt)?;
                            anyhow::bail!(
                                "Remote-Branch oder Tag wurde verändert; kein erneuter Push"
                            );
                        }
                        _ => anyhow::bail!("Commit lokal gespeichert; {error}"),
                    }
                }
            }
        }
        steps.push(format!("Push: {remote}/{dest}"));
    }
    Ok(())
}

pub fn execute(journal: &Journal, record: &mut Record, expected: Option<&str>) -> (bool, String) {
    let mut steps = vec![];
    let result = (|| {
        ensure!(
            !record.recovery_required,
            "Runner-Journal fehlt; Git-Ergebnis vor Wiederholung prüfen"
        );
        let mut spec = record
            .command
            .workspace_spec
            .clone()
            .context("Ziel-Checkout fehlt")?;
        let resuming = spec.target_git.as_ref().is_some_and(|p| p.resume);
        if let Some(plan) = &mut spec.target_git {
            plan.resume = false;
        }
        // A direct Git retry stays on the same stream/owner. Mixed tasks keep
        // separate receipts for each publication command.
        let key = if record.command.kind == CommandKind::TargetGit {
            format!(
                "stream/{}/{}",
                record.command.stream_id, record.command.ownership_epoch
            )
        } else {
            format!("command/{}", record.command.id)
        };
        let mut saved: Option<Execution> = journal.target_git_execution(&key)?;
        if saved.is_none() {
            ensure!(!record.target_git_started,
                "Git-Schritte ohne Ausführungsjournal unterbrochen; Ziel-Checkout und Remote prüfen");
            let mut proven_preflight = false;
            let mut after = None;
            while let Some(previous) = journal.prior_target_git_record(
                record.command.id,
                record.command.stream_id,
                record.command.ownership_epoch,
                after,
            )? {
                after = Some(previous.id);
                // The original v1 implementation emitted this exact pre-commit
                // failure before any ref/push mutation. All other legacy
                // outcomes lack sufficient evidence for automatic replay.
                let preflight_only = matches!(&previous.result, Some(CommandOutput::TargetGit { git_succeeded: false, git_summary })
                    if previous.explicitly_unstarted || git_summary == "Git-Schritte angehalten: Keine gestagten Änderungen zum Committen");
                let mut previous_spec = previous.spec;
                if let Some(plan) = previous_spec.as_mut().and_then(|s| s.target_git.as_mut()) {
                    plan.resume = false;
                }
                ensure!(preflight_only && !previous.recovery_required && previous_spec == Some(spec.clone()),
                    "Früherer Git-Auftrag ohne Ausführungsjournal; Ergebnis vor Wiederholung prüfen");
                proven_preflight = true;
            }
            ensure!(!resuming || proven_preflight, "Git-Ausführungsjournal für die Wiederholung fehlt; Commit, Tag und Remote zuerst prüfen");
        }
        let intent_key = record.command.intent_key.clone();
        execute_saved(
            &spec,
            intent_key.as_deref(),
            expected,
            &mut steps,
            &mut saved,
            |state| {
                journal.save_target_git_execution(&key, state)?;
                record.target_git_started = true;
                journal.save(record)?;
                Ok(())
            },
        )
    })();
    if let Err(error) = &result {
        steps.push(format!("Git-Schritte angehalten: {error}"));
    }
    let mut summary = steps.join("; ");
    let mut end = summary.len().min(1024);
    while !summary.is_char_boundary(end) {
        end -= 1;
    }
    summary.truncate(end);
    (result.is_ok(), summary)
}

#[cfg(test)]
#[path = "../tests/unit/target_git/tests.rs"]
mod tests;
