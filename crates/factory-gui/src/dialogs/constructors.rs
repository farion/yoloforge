use super::*;

impl Dialog {
    pub fn project_settings(project: ProjectId) -> Self {
        Self::ProjectSettings(Box::new(crate::project_settings::ProjectSettings::new(
            project,
        )))
    }

    pub(crate) fn persist_drafts(&self, app: &mut App) {
        match self {
            Self::Task(task) => task.persist(app),
            Self::Form(form) => form.persist(app),
            Self::ProjectSettings(settings) => settings.persist(app),
            _ => {}
        }
    }

    pub fn connection(server: String) -> Self {
        Self::Connection {
            server,
            token: String::new(),
        }
    }

    pub fn task(server: String, project: ProjectId, ticket: Option<&Ticket>) -> Self {
        Self::Task(Box::new(TaskDialog {
            choices: Default::default(),
            dependency_search: String::new(),
            direct_action: None,
            direct_conversion: None,
            advanced: false,
            local_task: None,
            local_done: false,
            session_prompt: false,
            read_only: false,
            payloads_complete: true,
            id: RequestId::new(),
            image_keys: vec![],
            preparing_attachments: BTreeMap::new(),
            focused: false,
            draft: TaskDraft {
                depends_on: ticket
                    .filter(|t| !t.depends_on.is_empty())
                    .map(|t| t.depends_on.clone()),
                reasoning: Default::default(),
                base: None,
                queue_resolution: None,
                edit_token: None,
                server,
                project,
                ticket: ticket.map(|t| t.id),
                revision: ticket.map_or(Revision(0), |t| t.revision),
                prompt: ticket.map_or_else(String::new, |t| {
                    t.prompt.clone().unwrap_or_else(|| t.description.clone())
                }),
                images: ticket.map_or_else(Vec::new, |t| t.images.clone()),
                files: ticket.map_or_else(Vec::new, |t| t.files.clone()),
                clipboard_images: Vec::new(),
                requested_session: ticket.and_then(|t| t.requested_session),
                requested_runner: ticket.and_then(|t| t.requested_runner),
                include_project_knowledge: ticket.is_none(),
                grill_me: None,
                local_mcps: None,
                implementer: None,
                model_loaded: false,
            },
            dirty: false,
            restoring_draft: false,
            error: None,
            request: None,
            delete_confirmation: None,
            submit_action: TaskSubmitAction::Queue,
            mcp_check: None,
            mcp_prompt_check: None,
            keep_queued: false,
            history: TaskHistory::default(),
            model: Default::default(),
        }))
    }

    pub fn task_read_only(
        server: String,
        project: ProjectId,
        ticket: &Ticket,
        complete: bool,
    ) -> Self {
        let mut dialog = Self::task(server, project, Some(ticket));
        if let Self::Task(task) = &mut dialog {
            task.read_only = true;
            task.payloads_complete = complete;
        }
        dialog
    }

    pub fn form(title: &str, help: &str, method: &str, path: String, body: Value) -> Self {
        Self::Form(FormDialog {
            follow_up_archive: None,
            settings_baseline: None,
            draft_delete: None,
            id: RequestId::new(),
            title: title.into(),
            help: help.into(),
            method: method.into(),
            path,
            body,
            request: None,
            error: None,
            folder_picker: None,
            logo_picker: Default::default(),
        })
    }

    pub fn read(title: String, request: u64, path: String) -> Self {
        Self::Read {
            title,
            request,
            path,
        }
    }

    pub(crate) fn local_copy(project: ProjectId) -> Self {
        Self::LocalCopy {
            project,
            confirm_remove: false,
        }
    }
}
