use super::*;

pub(super) fn wake_local_sync(wakeup: &tokio::sync::Notify, event: &FactoryEvent) {
    if event.kind == "project.sync" {
        wakeup.notify_one();
    }
}

pub(super) fn desktop_event_relevant(query: &factory_protocol::desktop_reads::ViewQuery,event: &FactoryEvent) -> bool {
    if event.kind.starts_with("project.") || event.payload.is_null() { return true; }
    if let (Some(project),Some(owner))=(query.project,event.payload["project_id"].as_str()) {
        if project.to_string()!=owner { return false; }
    }
    if let (Some(root),Some(owner))=(query.session,event.payload["root_command_id"].as_str()) {
        if root.to_string()!=owner && query.intent.is_none_or(|id|event.aggregate_id!=id.to_string()) { return false; }
    }
    true
}

pub(super) fn decode_preview(
    bytes: Vec<u8>,
    full: bool,
    max_texture_side: usize,
) -> anyhow::Result<egui::ColorImage> {
    let mut reader =
        image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let decoded = reader.decode()?;
    let max_texture_side = u32::try_from(max_texture_side.max(1)).unwrap_or(u32::MAX);
    let (max_width, max_height) = if full {
        (max_texture_side, max_texture_side)
    } else {
        (256.min(max_texture_side), 192.min(max_texture_side))
    };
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
            ClientError::Transport | ClientError::RequestTimeout | ClientError::DesktopSnapshotTimeout => true,
            ClientError::Http { status, code, .. } =>
                status.is_server_error() || status.as_u16() == 429
                    || (status.as_u16() == 404 && code.is_none()),
            ClientError::InvalidResponse | ClientError::DesktopReadTooLarge
                | ClientError::UnsupportedIntentState => false,
        };
        // Only an already established connection gets a grace attempt.
        !std::mem::take(&mut self.can_retry) || !transient
    }
}

pub(super) fn snapshot_retry_delay(online:bool,live_presence:bool)->Option<Duration> {
    if online && live_presence {None}
    else {Some(Duration::from_secs(if online {10} else {3}))}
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

pub(super) fn snapshot_error(error: &ClientError) -> String {
    match error {
        ClientError::UnsupportedIntentState =>
            crate::tr!("Factory und Desktop-GUI für eindeutige Intent-Zustände gemeinsam aktualisieren.").into(),
        ClientError::Http { status, .. } if status.as_u16() == 404 =>
            crate::tr!("Desktop-API antwortet mit HTTP 404 (/v1/desktop/snapshot). Bei einer zuvor funktionierenden Verbindung das Proxy-Routing und den Factory-Healthcheck prüfen. Bei einer neuen Verbindung auch die Serveradresse und Factory-Version prüfen.").into(),
        ClientError::Http { status, .. } if matches!(status.as_u16(), 401 | 403) =>
            crate::tr!("Zugang zum Server abgelehnt. Unter „Verbindung …“ Serveradresse und Zugangstoken prüfen; ein Projekt muss dafür noch nicht eingerichtet sein.").into(),
        ClientError::Transport =>
            crate::tr!("Server nicht erreichbar. Unter „Verbindung …“ einen vorhandenen Server wählen oder eine lokale Factory starten. Die Verbindung wird automatisch erneut geprüft.").into(),
        _ => error.to_string(),
    }
}
