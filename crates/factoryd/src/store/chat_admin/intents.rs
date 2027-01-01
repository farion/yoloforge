use super::*;
use crate::chat_tools::{Creation, IntentWrite, Write};
use factory_protocol::models::SubmitTaskWithModel;
#[cfg(test)]
#[path = "../../../tests/unit/store/chat_admin/intents.rs"]
mod tests;

impl IntentWrite {
    fn authorized(&self, own: &ChatAdminGrant) -> bool {
        own.revision == Revision(0) || allows(&own.permissions, &self.permission())
    }

    pub(crate) fn id(&self) -> RequestId {
        match &self.operation {
            Write::CreateIntent { body } => body.settings.submission.task.request_id,
            Write::SetDependencies { body, .. } => body.request_id,
        }
    }

    fn permission(&self) -> Permission {
        Permission {
            capability: Capability::Intents,
            resource: match &self.operation {
                Write::CreateIntent { .. } => "*".into(),
                Write::SetDependencies { resource, .. } => resource.to_string(),
            },
        }
    }
}

impl Creation {
    fn prepare(&self, project: ProjectId) -> Result<SubmitTaskWithModel> {
        let mut settings = self.settings.clone();
        let task = &mut settings.submission.task;
        require_project_scope(project, task.project_id)?;
        if task.id.is_some()
            || task.expected_revision != Revision(0)
            || task.requested_session.is_some()
            || settings.message_id.is_some()
            || settings.submission.edit_token.is_some()
            || !task.prompt.is_empty()
        {
            return Err(StoreError::Invalid("New Intent required; provide description and criteria instead of a separate prompt"));
        }
        line(&self.title, 120)?;
        if self.description.trim().is_empty() || self.acceptance_criteria.trim().is_empty() {
            return Err(StoreError::Invalid(
                "Description and acceptance criteria required",
            ));
        }
        task.prompt = format!(
            "{}\n\n{}\n\nAkzeptanzkriterien:\n{}",
            self.title, self.description, self.acceptance_criteria
        );
        Ok(settings)
    }
}

impl Store {
    pub(crate) fn chat_intent_write(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        command: CommandId,
        token: &str,
        request: IntentWrite,
    ) -> Result<Value> {
        let context = |db: &Transaction<'_>| {
            chat_tools::chat_context(db, runner, registration, command, token)
        };
        let (project, root) = {
            let mut lease = self.0.read().map_err(|_| StoreError::Internal)?;
            let db = lease.read_transaction()?;
            context(&db)?
        };
        let ticket = self.mutate_guarded(
            request.id(),
            &format!("chat.intent/{project}/{root}"),
            &request,
            None,
            |tx| {
                if context(tx)? != (project, root) {
                    return Err(StoreError::Forbidden("Chat context changed"));
                }
                line(&request.reason, 512)?;
                let own = grant(tx, root)?;
                let permission = request.permission();
                if !request.authorized(&own) {
                    return Err(StoreError::Forbidden("Intent permission missing"));
                }
                validate_permission(tx, project, &permission)
            },
            |tx| match &request.operation {
                Write::CreateIntent { body } => {
                    let settings = body.prepare(project)?;
                    let ticket = tasks::submit_configured(
                        tx,
                        &settings,
                        (&body.title, &body.description, &body.acceptance_criteria),
                    )?;
                    if !ticket.draft {
                        statistics::user_prompt(
                            tx,
                            request.id(),
                            "intent",
                            &ticket.id.to_string(),
                        )?;
                    }
                    Ok(ticket)
                }
                Write::SetDependencies { resource, body } => {
                    intent_no_release(tx, *resource)?;
                    intent_questions(tx, *resource)?;
                    scheduler::set_in(tx, *resource, body)
                }
            },
        )?;
        self.wake_scheduler();
        Ok(
            json!({"request_id":request.id(),"result":{"id":ticket.id,"key":ticket.key,"revision":ticket.revision,"status":ticket.status,"depends_on":ticket.depends_on}}),
        )
    }
}
