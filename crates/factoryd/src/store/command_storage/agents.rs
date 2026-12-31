use super::super::relational::{read_tokenizer, tokenizer};
use super::*;
use base64::Engine;
use sha2::{Digest, Sha256};

const COLUMNS: &str = "command_id,prompt_utf8,user_prompt_utf8,role,read_only,factory_handoff,discussion,manual_turn,
    defer_publication,direct_merge_prompt,merge_source,merge_parent,approved_publication_source,merge_recovery,reviewed_merger,repo_skills_selected,review_of,review_source,continuation_root,continuation_previous,
    toolchain,start_command,test_command,provider_id,model_id,context_tokenizer,context_knowledge_tokens,reasoning_variant";

fn attachment(
    tx: &Transaction<'_>,
    id: CommandId,
    kind: &str,
    position: usize,
    name: &str,
    mime: &str,
    data: &str,
) -> Result<()> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| StoreError::Invalid("Invalid command attachment"))?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let encoded_sha256 = format!("{:x}", Sha256::digest(data.as_bytes()));
    tx.execute(
        "INSERT INTO input_blobs(digest,content) VALUES($1,$2) ON CONFLICT(digest) DO NOTHING",
        params![digest, bytes],
    )?;
    tx.execute("INSERT INTO command_attachments(command_id,kind,position,name,mime,blob_digest,encoded_sha256)
        VALUES($1,$2,$3,$4,$5,$6,$7)",params![id.to_string(),kind,position,name,mime,digest,encoded_sha256])?;
    Ok(())
}

static INSERT_AGENT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    let placeholders = (1..=COLUMNS.split(',').count())
        .map(|index| format!("${index}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("INSERT INTO command_agents({COLUMNS}) VALUES({placeholders})")
});

fn agent_values(id: CommandId, value: &AgentSpec) -> Vec<pg::Value> {
    let continuation = value.continuation.as_ref();
    let context = value.profile.context_planning.as_ref();
    let merge_source = if value.role == MERGER_ROLE {
        value
            .prompt
            .strip_prefix(DIRECT_MERGE_PREFIX)
            .and_then(|id| id.parse::<CommandId>().ok())
    } else {
        None
    };
    let merge_parent = value
        .prompt
        .lines()
        .next()
        .and_then(|line| line.strip_prefix(MERGE_PARENT_PREFIX))
        .and_then(|id| id.parse::<CommandId>().ok());
    let approved_publication_source = if value.role == APPROVED_PUBLICATION_ROLE {
        value.prompt.parse::<CommandId>().ok()
    } else {
        None
    };
    let merge_recovery = value.role == MERGER_ROLE
        && value.prompt.lines().nth(1) == Some(MERGER_RECOVERY_PROMPT_MARKER);
    let reviewed_merger =
        value.role == MERGER_ROLE && value.prompt.lines().nth(2) == Some(REVIEWED_MERGER_POLICY);
    params![
        id.to_string(),
        value.prompt.as_bytes(),
        value.user_prompt.as_deref().map(str::as_bytes),
        value.role,
        value.read_only,
        value.factory_handoff,
        value.discussion,
        value.manual_turn,
        value.defer_publication,
        value.prompt.starts_with(DIRECT_MERGE_PREFIX),
        merge_source.map(|id| id.to_string()),
        merge_parent.map(|id| id.to_string()),
        approved_publication_source.map(|id| id.to_string()),
        merge_recovery,
        reviewed_merger,
        value.repo_skills.is_some(),
        value.review_of.map(|id| id.to_string()),
        value.review_source.map(|id| id.to_string()),
        continuation.map(|c| c.root_command_id.to_string()),
        continuation.map(|c| c.previous_command_id.to_string()),
        value.profile.toolchain,
        value.profile.start_command,
        value.profile.test_command,
        value.profile.provider_id,
        value.profile.model_id,
        context.map(|c| tokenizer(c.tokenizer)),
        context.map(|c| c.knowledge_tokens),
        value.profile.reasoning_variant
    ]
}

pub(super) fn write(tx: &Transaction<'_>, id: CommandId, value: Option<&AgentSpec>) -> Result<()> {
    let mut statement =
        tx.prepare("SELECT blob_digest FROM command_attachments WHERE command_id=$1")?;
    let released = statement
        .query_map([id.to_string()], |row| row.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    tx.execute(
        "DELETE FROM command_agents WHERE command_id=$1",
        [id.to_string()],
    )?;
    let Some(value) = value else {
        return super::super::relational::collect_input_blobs(tx, released);
    };
    tx.execute(&*INSERT_AGENT, agent_values(id, value))?;
    for (position, skill) in value
        .repo_skills
        .as_deref()
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        tx.execute(
            "INSERT INTO command_repo_skills(command_id,position,skill_id) VALUES($1,$2,$3)",
            params![id.to_string(), position, skill],
        )?;
    }
    for (position, skill) in value.factory_skills.iter().enumerate() {
        tx.execute("INSERT INTO command_factory_skills(command_id,position,skill_id,version) VALUES($1,$2,$3,$4)",
            params![id.to_string(),position,skill.id,skill.version])?;
    }
    for (position, mcp) in value.local_mcps.iter().enumerate() {
        tx.execute("INSERT INTO command_local_mcps(command_id,position,mcp_id,name,all_runners) VALUES($1,$2,$3,$4,$5)",
            params![id.to_string(),position,mcp.id,mcp.name,mcp.all_runners])?;
        for (index, argument) in mcp.command.iter().enumerate() {
            tx.execute("INSERT INTO command_mcp_arguments(command_id,mcp_position,position,argument) VALUES($1,$2,$3,$4)",
                params![id.to_string(),position,index,argument])?;
        }
        for (excluded, runners) in [(false, &mcp.runners), (true, &mcp.excluded_runners)] {
            for (index, runner) in runners.iter().enumerate() {
                tx.execute("INSERT INTO command_mcp_runners(command_id,mcp_position,excluded,position,runner_id)
                    VALUES($1,$2,$3,$4,$5)",params![id.to_string(),position,excluded,index,runner.to_string()])?;
            }
        }
    }
    for (position, mcp) in value.remote_mcps.iter().enumerate() {
        tx.execute("INSERT INTO command_remote_mcps(command_id,position,mcp_id,name,revision) VALUES($1,$2,$3,$4,$5)",
            params![id.to_string(),position,mcp.id,mcp.name,mcp.revision.0])?;
    }
    for (position, image) in value.images.iter().enumerate() {
        attachment(
            tx,
            id,
            "image",
            position,
            &image.name,
            &image.mime,
            &image.data,
        )?;
    }
    for (position, file) in value.files.iter().enumerate() {
        attachment(tx, id, "file", position, &file.name, &file.mime, &file.data)?;
    }
    super::super::relational::collect_input_blobs(tx, released)
}

// List and execution reads share the same identity and policy columns. Only
// execution reads have access to full prompts, skills and toolchain inputs.
pub(super) fn metadata(row: &pg::Row) -> pg::Result<AgentSpec> {
    let continuation = if let Some(root) = row.get::<_, Option<String>>("continuation_root")? {
        Some(SessionContinuation {
            root_command_id: root.parse().map_err(|_| pg::Error::Conversion)?,
            previous_command_id: row
                .get::<_, String>("continuation_previous")?
                .parse()
                .map_err(|_| pg::Error::Conversion)?,
        })
    } else {
        None
    };
    Ok(AgentSpec {
        role: row.get("role")?,
        read_only: row.get("read_only")?,
        factory_handoff: row.get("factory_handoff")?,
        discussion: row.get("discussion")?,
        manual_turn: row.get("manual_turn")?,
        defer_publication: row.get("defer_publication")?,
        review_of: row
            .get::<_, Option<String>>("review_of")?
            .map(|id| id.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        review_source: row
            .get::<_, Option<String>>("review_source")?
            .map(|id| id.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        continuation,
        profile: ExecutionProfile {
            provider_id: row.get("provider_id")?,
            model_id: row.get("model_id")?,
            reasoning_variant: row.get("reasoning_variant")?,
            ..Default::default()
        },
        prompt: String::new(),
        user_prompt: None,
        repo_skills: None,
        factory_skills: Vec::new(),
        local_mcps: Vec::new(),
        remote_mcps: Vec::new(),
        files: Vec::new(),
        images: Vec::new(),
    })
}

fn agent(row: &pg::Row) -> pg::Result<AgentSpec> {
    let mut spec = metadata(row)?;
    spec.profile.context_planning =
        if let Some(name) = row.get::<_, Option<String>>("context_tokenizer")? {
            Some(ContextPlanning {
                tokenizer: read_tokenizer(&name)?,
                knowledge_tokens: integer(row, "context_knowledge_tokens")?
                    .try_into()
                    .map_err(|_| pg::Error::Conversion)?,
            })
        } else {
            None
        };
    spec.profile.toolchain = row.get("toolchain")?;
    spec.profile.start_command = row.get("start_command")?;
    spec.profile.test_command = row.get("test_command")?;
    spec.prompt = String::from_utf8(row.get("prompt_utf8")?).map_err(|_| pg::Error::Conversion)?;
    spec.user_prompt = row
        .get::<_, Option<Vec<u8>>>("user_prompt_utf8")?
        .map(String::from_utf8)
        .transpose()
        .map_err(|_| pg::Error::Conversion)?;
    spec.repo_skills = row.get::<_, bool>("repo_skills_selected")?.then(Vec::new);
    Ok(spec)
}

fn selected_agent<'a>(
    commands: &'a mut BTreeMap<CommandId, RunnerCommand>,
    id: &str,
) -> Result<&'a mut AgentSpec> {
    selected(commands, id)?
        .agent_spec
        .as_mut()
        .ok_or(StoreError::Internal)
}

pub(super) fn read(
    db: &Connection,
    commands: &mut BTreeMap<CommandId, RunnerCommand>,
    ids: Vec<pg::Value>,
) -> Result<()> {
    let columns = COLUMNS.replace(
        "context_knowledge_tokens",
        "context_knowledge_tokens::text AS context_knowledge_tokens",
    );
    // The command headers are already locked for writers. Read all independent
    // one-to-one facts afterwards, including results of non-agent commands.
    let fields = outputs::read_fields();
    let mut statement=db.prepare(&format!("SELECT {columns},{fields},
        a.command_id IS NOT NULL AS has_agent,r.command_id IS NOT NULL AS has_result,
        p.command_id IS NOT NULL AS has_progress,p.session_id,p.message_id,p.phase,p.summary_utf8,
        EXISTS(SELECT 1 FROM command_repo_skills s WHERE s.command_id=a.command_id) AS has_repo,
        EXISTS(SELECT 1 FROM command_factory_skills s WHERE s.command_id=a.command_id) AS has_factory,
        EXISTS(SELECT 1 FROM command_local_mcps m WHERE m.command_id=a.command_id) AS has_local,
        EXISTS(SELECT 1 FROM command_remote_mcps m WHERE m.command_id=a.command_id) AS has_remote,
        EXISTS(SELECT 1 FROM command_attachments f WHERE f.command_id=a.command_id) AS has_files
        FROM unnest($1::text[]) AS requested(command_id)
        LEFT JOIN command_agents a USING(command_id)
        LEFT JOIN command_results r USING(command_id)
        LEFT JOIN command_progress p USING(command_id)"))?;
    let mut inventory = [false; 5];
    for row in statement.query_map(ids.clone(), |row| {
        let progress = if row.get::<_, bool>("has_progress")? {
            Some(AgentProgress {
                session_id: row.get("session_id")?,
                message_id: row.get("message_id")?,
                phase: read_phase(&row.get::<_, String>("phase")?)?,
                summary: String::from_utf8(row.get("summary_utf8")?)
                    .map_err(|_| pg::Error::Conversion)?,
            })
        } else {
            None
        };
        let spec = row
            .get::<_, bool>("has_agent")?
            .then(|| agent(row))
            .transpose()?;
        let result = row
            .get::<_, bool>("has_result")?
            .then(|| outputs::output(row))
            .transpose()?;
        let present: [bool; 5] = [
            row.get("has_repo")?,
            row.get("has_factory")?,
            row.get("has_local")?,
            row.get("has_remote")?,
            row.get("has_files")?,
        ];
        Ok((
            row.get::<_, String>("command_id")?,
            spec,
            result,
            progress,
            present,
        ))
    })? {
        let (id, spec, result, progress, present) = row?;
        for (any, found) in inventory.iter_mut().zip(present) {
            *any |= found;
        }
        let command = selected(commands, &id)?;
        command.agent_spec = spec;
        command.result = result;
        command.agent_progress = progress;
    }
    let [repo, factory, local, remote, files] = inventory;
    if repo {
        let mut statement = db.prepare(
            "SELECT command_id,skill_id FROM command_repo_skills
            WHERE command_id=ANY($1::text[]) ORDER BY command_id,position",
        )?;
        for row in statement.query_map(ids.clone(), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })? {
            let (id, skill) = row?;
            selected_agent(commands, &id)?
                .repo_skills
                .as_mut()
                .ok_or(StoreError::Internal)?
                .push(skill);
        }
    }
    if factory {
        let mut statement = db.prepare(
            "SELECT command_id,skill_id,version FROM command_factory_skills
            WHERE command_id=ANY($1::text[]) ORDER BY command_id,position",
        )?;
        for row in statement.query_map(ids.clone(), |row| {
            Ok((
                row.get::<_, String>(0)?,
                FactorySkillRef {
                    id: row.get(1)?,
                    version: row.get(2)?,
                },
            ))
        })? {
            let (id, skill) = row?;
            selected_agent(commands, &id)?.factory_skills.push(skill);
        }
    }
    if local {
        // Independent ordered arrays avoid multiplying arguments by runner
        // grants. ARRAY(SELECT ...) also preserves empty lists and duplicates.
        let mut statement=db.prepare("SELECT m.command_id,m.mcp_id,m.name,m.all_runners,
            ARRAY(SELECT a.argument FROM command_mcp_arguments a
                WHERE a.command_id=m.command_id AND a.mcp_position=m.position ORDER BY a.position),
            ARRAY(SELECT r.runner_id FROM command_mcp_runners r
                WHERE r.command_id=m.command_id AND r.mcp_position=m.position AND NOT r.excluded ORDER BY r.position),
            ARRAY(SELECT r.runner_id FROM command_mcp_runners r
                WHERE r.command_id=m.command_id AND r.mcp_position=m.position AND r.excluded ORDER BY r.position)
            FROM command_local_mcps m WHERE m.command_id=ANY($1::text[]) ORDER BY m.command_id,m.position")?;
        for row in statement.query_map(ids.clone(), |row| {
            let runners = |column: usize| {
                row.get::<_, Vec<String>>(column)?
                    .into_iter()
                    .map(|s| s.parse::<RunnerId>().map_err(|_| pg::Error::Conversion))
                    .collect::<pg::Result<Vec<_>>>()
            };
            Ok((
                row.get::<_, String>(0)?,
                LocalMcp {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    all_runners: row.get(3)?,
                    command: row.get(4)?,
                    runners: runners(5)?,
                    excluded_runners: runners(6)?,
                },
            ))
        })? {
            let (id, mcp) = row?;
            selected_agent(commands, &id)?.local_mcps.push(mcp);
        }
    }
    if remote {
        let mut statement = db.prepare(
            "SELECT command_id,mcp_id,name,revision::text AS revision FROM command_remote_mcps
            WHERE command_id=ANY($1::text[]) ORDER BY command_id,position",
        )?;
        for row in statement.query_map(ids.clone(), |row| {
            Ok((
                row.get::<_, String>(0)?,
                RemoteMcpRef {
                    id: row.get(1)?,
                    name: row.get(2)?,
                    revision: Revision(integer(row, "revision")?),
                },
            ))
        })? {
            let (id, mcp) = row?;
            selected_agent(commands, &id)?.remote_mcps.push(mcp);
        }
    }
    if !files {
        return Ok(());
    }
    let mut statement=db.prepare("SELECT a.command_id,a.kind,a.name,a.mime,b.content FROM command_attachments a
        JOIN input_blobs b ON b.digest=a.blob_digest WHERE a.command_id=ANY($1::text[]) ORDER BY a.command_id,a.kind,a.position")?;
    for row in statement.query_map(ids, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, Vec<u8>>(4)?,
        ))
    })? {
        let (id, kind, name, mime, bytes) = row?;
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        let agent = selected_agent(commands, &id)?;
        match kind.as_str() {
            "image" => agent.images.push(PromptImage { name, mime, data }),
            "file" => agent.files.push(PromptFile { name, mime, data }),
            _ => return Err(StoreError::Internal),
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/store/command_storage/agents/tests.rs"]
mod tests;
