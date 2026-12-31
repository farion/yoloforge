use super::*;

// ---- Deferred Manual Turns ----
pub(in crate::store) fn save_deferred_turn(
    tx: &Transaction<'_>,
    root: CommandId,
    c: &RunnerCommand,
) -> Result<()> {
    let key = root.to_string();
    let mut stmt =
        tx.prepare("SELECT blob_digest FROM deferred_turn_attachments WHERE root_id=$1")?;
    let released = stmt
        .query_map([&key], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    tx.execute(
        "INSERT INTO deferred_manual_turns(root_id,command_id,stream_id,runner_id,ownership_epoch,kind,state,intent_key,created_ms)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)
         ON CONFLICT(root_id) DO UPDATE SET command_id=EXCLUDED.command_id,stream_id=EXCLUDED.stream_id,
            runner_id=EXCLUDED.runner_id,ownership_epoch=EXCLUDED.ownership_epoch,kind=EXCLUDED.kind,
            state=EXCLUDED.state,intent_key=EXCLUDED.intent_key,created_ms=EXCLUDED.created_ms",
        params![
            key,
            c.id.to_string(),
            c.stream_id.to_string(),
            c.runner_id.to_string(),
            c.ownership_epoch,
            super::super::command_storage::kind_name(c.kind),
            super::super::command_storage::state_name(c.state),
            c.intent_key,
            c.created_unix_ms,
        ],
    )?;
    tx.execute(
        "DELETE FROM deferred_turn_workspaces WHERE root_id=$1",
        [&key],
    )?;
    if let Some(w) = &c.workspace_spec {
        let harness = match w.setup.as_ref().map(|s| &s.harness) {
            None => None,
            Some(None) => Some(false),
            Some(Some(serde_json::Value::Object(m))) if m.is_empty() => Some(true),
            Some(Some(_)) => return Err(StoreError::Invalid("Unsupported deferred harness")),
        };
        let (tag_kind, tag_name) = match w.target_git.as_ref().and_then(|g| g.tag.as_ref()) {
            None => (None, None),
            Some(TargetTag::Named { name }) => (Some("named"), Some(name.clone())),
            Some(TargetTag::Patch) => (Some("patch"), None),
            Some(TargetTag::Minor) => (Some("minor"), None),
            Some(TargetTag::Major) => (Some("major"), None),
        };
        let cp = w.checkpoint.as_ref();
        let st = w.setup.as_ref();
        let git = w.target_git.as_ref();
        tx.execute(
            "INSERT INTO deferred_turn_workspaces(root_id,project_id,branch,base_branch,checkpoint_command,
                checkpoint_commit,checkpoint_sha256,checkpoint_bytes,setup_runner,setup_source,setup_path,
                setup_registration,setup_harness_enabled,git_present,git_resume,git_commit,git_commit_message,
                git_tag_kind,git_tag_name,git_push,git_remote)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)",
            params![
                key, w.project_id.to_string(), w.branch, w.base_branch,
                cp.map(|x| x.command_id.to_string()), cp.map(|x| x.commit.clone()),
                cp.map(|x| x.bundle_sha256.clone()), cp.map(|x| x.bundle_bytes),
                st.map(|x| x.runner_id.to_string()), st.map(|x| x.repository_source.clone()),
                st.map(|x| x.repository_path.clone()), st.map(|x| x.service_registration.clone()), harness,
                git.is_some(), git.map(|g| g.resume), git.map(|g| g.commit), git.and_then(|g| g.commit_message.clone()),
                tag_kind, tag_name, git.map(|g| g.push), git.and_then(|g| g.remote.clone()),
            ],
        )?;
    }
    tx.execute("DELETE FROM deferred_turn_agents WHERE root_id=$1", [&key])?;
    if let Some(a) = &c.agent_spec {
        let cont = a.continuation.as_ref();
        let ctx = a.profile.context_planning.as_ref();
        let tok = ctx.map(|p| match p.tokenizer {
            ContextTokenizer::Cl100kBase => "cl100k_base",
            ContextTokenizer::O200kBase => "o200k_base",
            ContextTokenizer::P50kBase => "p50k_base",
        });
        tx.execute(
            "INSERT INTO deferred_turn_agents(root_id,prompt_utf8,user_prompt_utf8,role,read_only,factory_handoff,
                discussion,manual_turn,defer_publication,repo_skills_selected,review_of,review_source,
                continuation_root,continuation_previous,toolchain,start_command,test_command,provider_id,
                model_id,context_tokenizer,context_knowledge_tokens,reasoning_variant)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22)",
            params![
                key, a.prompt.as_bytes(), a.user_prompt.as_ref().map(|s| s.as_bytes().to_vec()),
                a.role, a.read_only, a.factory_handoff, a.discussion, a.manual_turn, a.defer_publication,
                a.repo_skills.is_some(), a.review_of.map(|x| x.to_string()), a.review_source.map(|x| x.to_string()),
                cont.map(|x| x.root_command_id.to_string()), cont.map(|x| x.previous_command_id.to_string()),
                a.profile.toolchain, a.profile.start_command, a.profile.test_command, a.profile.provider_id,
                a.profile.model_id, tok, ctx.map(|p| p.knowledge_tokens), a.profile.reasoning_variant,
            ],
        )?;
        for (pos, skill) in a
            .repo_skills
            .as_deref()
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            tx.execute(
                "INSERT INTO deferred_turn_repo_skills(root_id,position,skill_id) VALUES($1,$2,$3)",
                params![key, pos, skill],
            )?;
        }
        for (pos, skill) in a.factory_skills.iter().enumerate() {
            tx.execute("INSERT INTO deferred_turn_factory_skills(root_id,position,skill_id,version) VALUES($1,$2,$3,$4)", params![key, pos, skill.id, skill.version])?;
        }
        for (pos, m) in a.local_mcps.iter().enumerate() {
            tx.execute("INSERT INTO deferred_turn_local_mcps(root_id,position,mcp_id,name,all_runners) VALUES($1,$2,$3,$4,$5)", params![key, pos, m.id, m.name, m.all_runners])?;
            for (apos, arg) in m.command.iter().enumerate() {
                tx.execute("INSERT INTO deferred_turn_mcp_arguments(root_id,mcp_position,position,argument) VALUES($1,$2,$3,$4)", params![key, pos, apos, arg])?;
            }
            for (excluded, runners) in [(false, &m.runners), (true, &m.excluded_runners)] {
                for (rpos, r) in runners.iter().enumerate() {
                    tx.execute("INSERT INTO deferred_turn_mcp_runners(root_id,mcp_position,excluded,position,runner_id) VALUES($1,$2,$3,$4,$5)", params![key, pos, excluded, rpos, r.to_string()])?;
                }
            }
        }
        for (pos, r) in a.remote_mcps.iter().enumerate() {
            tx.execute("INSERT INTO deferred_turn_remote_mcps(root_id,position,mcp_id,name,revision) VALUES($1,$2,$3,$4,$5)", params![key, pos, r.id, r.name, r.revision.0])?;
        }
        for (pos, img) in a.images.iter().enumerate() {
            let digest = store_blob(tx, &img.data)?;
            tx.execute("INSERT INTO deferred_turn_attachments(root_id,kind,position,name,mime,blob_digest) VALUES($1,'image',$2,$3,$4,$5)", params![key, pos, img.name, img.mime, digest])?;
        }
        for (pos, f) in a.files.iter().enumerate() {
            let digest = store_blob(tx, &f.data)?;
            tx.execute("INSERT INTO deferred_turn_attachments(root_id,kind,position,name,mime,blob_digest) VALUES($1,'file',$2,$3,$4,$5)", params![key, pos, f.name, f.mime, digest])?;
        }
    }
    super::super::relational::collect_input_blobs(tx, released)
}

pub(in crate::store) fn delete_deferred_turn(tx: &Transaction<'_>, root: CommandId) -> Result<()> {
    let mut stmt =
        tx.prepare("SELECT blob_digest FROM deferred_turn_attachments WHERE root_id=$1")?;
    let released = stmt
        .query_map([root.to_string()], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    tx.execute(
        "DELETE FROM deferred_manual_turns WHERE root_id=$1",
        [root.to_string()],
    )?;
    super::super::relational::collect_input_blobs(tx, released)
}

pub(in crate::store) fn purge_deferred_turn_inputs(
    tx: &Transaction<'_>,
    root_or_id: &str,
) -> Result<()> {
    let mut stmt = tx.prepare(
        "DELETE FROM deferred_turn_attachments WHERE root_id=$1
            OR root_id IN (SELECT root_id FROM deferred_manual_turns WHERE command_id=$1)
         RETURNING blob_digest",
    )?;
    let released = stmt
        .query_map([root_or_id], |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    super::super::relational::collect_input_blobs(tx, released)
}

pub(in crate::store) fn query_deferred_turns(
    db: &Connection,
    sql: &str,
    values: impl pg::Params,
    include_bytes: bool,
) -> Result<Vec<RunnerCommand>> {
    let mut stmt = db.prepare(sql)?;
    let roots = stmt
        .query_map(values, |r| r.get::<_, String>(0))?
        .collect::<pg::Result<Vec<_>>>()?;
    if roots.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = db.prepare(
        "SELECT root_id,command_id,stream_id,runner_id,ownership_epoch::text AS ownership_epoch,
            kind,state,intent_key,created_ms::text AS created_ms
         FROM deferred_manual_turns WHERE root_id=ANY($1::text[])",
    )?;
    let mut map = BTreeMap::new();
    for row in stmt.query_map([roots.clone()], |r| {
        Ok((
            r.get::<_, String>("root_id")?,
            RunnerCommand {
                id: id(r, "command_id")?,
                stream_id: id(r, "stream_id")?,
                runner_id: id(r, "runner_id")?,
                ownership_epoch: num(r, "ownership_epoch")?,
                kind: super::super::command_storage::read_kind(&r.get::<_, String>("kind")?)?,
                state: super::super::command_storage::read_state(&r.get::<_, String>("state")?)?,
                intent_key: r.get("intent_key")?,
                created_unix_ms: num(r, "created_ms")?,
                result: None,
                workspace_spec: None,
                agent_spec: None,
                agent_progress: None,
            },
        ))
    })? {
        let (root, cmd) = row?;
        map.insert(root, cmd);
    }
    let mut stmt = db.prepare(
        "SELECT root_id,project_id,branch,base_branch,checkpoint_command,checkpoint_commit,checkpoint_sha256,
            checkpoint_bytes::text AS checkpoint_bytes,setup_runner,setup_source,setup_path,setup_registration,
            setup_harness_enabled,git_present,git_resume,git_commit,git_commit_message,git_tag_kind,git_tag_name,
            git_push,git_remote FROM deferred_turn_workspaces WHERE root_id=ANY($1::text[])",
    )?;
    for row in stmt.query_map([roots.clone()], |r| {
        let setup = match opt_id::<RunnerId>(r, "setup_runner")? {
            Some(runner_id) => Some(ProjectSetup {
                runner_id,
                repository_source: r.get("setup_source")?,
                repository_path: r.get("setup_path")?,
                service_registration: r.get("setup_registration")?,
                harness: r
                    .get::<_, bool>("setup_harness_enabled")?
                    .then(|| serde_json::json!({})),
            }),
            None => None,
        };
        let checkpoint = match opt_id::<CommandId>(r, "checkpoint_command")? {
            Some(command_id) => Some(CheckpointImport {
                command_id,
                commit: r.get("checkpoint_commit")?,
                bundle_sha256: r.get("checkpoint_sha256")?,
                bundle_bytes: num(r, "checkpoint_bytes")?,
            }),
            None => None,
        };
        let target_git = if r.get::<_, bool>("git_present")? {
            let tag = match r.get::<_, Option<String>>("git_tag_kind")?.as_deref() {
                None => None,
                Some("named") => Some(TargetTag::Named {
                    name: r.get("git_tag_name")?,
                }),
                Some("patch") => Some(TargetTag::Patch),
                Some("minor") => Some(TargetTag::Minor),
                Some("major") => Some(TargetTag::Major),
                _ => return Err(pg::Error::Conversion),
            };
            Some(TargetGitPlan {
                resume: r.get("git_resume")?,
                commit: r.get("git_commit")?,
                commit_message: r.get("git_commit_message")?,
                tag,
                push: r.get("git_push")?,
                remote: r.get("git_remote")?,
            })
        } else {
            None
        };
        Ok((
            r.get::<_, String>("root_id")?,
            WorkspaceSpec {
                project_id: id(r, "project_id")?,
                branch: r.get("branch")?,
                base_branch: r.get("base_branch")?,
                setup,
                checkpoint,
                target_git,
            },
        ))
    })? {
        let (root, ws) = row?;
        if let Some(cmd) = map.get_mut(&root) {
            cmd.workspace_spec = Some(ws);
        }
    }
    let mut stmt = db.prepare(
        "SELECT root_id,prompt_utf8,user_prompt_utf8,role,read_only,factory_handoff,discussion,manual_turn,
            defer_publication,repo_skills_selected,review_of,review_source,continuation_root,continuation_previous,
            toolchain,start_command,test_command,provider_id,model_id,context_tokenizer,reasoning_variant,
            context_knowledge_tokens::text AS context_knowledge_tokens
         FROM deferred_turn_agents WHERE root_id=ANY($1::text[])",
    )?;
    for row in stmt.query_map([roots.clone()], |r| {
        let continuation = match opt_id::<CommandId>(r, "continuation_root")? {
            Some(root_command_id) => Some(SessionContinuation {
                root_command_id,
                previous_command_id: id(r, "continuation_previous")?,
            }),
            None => None,
        };
        let context_planning = match r.get::<_, Option<String>>("context_tokenizer")? {
            Some(name) => Some(ContextPlanning {
                tokenizer: match name.as_str() {
                    "cl100k_base" => ContextTokenizer::Cl100kBase,
                    "o200k_base" => ContextTokenizer::O200kBase,
                    "p50k_base" => ContextTokenizer::P50kBase,
                    _ => return Err(pg::Error::Conversion),
                },
                knowledge_tokens: num(r, "context_knowledge_tokens")?
                    .try_into()
                    .map_err(|_| pg::Error::Conversion)?,
            }),
            None => None,
        };
        Ok((
            r.get::<_, String>("root_id")?,
            AgentSpec {
                factory_handoff: r.get("factory_handoff")?,
                user_prompt: r
                    .get::<_, Option<Vec<u8>>>("user_prompt_utf8")?
                    .map(|b| String::from_utf8(b).map_err(|_| pg::Error::Conversion))
                    .transpose()?,
                discussion: r.get("discussion")?,
                manual_turn: r.get("manual_turn")?,
                defer_publication: r.get("defer_publication")?,
                repo_skills: r.get::<_, bool>("repo_skills_selected")?.then(Vec::new),
                factory_skills: Vec::new(),
                local_mcps: Vec::new(),
                remote_mcps: Vec::new(),
                files: Vec::new(),
                images: Vec::new(),
                role: r.get("role")?,
                review_of: opt_id(r, "review_of")?,
                review_source: opt_id(r, "review_source")?,
                read_only: r.get("read_only")?,
                continuation,
                prompt: String::from_utf8(r.get("prompt_utf8")?)
                    .map_err(|_| pg::Error::Conversion)?,
                profile: ExecutionProfile {
                    toolchain: r.get("toolchain")?,
                    start_command: r.get("start_command")?,
                    test_command: r.get("test_command")?,
                    provider_id: r.get("provider_id")?,
                    model_id: r.get("model_id")?,
                    reasoning_variant: r.get("reasoning_variant")?,
                    context_planning,
                },
            },
        ))
    })? {
        let (root, agent) = row?;
        if let Some(cmd) = map.get_mut(&root) {
            cmd.agent_spec = Some(agent);
        }
    }
    let mut stmt = db.prepare("SELECT root_id,skill_id FROM deferred_turn_repo_skills WHERE root_id=ANY($1::text[]) ORDER BY root_id,position")?;
    for row in stmt.query_map([roots.clone()], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (root, s) = row?;
        if let Some(spec) = map.get_mut(&root).and_then(|c| c.agent_spec.as_mut()) {
            if let Some(list) = &mut spec.repo_skills {
                list.push(s);
            }
        }
    }
    let mut stmt = db.prepare("SELECT root_id,skill_id,version FROM deferred_turn_factory_skills WHERE root_id=ANY($1::text[]) ORDER BY root_id,position")?;
    for row in stmt.query_map([roots.clone()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            FactorySkillRef {
                id: r.get(1)?,
                version: r.get(2)?,
            },
        ))
    })? {
        let (root, s) = row?;
        if let Some(spec) = map.get_mut(&root).and_then(|c| c.agent_spec.as_mut()) {
            spec.factory_skills.push(s);
        }
    }
    let mut mcp_idx = BTreeMap::new();
    let mut stmt = db.prepare("SELECT root_id,position,mcp_id,name,all_runners FROM deferred_turn_local_mcps WHERE root_id=ANY($1::text[]) ORDER BY root_id,position")?;
    for row in stmt.query_map([roots.clone()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, usize>(1)?,
            LocalMcp {
                id: r.get(2)?,
                name: r.get(3)?,
                all_runners: r.get(4)?,
                command: Vec::new(),
                runners: Vec::new(),
                excluded_runners: Vec::new(),
            },
        ))
    })? {
        let (root, pos, m) = row?;
        if let Some(spec) = map.get_mut(&root).and_then(|c| c.agent_spec.as_mut()) {
            mcp_idx.insert((root, pos), spec.local_mcps.len());
            spec.local_mcps.push(m);
        }
    }
    let mut stmt = db.prepare("SELECT root_id,mcp_position,argument FROM deferred_turn_mcp_arguments WHERE root_id=ANY($1::text[]) ORDER BY root_id,mcp_position,position")?;
    for row in stmt.query_map([roots.clone()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, usize>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (root, pos, arg) = row?;
        if let Some(&i) = mcp_idx.get(&(root.clone(), pos)) {
            if let Some(spec) = map.get_mut(&root).and_then(|c| c.agent_spec.as_mut()) {
                spec.local_mcps[i].command.push(arg);
            }
        }
    }
    let mut stmt = db.prepare("SELECT root_id,mcp_position,excluded,runner_id FROM deferred_turn_mcp_runners WHERE root_id=ANY($1::text[]) ORDER BY root_id,mcp_position,excluded,position")?;
    for row in stmt.query_map([roots.clone()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, usize>(1)?,
            r.get::<_, bool>(2)?,
            id::<RunnerId>(r, "runner_id")?,
        ))
    })? {
        let (root, pos, excluded, r) = row?;
        if let Some(&i) = mcp_idx.get(&(root.clone(), pos)) {
            if let Some(spec) = map.get_mut(&root).and_then(|c| c.agent_spec.as_mut()) {
                if excluded {
                    spec.local_mcps[i].excluded_runners.push(r);
                } else {
                    spec.local_mcps[i].runners.push(r);
                }
            }
        }
    }
    let mut stmt = db.prepare("SELECT root_id,mcp_id,name,revision::text AS revision FROM deferred_turn_remote_mcps WHERE root_id=ANY($1::text[]) ORDER BY root_id,position")?;
    for row in stmt.query_map([roots.clone()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            RemoteMcpRef {
                id: r.get(1)?,
                name: r.get(2)?,
                revision: Revision(num(r, "revision")?),
            },
        ))
    })? {
        let (root, r) = row?;
        if let Some(spec) = map.get_mut(&root).and_then(|c| c.agent_spec.as_mut()) {
            spec.remote_mcps.push(r);
        }
    }
    if include_bytes {
        let mut stmt = db.prepare(
            "SELECT a.root_id,a.kind,a.name,a.mime,b.content FROM deferred_turn_attachments a
             JOIN input_blobs b ON b.digest=a.blob_digest WHERE a.root_id=ANY($1::text[]) ORDER BY a.root_id,a.kind,a.position",
        )?;
        for row in stmt.query_map([roots.clone()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Vec<u8>>(4)?,
            ))
        })? {
            let (root, kind, name, mime, bytes) = row?;
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            if let Some(spec) = map.get_mut(&root).and_then(|c| c.agent_spec.as_mut()) {
                if kind == "image" {
                    spec.images.push(PromptImage { name, mime, data });
                } else {
                    spec.files.push(PromptFile { name, mime, data });
                }
            }
        }
    } else {
        let mut stmt = db.prepare(
            "SELECT root_id,kind,name,mime FROM deferred_turn_attachments WHERE root_id=ANY($1::text[]) ORDER BY root_id,kind,position",
        )?;
        for row in stmt.query_map([roots.clone()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })? {
            let (root, kind, name, mime) = row?;
            if let Some(spec) = map.get_mut(&root).and_then(|c| c.agent_spec.as_mut()) {
                if kind == "image" {
                    spec.images.push(PromptImage {
                        name,
                        mime,
                        data: String::new(),
                    });
                } else {
                    spec.files.push(PromptFile {
                        name,
                        mime,
                        data: String::new(),
                    });
                }
            }
        }
    }
    Ok(roots.into_iter().filter_map(|r| map.remove(&r)).collect())
}
