use super::*;

pub(super) fn wake_local_sync(wakeup: &local_copies::SyncWake, event: &FactoryEvent) {
    if event.kind == "project.sync" {
        if let Ok(project) = event.aggregate_id.parse() {
            wakeup.factory_changed(project);
        }
    }
}

pub(super) fn desktop_event_relevant(
    query: &factory_protocol::desktop_reads::ViewQuery,
    event: &FactoryEvent,
) -> bool {
    if event.kind.starts_with("project.") || event.payload.is_null() {
        return true;
    }
    if let (Some(project), Some(owner)) = (query.project, event.payload["project_id"].as_str()) {
        if project.to_string() != owner {
            return false;
        }
    }
    if let (Some(root), Some(owner)) = (query.session, event.payload["root_command_id"].as_str()) {
        if root.to_string() != owner
            && query
                .intent
                .is_none_or(|id| event.aggregate_id != id.to_string())
        {
            return false;
        }
    }
    true
}

pub(super) fn decode_thumbnail(
    bytes: Vec<u8>,
    max_texture_side: usize,
    resolution: (u32, u32),
) -> anyhow::Result<egui::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let decoded = reader.decode()?;
    let max_texture_side = u32::try_from(max_texture_side.max(1)).unwrap_or(u32::MAX);
    let (max_width, max_height) = (
        resolution.0.min(max_texture_side),
        resolution.1.min(max_texture_side),
    );
    let decoded = decoded.thumbnail(max_width, max_height).into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [decoded.width() as usize, decoded.height() as usize],
        decoded.as_raw(),
    ))
}

impl SnapshotStatus {
    pub(super) fn succeeded(&mut self) {
        self.can_retry = true;
    }

    pub(super) fn report_failure(&mut self, error: &ClientError) -> bool {
        let transient = match error {
            ClientError::Transport(_)
            | ClientError::RequestTimeout
            | ClientError::DesktopSnapshotTimeout => true,
            ClientError::Http { status, code, .. } => {
                status.is_server_error()
                    || status.as_u16() == 429
                    || (status.as_u16() == 404 && code.is_none())
            }
            ClientError::InvalidResponse
            | ClientError::DesktopReadTooLarge
            | ClientError::UnsupportedIntentState => false,
        };
        // Only an already established connection gets a grace attempt.
        !std::mem::take(&mut self.can_retry) || !transient
    }
}

pub(super) fn snapshot_retry_delay(online: bool, live_presence: bool) -> Option<Duration> {
    if online && live_presence {
        None
    } else {
        Some(Duration::from_secs(if online { 10 } else { 3 }))
    }
}

pub(super) async fn wait_for_snapshot(
    dirty: &mut tokio::sync::watch::Receiver<u64>,
    fallback: Option<Duration>,
    batch: Duration,
) {
    tokio::select! {
        _ = async {
            if let Some(delay)=fallback {tokio::time::sleep(delay).await;}
            else {std::future::pending::<()>().await;}
        } => {}
        changed = dirty.changed() => {
            if changed.is_ok() {
                // Fixed batching window: continuous events cannot postpone a
                // refresh forever. Consume only events preceding the request.
                tokio::time::sleep(batch).await;
                dirty.borrow_and_update();
            } else {
                if let Some(delay)=fallback {tokio::time::sleep(delay).await;}
                else {std::future::pending::<()>().await;}
            }
        }
    }
}

pub(crate) fn missing_chat(
    query: &desktop_reads::ViewQuery,
    error: &ClientError,
) -> Option<CommandId> {
    // The view endpoint also resolves Intents. A bare HTTP 404 from a proxy
    // or a missing different aggregate must never invalidate a chat tab.
    match error {
        ClientError::Http {
            status,
            code: Some(ErrorCode::NotFound),
            ..
        } if status.as_u16() == 404
            && query.view == "intent"
            && query.intent.is_none()
            && query.session.is_none() =>
        {
            query.direct
        }
        _ => None,
    }
}

pub(crate) fn snapshot_error(error: &ClientError) -> String {
    match error {
        ClientError::UnsupportedIntentState =>
            crate::tr!("Factory und Desktop-GUI für eindeutige Intent-Zustände gemeinsam aktualisieren.").into(),
        ClientError::Http { status, code: None, detail: Some(detail), .. } if status.as_u16() == 404 => {
            let path = detail.split_once(':').map_or(detail.as_str(), |(path, _)| path);
            crate::tr!("HTTP 404 für {path}. Serveradresse und Proxy-Routing prüfen.", path = path)
        }
        ClientError::Http { status, .. } if matches!(status.as_u16(), 401 | 403) =>
            crate::tr!("Zugang zum Server abgelehnt. Unter „Verbindung …“ Serveradresse und Zugangstoken prüfen; ein Projekt muss dafür noch nicht eingerichtet sein.").into(),
        _ => error.to_string(),
    }
}
