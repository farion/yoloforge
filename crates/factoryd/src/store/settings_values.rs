use super::*;
use std::collections::BTreeSet;
use factory_protocol::settings_values::*;
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use std::collections::BTreeMap;

pub(crate) struct Vault(aead::LessSafeKey);

impl Vault {
    pub(super) fn open(path: &Path, required: bool) -> anyhow::Result<Self> {
        Self::new(&crate::remote_mcp::private_key(
            path,
            required,
            "Values and Secrets",
        )?)
        .map_err(|_| anyhow::anyhow!("Invalid Values and Secrets vault key"))
    }

    fn new(key: &[u8]) -> Result<Self> {
        Ok(Self(aead::LessSafeKey::new(
            aead::UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| StoreError::Internal)?,
        )))
    }

    pub(super) fn seal(&self, aad: &str, value: String) -> Result<Vec<u8>> {
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| StoreError::Internal)?;
        let mut bytes = value.into_bytes();
        self.0
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(aad),
                &mut bytes,
            )
            .map_err(|_| StoreError::Internal)?;
        Ok([nonce.as_slice(), &bytes].concat())
    }

    pub(super) fn decrypt(&self, aad: &str, mut bytes: Vec<u8>) -> Result<String> {
        let nonce = bytes
            .get(..12)
            .and_then(|b| b.try_into().ok())
            .ok_or(StoreError::Internal)?;
        let opened = self
            .0
            .open_in_place(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(aad),
                &mut bytes[12..],
            )
            .map_err(|_| StoreError::Internal)?;
        String::from_utf8(opened.to_vec()).map_err(|_| StoreError::Internal)
    }
}

fn aad(project: Option<ProjectId>, key: &str) -> String {
    format!(
        "settings-values:v1:{}:{key}",
        project.map_or_else(|| "factory".into(), |id| id.to_string())
    )
}

enum Consumer<'a> {
    Agent(&'a str),
    Workflow(&'a str),
}

struct Stored {
    project: Option<ProjectId>,
    metadata: Metadata,
    grants: Grants,
    value: Option<String>,
    ciphertext: Option<Vec<u8>>,
    shadows_factory: bool,
}

impl Stored {
    fn allowed(&self, project: ProjectId, consumer: &Consumer<'_>) -> bool {
        (self.project == Some(project)
            || (self.project.is_none() && self.grants.projects.contains(&project)))
            && match consumer {
                Consumer::Agent(role) => self.grants.agents.contains(*role),
                Consumer::Workflow(workflow) => self.grants.workflows.contains(*workflow),
            }
    }
}

fn require_project(db: &Connection, project: Option<ProjectId>) -> Result<()> {
    if let Some(id) = project {
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
            [id.to_string()],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(StoreError::NotFound);
        }
    }
    Ok(())
}

// For runtime include every matching key, even denied entries. Authorize only
// after selecting the winning scope. Admin listing never loads ciphertext.
fn load(
    db: &Connection,
    project: Option<ProjectId>,
    runtime: bool,
    key: Option<&str>,
    ciphertext: bool,
) -> Result<Vec<Stored>> {
    let rows = db.prepare("SELECT e.id,e.project_id,e.key,e.description,e.value_text,e.ciphertext IS NOT NULL AS secret,
        CASE WHEN $4::boolean THEN e.ciphertext END AS ciphertext,
        e.project_id IS NOT NULL AND EXISTS (SELECT 1 FROM settings_values f WHERE f.project_id IS NULL AND f.key=e.key) AS shadow
        FROM settings_values e WHERE (e.project_id IS NOT DISTINCT FROM $1 OR ($2::boolean AND e.project_id IS NULL))
        AND ($3::text IS NULL OR e.key=$3) ORDER BY e.key,e.project_id NULLS FIRST")?
        .query_map(params![project.map(|p| p.to_string()),runtime,key,ciphertext], |r| {
            let project = r.get::<_,Option<String>>(1)?.map(|s| s.parse().map_err(|_| pg::Error::Conversion)).transpose()?;
            let kind = if r.get::<_,bool>(5)? { Kind::Secret } else { Kind::Value };
            Ok((r.get::<_,u64>(0)?, Stored { project, metadata: Metadata {
                input: Input { key: r.get(2)?, kind }, description: r.get(3)?,
            }, grants: Grants::default(), value: r.get(4)?, ciphertext: r.get(6)?, shadows_factory: r.get(7)? }))
        })?.collect::<pg::Result<BTreeMap<_,_>>>()?;
    let mut rows = rows;
    let ids = rows.keys().map(u64::to_string).collect::<Vec<_>>();
    for grant in db.prepare("SELECT entry_id,project_id FROM settings_value_projects g JOIN active_projects p ON p.id=g.project_id
        WHERE entry_id=ANY($1::bigint[])")?.query_map([&ids], |r| Ok((r.get::<_,u64>(0)?, r.get::<_,String>(1)?)))? {
        let (id, project) = grant?;
        rows.get_mut(&id).ok_or(StoreError::Internal)?.grants.projects.insert(project.parse().map_err(|_| StoreError::Internal)?);
    }
    for grant in db.prepare("SELECT entry_id,consumer_type,consumer FROM settings_value_consumers WHERE entry_id=ANY($1::bigint[])")?
        .query_map([&ids], |r| Ok((r.get::<_,u64>(0)?, r.get::<_,String>(1)?, r.get::<_,String>(2)?)))? {
        let (id, kind, consumer) = grant?;
        let grants = &mut rows.get_mut(&id).ok_or(StoreError::Internal)?.grants;
        match kind.as_str() { "agent" => grants.agents.insert(consumer), "workflow" => grants.workflows.insert(consumer), _ => return Err(StoreError::Internal) };
    }
    let mut out = rows.into_values().collect::<Vec<_>>();
    out.sort_by(|a, b| {
        a.metadata
            .input
            .key
            .cmp(&b.metadata.input.key)
            .then(a.project.cmp(&b.project))
    });
    Ok(out)
}

fn effective(rows: &[Stored]) -> BTreeMap<&str, &Stored> {
    let mut out = BTreeMap::new();
    for row in rows {
        let key = row.metadata.input.key.as_str();
        if row.project.is_some() || !out.contains_key(key) {
            out.insert(key, row);
        }
    }
    out
}

fn checked<'a>(
    row: Option<&'a Stored>,
    project: ProjectId,
    consumer: &Consumer<'_>,
    input: &Input,
) -> Result<&'a Stored> {
    let reason = match row {
        None => "is missing. Create the key in Values and Secrets.",
        Some(row) if !row.allowed(project, consumer) => "is not granted. Grant this consumer access in Values and Secrets (and the project for a Factory entry).",
        Some(row) if row.metadata.input.kind != input.kind => match input.kind {
            Kind::Value => "must be a normal value. Change the entry or choose a value key.",
            Kind::Secret => "must be a secret. Change the entry or choose a secret key.",
        },
        Some(row) => return Ok(row),
    };
    Err(StoreError::ValueInput(format!("{} {reason}", input.key)))
}

fn resolved_value(row: &Stored) -> Result<String> {
    row.value.clone().ok_or(StoreError::Internal)
}

fn safe_key(key: &str) -> Result<()> {
    if valid_key(key) {
        Ok(())
    } else {
        Err(StoreError::Invalid("Use a key starting with A–Z, followed by up to 63 uppercase letters, digits or underscores"))
    }
}

fn validate(project: Option<ProjectId>, input: &Save) -> Result<()> {
    safe_key(&input.key)?;
    if input.description.trim().is_empty()
        || input.description.len() > 512
        || input.description.chars().any(char::is_control)
    {
        return Err(StoreError::Invalid(
            "Enter a short description (1–512 UTF-8 bytes, without control characters)",
        ));
    }
    if input.value.as_ref().is_some_and(|s| {
        s.len() > 64 * 1024 || s.contains('\0') || (input.kind == Kind::Secret && s.is_empty())
    }) {
        return Err(StoreError::Invalid(
            "Use a value of at most 64 KiB without NUL bytes; secrets must not be empty",
        ));
    }
    if (project.is_some() && !input.grants.projects.is_empty())
        || input.grants.projects.len() > 4096
        || input
            .grants
            .agents
            .iter()
            .any(|a| !AGENTS.contains(&a.as_str()))
        || input
            .grants
            .workflows
            .iter()
            .any(|w| !WORKFLOWS.contains(&w.as_str()))
    {
        return Err(StoreError::Invalid(
            "Select valid projects, agents and workflows for this scope",
        ));
    }
    Ok(())
}

#[test]
fn stateless_values_reject_retired_engineer_grants_but_accept_explicit_chat_grants() {
    let mut input = Save { key: "SETTING".into(), kind: Kind::Value,
        description: "Project setting".into(), value: Some("value".into()), grants: Grants::default() };
    input.grants.agents.insert(factory_protocol::releases::AGENT_ROLE.into());
    assert!(validate(Some(ProjectId::new()), &input).is_err());
    input.grants.agents.clear();
    input.grants.agents.insert(factory_protocol::directs::ROLE.into());
    assert!(validate(Some(ProjectId::new()), &input).is_ok());
}

impl Store {
    fn value_vault(&self) -> Result<&Vault> {
        self.3.as_deref().ok_or(StoreError::Internal)
    }

    pub(crate) fn list_values(&self, project: Option<ProjectId>) -> Result<Catalog> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        require_project(&tx, project)?;
        let entries = load(&tx, project, false, None, false)?
            .into_iter()
            .map(|row| Entry {
                metadata: row.metadata,
                grants: row.grants,
                value: row.value,
                shadows_factory: row.shadows_factory,
            })
            .collect::<Vec<_>>();
        let projects = if project.is_none() {
            tx.prepare("SELECT id,name FROM active_projects ORDER BY name,id")?
                .query_map([], |r| {
                    Ok(ProjectChoice {
                        id: r
                            .get::<_, String>(0)?
                            .parse()
                            .map_err(|_| pg::Error::Conversion)?,
                        name: r.get(1)?,
                    })
                })?
                .collect::<pg::Result<Vec<_>>>()?
        } else {
            Vec::new()
        };
        Ok(Catalog {
            entries,
            projects,
            agents: AGENTS.iter().map(|s| (*s).into()).collect(),
            workflows: WORKFLOWS.iter().map(|s| (*s).into()).collect(),
        })
    }

    pub(crate) fn save_value(
        &self,
        project: Option<ProjectId>,
        edit: Option<&str>,
        input: Save,
    ) -> Result<()> {
        validate(project, &input)?;
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        require_project(&tx, project)?;
        for &id in &input.grants.projects {
            require_project(&tx, Some(id))?;
        }
        let owner = project.map(|p| p.to_string());
        let existing = if let Some(key) = edit {
            safe_key(key)?;
            Some(tx.query_row("SELECT id,ciphertext FROM settings_values WHERE project_id IS NOT DISTINCT FROM $1 AND key=$2 FOR UPDATE",
                params![&owner,key], |r| Ok((r.get::<_,u64>(0)?,r.get::<_,Option<Vec<u8>>>(1)?))).optional()?.ok_or(StoreError::NotFound)?)
        } else {
            None
        };
        let (value, ciphertext) = match (input.kind, input.value) {
            (Kind::Value, Some(value)) => (Some(value), None),
            (Kind::Secret, Some(secret)) => (
                None,
                Some(
                    self.value_vault()?
                        .seal(&aad(project, &input.key), secret)?,
                ),
            ),
            (Kind::Secret, None) => {
                let mut bytes = existing
                    .as_ref()
                    .and_then(|(_, data)| data.clone())
                    .ok_or(StoreError::Invalid("Enter a secret value"))?;
                if let Some(old) = edit.filter(|old| *old != input.key) {
                    let vault = self.value_vault()?;
                    bytes = vault.seal(
                        &aad(project, &input.key),
                        vault.decrypt(&aad(project, old), bytes)?,
                    )?;
                }
                (None, Some(bytes))
            }
            (Kind::Value, None) => return Err(StoreError::Invalid("Enter a normal value")),
        };
        let id = if let Some((id, _)) = existing {
            let changed = tx.execute("UPDATE settings_values SET key=$2,description=$3,value_text=$4,ciphertext=$5 WHERE id=$1",
                params![id,&input.key,&input.description,value,ciphertext]);
            match changed {
                Err(e) if e.is_constraint_violation() => {
                    return Err(StoreError::Invalid("This key already exists at this scope"))
                }
                other => {
                    other?;
                }
            }
            id
        } else {
            tx.query_row("INSERT INTO settings_values(project_id,key,description,value_text,ciphertext) VALUES($1,$2,$3,$4,$5)
                ON CONFLICT(project_id,key) DO NOTHING RETURNING id", params![owner,&input.key,&input.description,value,ciphertext],
                |r| r.get::<_,u64>(0)).optional()?.ok_or(StoreError::Invalid("This key already exists at this scope"))?
        };
        tx.execute(
            "DELETE FROM settings_value_projects WHERE entry_id=$1",
            [id],
        )?;
        for project in input.grants.projects {
            tx.execute(
                "INSERT INTO settings_value_projects VALUES($1,$2)",
                params![id, project.to_string()],
            )?;
        }
        tx.execute(
            "DELETE FROM settings_value_consumers WHERE entry_id=$1",
            [id],
        )?;
        for (kind, consumers) in [
            ("agent", input.grants.agents),
            ("workflow", input.grants.workflows),
        ] {
            for consumer in consumers {
                tx.execute(
                    "INSERT INTO settings_value_consumers VALUES($1,$2,$3)",
                    params![id, kind, consumer],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn delete_value(&self, project: Option<ProjectId>, key: &str) -> Result<()> {
        safe_key(key)?;
        let db = self.0.get().map_err(|_| StoreError::Internal)?;
        require_project(&db, project)?;
        if db.execute(
            "DELETE FROM settings_values WHERE project_id IS NOT DISTINCT FROM $1 AND key=$2",
            params![project.map(|p| p.to_string()), key],
        )? == 0
        {
            return Err(StoreError::NotFound);
        }
        Ok(())
    }
}

fn agent_context(
    db: &Connection,
    runner: RunnerId,
    command: CommandId,
) -> Result<Option<(CommandId, ProjectId, String)>> {
    let Some((root, project)) = super::intent_knowledge::value_scope(db, runner, command)? else {
        return Ok(None);
    };
    let role: String = db.query_row(
        "SELECT role FROM command_agents WHERE command_id=$1",
        [command.to_string()],
        |r| r.get(0),
    )?;
    let role = if role.is_empty() {
        "implementer".into()
    } else {
        role
    };
    Ok(AGENTS
        .contains(&role.as_str())
        .then_some((root, project, role)))
}

fn context_hash(root: CommandId, project: ProjectId, role: &str) -> Vec<u8> {
    Sha256::digest(format!("{root}:{project}:{role}")).to_vec()
}

pub(super) fn authenticated_context(db: &Connection, runner: RunnerId, registration: Option<RegistrationId>,
    command: CommandId, token: &str) -> Result<(ProjectId, String)> {
    let pinned = db.query_row("SELECT context_hash FROM settings_value_run_grants WHERE command_id=$1
        AND registration_id IS NOT DISTINCT FROM $2 AND token_hash=$3",
        params![command.to_string(), registration.map(|r| r.to_string()), Sha256::digest(token.as_bytes()).to_vec()],
        |r| r.get::<_, Vec<u8>>(0)).optional()?.ok_or(StoreError::NotFound)?;
    let (root, project, role) = agent_context(db, runner, command)?.ok_or(StoreError::NotFound)?;
    if pinned != context_hash(root, project, &role) { return Err(StoreError::NotFound); }
    Ok((project, role))
}

pub(crate) enum AgentUse {
    Metadata(Vec<Metadata>),
    Value(String),
    Publish(GithubPublish),
}

pub(crate) struct GithubPublish {
    pub(crate) repository: [String; 2],
    pub(crate) tag: String,
    pub(crate) authorization: axum::http::HeaderValue,
}

fn agent_list(rows: &[Stored], project: ProjectId, role: &str) -> Vec<Metadata> {
    effective(rows)
        .into_values()
        .filter(|row| row.allowed(project, &Consumer::Agent(role)))
        .map(|row| row.metadata.clone())
        .collect()
}

fn agent_value(rows: &[Stored], project: ProjectId, role: &str, key: String) -> Result<String> {
    let row = checked(
        effective(rows).get(key.as_str()).copied(),
        project,
        &Consumer::Agent(role),
        &Input {
            key,
            kind: Kind::Value,
        },
    )
    .map_err(|_| StoreError::NotFound)?;
    resolved_value(row)
}

fn github_repository(repository: &str) -> Option<[String; 2]> {
    let path = [
        "https://github.com/",
        "ssh://git@github.com/",
        "git@github.com:",
    ]
    .into_iter()
    .find_map(|prefix| repository.strip_prefix(prefix))?;
    let (owner, name) = path.strip_suffix(".git").unwrap_or(path).split_once('/')?;
    let valid = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && !matches!(s, "." | "..")
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    (valid(owner) && valid(name)).then(|| [owner.into(), name.into()])
}

fn valid_tag(tag: &str) -> bool {
    tag.len() <= 64
        && tag.strip_prefix('v').is_some_and(|version| {
            let parts = version.split('.').collect::<Vec<_>>();
            parts.len() == 3
                && parts
                    .iter()
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        })
}

fn github_use(
    vault: &Vault,
    secret: &Stored,
    repository: &str,
    tag: String,
    tag_key: Option<&str>,
) -> Result<GithubPublish> {
    let repository = github_repository(repository).ok_or_else(|| {
        StoreError::ValueInput(
            "Configure the project's GitHub repository before publishing a GitHub release.".into(),
        )
    })?;
    if !valid_tag(&tag) {
        return Err(StoreError::ValueInput(tag_key.map_or_else(|| "Use an existing release tag in vX.Y.Z format".into(),
            |key| format!("{key} must contain a tag in vX.Y.Z format. Update the value in Values and Secrets."))));
    }
    let key = &secret.metadata.input.key;
    let unavailable = || {
        StoreError::ValueInput(format!(
            "{key} cannot be opened. Replace the secret in Values and Secrets."
        ))
    };
    let token = vault
        .decrypt(
            &aad(secret.project, key),
            secret.ciphertext.clone().ok_or_else(unavailable)?,
        )
        .map_err(|_| unavailable())?;
    if !token
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || token.is_empty()
        || token.len() > 1024
    {
        return Err(StoreError::ValueInput(format!(
            "{key} is not a GitHub token. Replace the secret in Values and Secrets."
        )));
    }
    let mut authorization =
        axum::http::HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| unavailable())?;
    authorization.set_sensitive(true);
    Ok(GithubPublish {
        repository,
        tag,
        authorization,
    })
}

fn workflow_script_inputs(
    rows: &[Stored],
    project: ProjectId,
    inputs: &[Input],
    vault: Option<&Vault>,
) -> Result<BTreeMap<String, String>> {
    let rows = effective(rows);
    inputs
        .iter()
        .map(|input| {
            let entry = checked(
                rows.get(input.key.as_str()).copied(),
                project,
                &Consumer::Workflow(RELEASE),
                input,
            )?;
            let value = match input.kind {
                Kind::Value => resolved_value(entry)?,
                Kind::Secret => {
                    let unavailable = || StoreError::ValueInput(format!(
                        "{} cannot be opened. Replace the secret in Values and Secrets.", input.key
                    ));
                    vault.ok_or_else(unavailable)?.decrypt(
                        &aad(entry.project, &input.key),
                        entry.ciphertext.clone().ok_or_else(unavailable)?,
                    ).map_err(|_| unavailable())?
                }
            };
            Ok((input.key.clone(), value))
        })
        .collect()
}

impl Store {
    pub fn factory_merger_value_grant(&self, command: CommandId) -> Result<Option<RunGrant>> {
        self.issue_value_grant(super::factory_merger::actor(), None, command)
    }

    pub(crate) fn issue_value_grant(
        &self,
        runner: RunnerId,
        registration: Option<RegistrationId>,
        command: CommandId,
    ) -> Result<Option<RunGrant>> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some((root, project, role)) = agent_context(&tx, runner, command)? else {
            return Ok(None);
        };
        let mut random = [0; 32];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| StoreError::Internal)?;
        let token = random
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        tx.execute("INSERT INTO settings_value_run_grants VALUES($1,$2,$3,$4) ON CONFLICT(command_id) DO UPDATE
            SET registration_id=excluded.registration_id,token_hash=excluded.token_hash,context_hash=excluded.context_hash",
            params![command.to_string(),registration.map(|r| r.to_string()),Sha256::digest(token.as_bytes()).to_vec(),context_hash(root,project,&role)])?;
        tx.commit()?;
        Ok(Some(RunGrant {
            token,
            session_root: root,
            publish: false,
            analysis: role == factory_protocol::directs::ROLE,
        }))
    }

    pub(crate) fn use_agent_value(
        &self,
        runner: RunnerId,
        registration: Option<RegistrationId>,
        command: CommandId,
        token: &str,
        tool: Tool,
    ) -> Result<AgentUse> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let (project, role) = authenticated_context(&tx, runner, registration, command, token)?;
        let consumer = Consumer::Agent(&role);
        match tool {
            Tool::List => Ok(AgentUse::Metadata(agent_list(
                &load(&tx, Some(project), true, None, false)?,
                project,
                &role,
            ))),
            Tool::Read { key } => {
                safe_key(&key)?;
                let rows = load(&tx, Some(project), true, Some(&key), false)?;
                Ok(AgentUse::Value(agent_value(&rows, project, &role, key)?))
            }
            Tool::PublishGithubRelease { key, tag } => {
                if role != factory_protocol::releases::AGENT_ROLE {
                    return Err(StoreError::NotFound);
                }
                safe_key(&key)?;
                let rows = load(&tx, Some(project), true, Some(&key), true)?;
                let secret = checked(
                    effective(&rows).get(key.as_str()).copied(),
                    project,
                    &consumer,
                    &Input {
                        key,
                        kind: Kind::Secret,
                    },
                )
                .map_err(|_| StoreError::NotFound)?;
                let repository = super::relational::load_project(&tx, project)?.repository;
                Ok(AgentUse::Publish(github_use(
                    self.value_vault()?,
                    secret,
                    &repository,
                    tag,
                    None,
                )?))
            }
        }
    }

    pub(crate) fn diagnostic_runners(&self, runner: RunnerId, registration: Option<RegistrationId>,
        command: CommandId, token: &str) -> Result<BTreeSet<RunnerId>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let (project, role) = authenticated_context(&tx, runner, registration, command, token)?;
        let project = super::relational::load_project(&tx, project)?;
        let mut runners: BTreeSet<_> = project.runner_bindings.keys().chain(project.mirrors.keys()).copied().collect();
        let mut statement = tx.prepare("SELECT DISTINCT runner_id FROM streams WHERE project_id=$1")?;
        for id in statement.query_map([project.id.to_string()], |r| r.get::<_, String>(0))? {
            runners.insert(id?.parse().map_err(|_| StoreError::Internal)?);
        }
        if super::factory_orchestrator::is_role(&role) {
            let mut statement = tx.prepare("SELECT runner_id FROM live_automatic_runners WHERE seen_ms>=$1")?;
            for id in statement.query_map([crate::unix_ms().saturating_sub(30_000)],
                |r|r.get::<_,String>(0))? {
                runners.insert(id?.parse().map_err(|_|StoreError::Internal)?);
            }
        }
        runners.remove(&super::factory_merger::actor());
        Ok(runners)
    }

    pub(super) fn release_script_inputs(
        &self,
        db: &Connection,
        project: ProjectId,
        inputs: &[Input],
    ) -> Result<BTreeMap<String, String>> {
        if inputs.is_empty() {
            return Ok(BTreeMap::new());
        }
        // Avoid pulling unrelated values into the runner-facing path.
        let mut rows = Vec::new();
        for input in inputs {
            rows.extend(load(db, Some(project), true, Some(&input.key), input.kind == Kind::Secret)?);
        }
        let vault = inputs.iter().any(|input| input.kind == Kind::Secret)
            .then(|| self.value_vault()).transpose()?;
        workflow_script_inputs(&rows, project, inputs, vault)
    }

    pub(super) fn release_github_inputs(
        &self,
        db: &Connection,
        project: &Project,
        step: &factory_protocol::releases::GithubStep,
    ) -> Result<GithubPublish> {
        let tag_rows = load(db, Some(project.id), true, Some(&step.tag.key), false)?;
        let secret_rows = load(db, Some(project.id), true, Some(&step.token.key), true)?;
        let rows = tag_rows.into_iter().chain(secret_rows).collect::<Vec<_>>();
        workflow_github_inputs(
            self.value_vault()?,
            &rows,
            project.id,
            &project.repository,
            step,
        )
    }
}

fn workflow_github_inputs(
    vault: &Vault,
    rows: &[Stored],
    project: ProjectId,
    repository: &str,
    step: &factory_protocol::releases::GithubStep,
) -> Result<GithubPublish> {
    let rows = effective(rows);
    let consumer = Consumer::Workflow(RELEASE);
    let tag = checked(
        rows.get(step.tag.key.as_str()).copied(),
        project,
        &consumer,
        &step.tag,
    )?;
    let secret = checked(
        rows.get(step.token.key.as_str()).copied(),
        project,
        &consumer,
        &step.token,
    )?;
    github_use(
        vault,
        secret,
        repository,
        resolved_value(tag)?,
        Some(&step.tag.key),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(key: &str, kind: Kind) -> Input {
        Input {
            key: key.into(),
            kind,
        }
    }
    fn row(project: Option<ProjectId>, key: &str, kind: Kind) -> Stored {
        Stored {
            project,
            metadata: Metadata {
                input: input(key, kind),
                description: "Test purpose".into(),
            },
            value: (kind == Kind::Value).then(|| "value-only".into()),
            ciphertext: None,
            grants: Grants::default(),
            shadows_factory: false,
        }
    }
    fn message(result: Result<impl Sized>) -> String {
        match result {
            Err(StoreError::ValueInput(message)) => message,
            _ => panic!("expected a concrete input error"),
        }
    }

    #[test]
    fn stateless_values_project_only_has_independent_agent_and_workflow_grants() {
        let project = ProjectId::new();
        let mut entry = row(Some(project), "URL", Kind::Value);
        let spec = [input("URL", Kind::Value)];
        assert!(message(workflow_script_inputs(
            std::slice::from_ref(&entry),
            project,
            &spec,
            None
        ))
        .contains("URL is not granted"));
        entry.grants.workflows.insert(RELEASE.into());
        assert!(agent_list(std::slice::from_ref(&entry), project, "implementer").is_empty());
        entry.grants.agents.insert("implementer".into());
        let entries = [entry];
        assert_eq!(
            agent_value(&entries, project, "implementer", "URL".into()).unwrap(),
            "value-only"
        );
        assert_eq!(
            workflow_script_inputs(&entries, project, &spec, None).unwrap()["URL"],
            "value-only"
        );
        assert!(agent_list(&entries, ProjectId::new(), "implementer").is_empty());
        assert!(agent_list(&entries, project, "reviewer").is_empty());
    }

    #[test]
    fn stateless_values_factory_requires_project_and_consumer() {
        let project = ProjectId::new();
        let mut entry = row(None, "URL", Kind::Value);
        entry.grants.agents.insert("implementer".into());
        assert!(agent_list(std::slice::from_ref(&entry), project, "implementer").is_empty());
        entry.grants.projects.insert(project);
        assert_eq!(
            agent_list(std::slice::from_ref(&entry), project, "implementer").len(),
            1
        );
        assert!(agent_list(std::slice::from_ref(&entry), project, "reviewer").is_empty());
        let spec = [input("URL", Kind::Value)];
        assert!(workflow_script_inputs(std::slice::from_ref(&entry), project, &spec, None).is_err());
        entry.grants.workflows.insert(RELEASE.into());
        assert!(workflow_script_inputs(std::slice::from_ref(&entry), project, &spec, None).is_ok());
        assert!(workflow_script_inputs(&[entry], ProjectId::new(), &spec, None).is_err());
    }

    #[test]
    fn stateless_values_shadow_wins_even_when_denied_or_wrong_type() {
        let project = ProjectId::new();
        let mut global = row(None, "URL", Kind::Value);
        global.grants.projects.insert(project);
        global.grants.agents.insert("implementer".into());
        global.grants.workflows.insert(RELEASE.into());
        let mut entries = [row(Some(project), "URL", Kind::Secret), global];
        let spec = [input("URL", Kind::Value)];
        assert!(agent_list(&entries, project, "implementer").is_empty());
        assert!(message(workflow_script_inputs(&entries, project, &spec, None))
            .contains("URL is not granted"));
        entries[0].grants.agents.insert("implementer".into());
        entries[0].grants.workflows.insert(RELEASE.into());
        assert_eq!(
            agent_list(&entries, project, "implementer")[0].input.kind,
            Kind::Secret
        );
        assert!(matches!(
            agent_value(&entries, project, "implementer", "URL".into()),
            Err(StoreError::NotFound)
        ));
        assert!(message(workflow_script_inputs(&entries, project, &spec, None))
            .contains("URL must be a normal value"));
        assert!(message(workflow_script_inputs(
            &entries,
            project,
            &[input("MISSING", Kind::Value)],
            None
        ))
        .contains("MISSING is missing. Create"));
    }

    #[test]
    fn stateless_google_monitoring_private_keys_are_encrypted_and_bound_to_the_access() {
        let vault=Vault::new(&[4;32]).unwrap();
        let secret="private-key-for-offline-test";
        let bytes=vault.seal("google-usage:v1:gemini-work",secret.into()).unwrap();
        assert!(!bytes.windows(secret.len()).any(|part|part==secret.as_bytes()));
        assert!(vault.decrypt("google-usage:v1:gemini-personal",bytes.clone()).is_err());
        assert_eq!(vault.decrypt("google-usage:v1:gemini-work",bytes).unwrap(),secret);
    }

    #[test]
    fn stateless_values_secret_is_scoped_to_authorized_release_and_never_in_public_metadata() {
        const SECRET: &str = "ghp_example123";
        let vault = Vault::new(&[4; 32]).unwrap();
        let project = ProjectId::new();
        let mut secret = row(Some(project), "TOKEN", Kind::Secret);
        let scope = aad(Some(project), "TOKEN");
        let bytes = vault.seal(&scope, SECRET.into()).unwrap();
        assert_ne!(bytes, vault.seal(&scope, SECRET.into()).unwrap());
        assert!(!bytes
            .windows(SECRET.len())
            .any(|window| window == SECRET.as_bytes()));
        assert!(vault.decrypt(&aad(None, "TOKEN"), bytes.clone()).is_err());
        assert!(vault
            .decrypt(&aad(Some(project), "OTHER"), bytes.clone())
            .is_err());
        secret.ciphertext = Some(bytes);
        secret
            .grants
            .agents
            .insert(factory_protocol::releases::AGENT_ROLE.into());
        let spec = [input("TOKEN", Kind::Secret)];
        assert!(message(workflow_script_inputs(std::slice::from_ref(&secret), project, &spec, Some(&vault)))
            .contains("TOKEN is not granted"));
        secret.grants.workflows.insert(RELEASE.into());
        assert_eq!(
            workflow_script_inputs(std::slice::from_ref(&secret), project, &spec, Some(&vault)).unwrap()["TOKEN"],
            SECRET
        );
        let mut tag = row(Some(project), "TAG", Kind::Value);
        tag.value = Some("v1.2.3".into());
        tag.grants.workflows.insert(RELEASE.into());
        let mut entries = [secret, tag];
        let list = serde_json::to_value(agent_list(
            &entries,
            project,
            factory_protocol::releases::AGENT_ROLE,
        ))
        .unwrap();
        assert_eq!(
            list,
            serde_json::json!([{"key":"TOKEN","kind":"secret","description":"Test purpose"}])
        );
        let entry = Entry {
            metadata: entries[0].metadata.clone(),
            grants: entries[0].grants.clone(),
            shadows_factory: false,
            value: None,
        };
        let public = serde_json::to_value(entry).unwrap();
        assert!(public.get("value").is_none());
        assert_eq!(
            serde_json::from_value::<Entry>(public)
                .unwrap()
                .metadata
                .input
                .key,
            "TOKEN"
        );
        assert!(agent_value(
            &entries,
            project,
            factory_protocol::releases::AGENT_ROLE,
            "TOKEN".into()
        )
        .is_err());
        let step = factory_protocol::releases::GithubStep {
            token: input("TOKEN", Kind::Secret),
            tag: input("TAG", Kind::Value),
        };
        let repo = "https://github.com/acme/app.git";
        let action = workflow_github_inputs(&vault, &entries, project, repo, &step).unwrap();
        assert_eq!(action.repository, ["acme", "app"]);
        assert_eq!(action.tag, "v1.2.3");
        assert!(action.authorization.is_sensitive());
        assert!(!format!("{:?}", action.authorization).contains(SECRET));
        entries[1].value = Some("not-a-tag".into());
        let error = message(workflow_github_inputs(
            &vault, &entries, project, repo, &step,
        ));
        assert!(error.contains("TAG must contain a tag") && !error.contains("not-a-tag"));
        assert!(github_repository("https://github.com/owner/../target").is_none());
        assert!(github_repository("https://github.com.example/owner/target").is_none());
    }
}
