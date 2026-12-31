use super::*;

pub(super) fn render_note(note: &KnowledgeNote) -> String {
    format!(
        "\n[Knowledge {} revision {} | branch: {}]\n{}\nSource: {}\n{}\n",
        note.id,
        note.revision.0,
        note.branch.as_deref().unwrap_or("project-wide"),
        note.title,
        note.source,
        note.content
    )
}

pub(super) fn validate_plan(profile: &ExecutionProfile) -> Result<()> {
    if profile
        .context_planning
        .as_ref()
        .is_some_and(|p| p.knowledge_tokens > 16384)
    {
        return Err(StoreError::Invalid("Knowledge token budget exceeds 16384"));
    }
    Ok(())
}

fn branch(value: &str) -> Result<()> {
    line(value, 240)?;
    if value == "HEAD"
        || value == "@"
        || value.starts_with('-')
        || value.ends_with('.')
        || value.contains("..")
        || value.contains("@{")
        || value
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\'))
        || value
            .split('/')
            .any(|p| p.is_empty() || p.starts_with('.') || p.ends_with(".lock"))
    {
        return Err(StoreError::Invalid("Invalid knowledge branch name"));
    }
    Ok(())
}

fn scope(tx: &Transaction<'_>, project: ProjectId, ticket: Option<TicketId>) -> Result<()> {
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM active_projects WHERE id=$1)",
        [project.to_string()],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(StoreError::NotFound);
    }
    if let Some(ticket) = ticket {
        let valid: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM tickets WHERE id=$1 AND project_id=$2)",
            params![ticket.to_string(), project.to_string()],
            |r| r.get(0),
        )?;
        if !valid {
            return Err(StoreError::Invalid(
                "Knowledge ticket belongs to another project or is missing",
            ));
        }
    }
    Ok(())
}

impl Store {
    pub fn knowledge_note(&self, id: KnowledgeId) -> Result<KnowledgeNote> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        super::catalog_storage::load_knowledge(&db, id)?.ok_or(StoreError::NotFound)
    }
    pub fn create_knowledge(&self, body: CreateKnowledge) -> Result<KnowledgeNote> {
        self.mutate(body.request_id, "knowledge.create", &body, |tx| {
            Self::create_knowledge_in(tx, &body)
        })
    }
    pub(super) fn create_knowledge_in(
        tx: &Transaction<'_>,
        body: &CreateKnowledge,
    ) -> Result<KnowledgeNote> {
        scope(tx, body.project_id, body.ticket_id)?;
        if let Some(value) = &body.branch {
            branch(value)?;
        }
        line(&body.title, 160)?;
        line(&body.source, 512)?;
        if body.content.trim().is_empty()
            || body.content.len() > 4096
            || body
                .content
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            || body.priority > 9
        {
            return Err(StoreError::Invalid("Invalid knowledge content or priority"));
        }
        if let Some(command) = body.source_command {
            let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=$1 AND s.project_id=$2)",params![command.to_string(),body.project_id.to_string()],|r|r.get(0))?;
            if !valid {
                return Err(StoreError::Invalid(
                    "Knowledge source command belongs to another project or is missing",
                ));
            }
            if let Some(branch) = &body.branch {
                let source_branch:String=tx.query_row("SELECT s.branch FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=$1",[command.to_string()],|r|r.get(0))?;
                if *branch != source_branch {
                    return Err(StoreError::Invalid(
                        "Knowledge branch differs from source command workstream",
                    ));
                }
            }
        }
        let mut previous = if let Some(replacement) = &body.supersedes {
            let old = super::catalog_storage::load_knowledge(tx, replacement.id)?
                .ok_or(StoreError::NotFound)?;
            if old.project_id != body.project_id
                || old.ticket_id != body.ticket_id
                || old.branch != body.branch
            {
                return Err(StoreError::Invalid(
                    "Replacement must preserve project, ticket and branch scope",
                ));
            }
            if old.revision != replacement.expected_revision {
                return Err(StoreError::RevisionConflict(old.revision));
            }
            if old.retired || old.superseded_by.is_some() {
                return Err(StoreError::WorkConflict);
            }
            Some(old)
        } else {
            None
        };
        let note = KnowledgeNote {
            branch: body.branch.clone(),
            supersedes: body.supersedes.as_ref().map(|r| r.id),
            superseded_by: None,
            id: KnowledgeId::new(),
            project_id: body.project_id,
            ticket_id: body.ticket_id,
            revision: Revision(1),
            title: body.title.clone(),
            content: body.content.clone(),
            source: body.source.clone(),
            source_command: body.source_command,
            priority: body.priority,
            retired: false,
            created_unix_ms: super::super::unix_ms(),
        };
        super::catalog_storage::save_knowledge(tx, &note)?;
        if let Some(old) = &mut previous {
            old.retired = true;
            old.superseded_by = Some(note.id);
            old.revision.0 += 1;
            super::catalog_storage::save_knowledge(tx, old)?;
            event(tx, "knowledge.superseded", old.id.to_string(), old)?;
        }
        event(tx, "knowledge.created", note.id.to_string(), &note)?;
        Ok(note)
    }
    pub fn retire_knowledge(
        &self,
        id: KnowledgeId,
        body: RetireKnowledge,
    ) -> Result<KnowledgeNote> {
        self.mutate(
            body.request_id,
            &format!("knowledge.retire/{id}"),
            &body,
            |tx| {
                let mut note =
                    super::catalog_storage::load_knowledge(tx, id)?.ok_or(StoreError::NotFound)?;
                if note.revision != body.expected_revision {
                    return Err(StoreError::RevisionConflict(note.revision));
                }
                if !note.retired {
                    note.retired = true;
                    note.revision.0 += 1;
                    super::catalog_storage::save_knowledge(tx, &note)?;
                    event(tx, "knowledge.retired", id.to_string(), &note)?;
                }
                Ok(note)
            },
        )
    }
    /// Bounded newest-first view, including retired provenance. Full history is in events.
    pub fn knowledge(&self, project: ProjectId) -> Result<Vec<KnowledgeNote>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        scope(&tx, project, None)?;
        super::catalog_storage::query_knowledge(
            &tx,
            "WHERE k.project_id=$1 ORDER BY k.rowid DESC NULLS LAST LIMIT 200",
            [project.to_string()],
        )
    }
    pub fn knowledge_context(
        &self,
        project: ProjectId,
        ticket: Option<TicketId>,
        budget: usize,
    ) -> Result<KnowledgeContext> {
        self.knowledge_context_for_branch(project, ticket, None, budget)
    }
    pub fn knowledge_context_for_branch(
        &self,
        project: ProjectId,
        ticket: Option<TicketId>,
        selected_branch: Option<&str>,
        budget: usize,
    ) -> Result<KnowledgeContext> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        scope(&tx, project, ticket)?;
        Self::select_knowledge(
            &tx,
            project,
            &ticket.into_iter().collect::<Vec<_>>(),
            selected_branch,
            budget,
        )
    }
    pub(super) fn select_knowledge(
        tx: &Transaction<'_>,
        project: ProjectId,
        tickets: &[TicketId],
        selected_branch: Option<&str>,
        budget: usize,
    ) -> Result<KnowledgeContext> {
        if budget > 16384 {
            return Err(StoreError::Invalid("Knowledge budget exceeds 16384 bytes"));
        }
        if let Some(value) = selected_branch {
            branch(value)?;
        }
        let project_value = super::relational::load_project(tx, project)?;
        let plan = project_value.profile.context_planning;
        let tokenizer = plan.as_ref().map(|p| tokenizer(p.tokenizer)).transpose()?;
        // Filter scope in SQL before limiting; unrelated ticket notes cannot crowd out project notes.
        let ticket_ids = tickets.iter().map(ToString::to_string).collect::<Vec<_>>();
        let filter = "k.project_id=$1 AND k.retired=0 AND (k.ticket_id IS NULL OR k.ticket_id=ANY($2::text[])) AND (k.branch IS NULL OR k.branch=$3)";
        let total: usize = tx.query_row(
            &format!("SELECT count(*) FROM knowledge k WHERE {filter}"),
            params![project.to_string(), ticket_ids.clone(), selected_branch],
            |r| r.get(0),
        )?;
        let rows = super::catalog_storage::query_knowledge(
            tx,
            &format!("WHERE {filter} ORDER BY k.priority DESC NULLS LAST,k.rowid DESC NULLS LAST LIMIT 256"),
            params![project.to_string(), ticket_ids, selected_branch],
        )?;
        let mut context = KnowledgeContext {
            token_plan: plan.as_ref().map(|p| ContextTokenCount {
                tokenizer: p.tokenizer,
                tokens: 0,
                budget_tokens: p.knowledge_tokens,
            }),
            notes: Vec::new(),
            text: String::new(),
            budget_bytes: budget,
            omitted: total,
        };
        for note in rows {
            let item = render_note(&note);
            if context.text.len() + item.len() <= budget {
                let tokens = tokenizer
                    .as_ref()
                    .map(|t| t.encode_ordinary(&format!("{}{item}", context.text)).len());
                if tokens
                    .zip(plan.as_ref())
                    .is_some_and(|(count, p)| count > p.knowledge_tokens)
                {
                    continue;
                }
                context.text.push_str(&item);
                if let (Some(count), Some(plan)) = (tokens, &mut context.token_plan) {
                    plan.tokens = count;
                }
                context.notes.push(note);
                context.omitted -= 1;
            }
        }
        Ok(context)
    }
}

fn tokenizer(kind: ContextTokenizer) -> Result<&'static tiktoken_rs::CoreBPE> {
    use std::sync::OnceLock;
    static CL: OnceLock<tiktoken_rs::CoreBPE> = OnceLock::new();
    static O: OnceLock<tiktoken_rs::CoreBPE> = OnceLock::new();
    static P: OnceLock<tiktoken_rs::CoreBPE> = OnceLock::new();
    let (cache, build): (_, fn() -> anyhow::Result<tiktoken_rs::CoreBPE>) = match kind {
        ContextTokenizer::Cl100kBase => (&CL, tiktoken_rs::cl100k_base),
        ContextTokenizer::O200kBase => (&O, tiktoken_rs::o200k_base),
        ContextTokenizer::P50kBase => (&P, tiktoken_rs::p50k_base),
    };
    if cache.get().is_none() {
        let value = build().map_err(|_| StoreError::Internal)?;
        let _ = cache.set(value);
    }
    cache.get().ok_or(StoreError::Internal)
}
