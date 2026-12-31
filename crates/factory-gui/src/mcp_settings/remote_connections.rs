use super::*;

impl RemoteConnections {
    pub(super) const REFRESH: Duration = Duration::from_secs(60);

    pub(super) fn status(&self, entry: &factory_core::RemoteMcpRef) -> ConnectionStatus {
        self.results
            .get(&entry.id)
            .filter(|(revision, _, _)| *revision == entry.revision)
            .map_or(ConnectionStatus::Unchecked, |(_, status, _)| *status)
    }

    pub(super) fn record(
        &mut self,
        entry: &factory_core::RemoteMcpRef,
        status: ConnectionStatus,
        now: Instant,
    ) {
        self.results
            .insert(entry.id.clone(), (entry.revision, status, now));
    }

    pub(super) fn update(
        &mut self,
        ui: &egui::Ui,
        app: &mut App,
        entries: &[factory_core::RemoteMcpRef],
    ) {
        let now = Instant::now();
        self.results.retain(|id, (revision, _, _)| {
            entries
                .iter()
                .any(|entry| entry.id == *id && entry.revision == *revision)
        });
        let finished = self
            .pending
            .keys()
            .copied()
            .filter(|request| app.responses.contains_key(request))
            .collect::<Vec<_>>();
        for request in finished {
            let entry = self.pending.remove(&request).expect("pending request");
            let result = app.responses.remove(&request).expect("completed request");
            if entries
                .iter()
                .any(|saved| saved.id == entry.id && saved.revision == entry.revision)
            {
                let status = match result {
                    Ok(value) if value["status"] == "connected" => ConnectionStatus::Connected,
                    Ok(_) => ConnectionStatus::Disconnected,
                    // Don't turn a cached result red just because the Factory is unreachable.
                    Err(_) => self.status(&entry),
                };
                self.record(&entry, status, now);
            }
        }
        if !app.online {
            return;
        }
        for reference in entries {
            if self.pending.len() >= 3 {
                break;
            }
            if self.pending.values().any(|entry| entry.id == reference.id) {
                continue;
            }
            if let Some((_, _, checked)) = self.results.get(&reference.id) {
                let remaining = Self::REFRESH.saturating_sub(now.duration_since(*checked));
                if !remaining.is_zero() {
                    ui.ctx().request_repaint_after(remaining);
                    continue;
                }
            }
            let request = ephemeral(
                app,
                "POST",
                format!("{REMOTE}/{}/test", reference.id),
                Value::Null,
            );
            self.pending.insert(request, reference.clone());
        }
    }
}

impl RemoteDraft {
    pub(super) fn body(&self) -> SaveRemoteMcp {
        SaveRemoteMcp {
            expected_revision: self.revision,
            name: self.name.clone(),
            url: self.url.clone(),
            auth: self.auth.clone(),
            key: (!self.key.is_empty() && matches!(self.auth, RemoteMcpAuth::Header { .. }))
                .then(|| self.key.clone()),
            remove_key: false,
        }
    }

    pub(super) fn new() -> Self {
        Self {
            id: new_mcp_id(),
            revision: factory_core::Revision(0),
            name: String::new(),
            url: String::new(),
            auth: RemoteMcpAuth::None,
            has_key: false,
            key: String::new(),
            auth_view: AuthView::Unchecked,
            manual_chosen: false,
        }
    }

    pub(super) fn from_entry(entry: &RemoteMcp) -> Self {
        Self {
            id: entry.reference.id.clone(),
            revision: entry.reference.revision,
            name: entry.reference.name.clone(),
            url: entry.url.clone(),
            auth: entry.auth.clone(),
            has_key: entry.has_key,
            auth_view: AuthView::Saved,
            ..Self::new()
        }
    }

    pub(super) fn valid(&self) -> bool {
        self.invalid_reason().is_none()
    }

    pub(super) fn invalid_reason(&self) -> Option<&'static str> {
        self.name.trim().is_empty().then_some(crate::tr!("Gib einen Namen ein."))
            .or((!self.url.starts_with("https://")).then_some(crate::tr!("Der Endpunkt muss mit https:// beginnen.")))
            .or((self.auth_view == AuthView::Unchecked).then_some(crate::tr!("Prüfe zuerst die vom MCP angebotene Authentifizierung.")))
            .or((self.auth_view == AuthView::Manual && !self.manual_chosen).then_some(crate::tr!("Wähle eine Authentifizierungsmethode aus.")))
            .or_else(|| match &self.auth {
                RemoteMcpAuth::None => None,
                RemoteMcpAuth::Header { name, .. } => name.trim().is_empty().then_some(crate::tr!("Gib den Namen des Authentifizierungs-Headers ein.")),
                RemoteMcpAuth::OAuth {
                    client_id,
                    authorization_url,
                    token_url,
                    redirect_uri,
                    ..
                } => {
                    client_id.trim().is_empty().then_some(crate::tr!("Gib die OAuth-Client-ID ein."))
                        .or((![authorization_url, token_url].iter().all(|url| url.starts_with("https://")))
                            .then_some(crate::tr!("OAuth-Autorisierungs- und Token-URL müssen mit https:// beginnen.")))
                        .or((redirect_uri != MCP_OAUTH_LOOPBACK_REDIRECT && !redirect_uri.starts_with("https://"))
                            .then_some(crate::tr!("Verwende für die OAuth-Weiterleitung eine HTTPS-Adresse oder die vorgegebene lokale Adresse.")))
                }
            })
    }
}

impl RemoteEditor {
    pub(super) fn update(&mut self, ui: &mut egui::Ui, app: &mut App) -> bool {
        let mut changed = false;
        let mut discovered_oauth = false;
        if let Some((request, id, url)) = self.discovery.clone() {
            if let Some(result) = app.responses.remove(&request) {
                self.discovery = None;
                if let Some(draft) = self
                    .draft
                    .as_mut()
                    .filter(|draft| draft.id == id && draft.url == url)
                {
                    match result.ok().and_then(|value| {
                        serde_json::from_value::<RemoteMcpAuthDiscovery>(value).ok()
                    }) {
                        Some(RemoteMcpAuthDiscovery::Open) => {
                            draft.auth = RemoteMcpAuth::None;
                            draft.auth_view = AuthView::Open;
                            self.status = Some(true);
                        }
                        Some(RemoteMcpAuthDiscovery::OAuth { mut auth }) => {
                            if let (
                                RemoteMcpAuth::OAuth {
                                    client_id,
                                    redirect_uri,
                                    authorization_url,
                                    token_url,
                                    ..
                                },
                                RemoteMcpAuth::OAuth {
                                    client_id: prior_id,
                                    redirect_uri: prior_redirect,
                                    authorization_url: prior_auth,
                                    token_url: prior_token,
                                    ..
                                },
                            ) = (&mut auth, &draft.auth)
                            {
                                if authorization_url == prior_auth && token_url == prior_token {
                                    if client_id.is_empty()
                                        || (draft.revision.0 > 0
                                            && redirect_uri == prior_redirect
                                            && !prior_id.is_empty())
                                    {
                                        client_id.clone_from(prior_id);
                                    }
                                    if redirect_uri.is_empty() {
                                        redirect_uri.clone_from(prior_redirect);
                                    }
                                }
                            }
                            draft.auth = auth;
                            draft.auth_view = AuthView::OAuth;
                            discovered_oauth = true;
                        }
                        Some(RemoteMcpAuthDiscovery::Unknown) => {
                            draft.auth_view = AuthView::Manual;
                            draft.manual_chosen = false;
                            self.status = Some(false);
                        }
                        _ => self.status = Some(false),
                    }
                }
            }
        }
        if discovered_oauth && app.online {
            self.start_oauth(app);
        }
        if let Some(result) = self.oauth_start.and_then(|id| app.responses.remove(&id)) {
            self.oauth_start = None;
            let listener = self.oauth_listener.take();
            if result.is_err() {
                eprintln!(
                    "MCP OAuth: Factory did not accept or answer the browser preparation request"
                );
            }
            if let Some((url, attempt)) = result
                .ok()
                .and_then(|v| {
                    Some((
                        v["url"].as_str()?.to_owned(),
                        v["attempt"].as_str()?.to_owned(),
                    ))
                })
                .filter(|(url, attempt)| url.starts_with("https://") && attempt.len() == 43)
            {
                let loopback =
                    listener.map(|listener| oauth_loopback::receive(listener, attempt.clone()));
                let loopback = match loopback.transpose() {
                    Ok(loopback) => loopback,
                    Err(_) => {
                        eprintln!("MCP OAuth: local callback listener could not start");
                        self.status = Some(false);
                        return changed;
                    }
                };
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                let now = Instant::now();
                self.oauth_wait = Some(OAuthWait {
                    attempt,
                    until: now + Duration::from_secs(600),
                    poll_at: now,
                    request: None,
                    loopback,
                });
            } else {
                self.status = Some(false);
            }
        }
        if let Some(wait) = &mut self.oauth_wait {
            let now = Instant::now();
            if let Some(result) = wait.request.and_then(|id| app.responses.remove(&id)) {
                wait.request = None;
                if let Ok(value) = result {
                    match value["status"].as_str() {
                        Some("verified") => {
                            self.verified_attempt = Some(wait.attempt.clone());
                            self.status = Some(true);
                            self.oauth_wait = None;
                        }
                        Some("connected") => {
                            self.oauth_wait = None;
                            let new = serde_json::from_value::<RemoteMcp>(value["entry"].clone())
                                .ok()
                                .filter(|e| {
                                    e.has_key
                                        && self
                                            .draft
                                            .as_ref()
                                            .is_some_and(|d| d.id == e.reference.id)
                                });
                            if let Some(new) = new {
                                if let Some(entry) =
                                    self.entries.saved.as_mut().and_then(|entries| {
                                        entries
                                            .iter_mut()
                                            .find(|e| e.reference.id == new.reference.id)
                                    })
                                {
                                    *entry = new.clone();
                                }
                                self.draft = Some(RemoteDraft::from_entry(&new));
                                app.notice_success(crate::tr!("OAuth-Anmeldung gespeichert. Verbindung kann jetzt getestet werden."));
                            } else {
                                app.notice(crate::tr!("OAuth-Anmeldung abgeschlossen, aber der MCP-Eintrag wurde geändert."));
                            }
                        }
                        Some("failed") => {
                            self.oauth_wait = None;
                            self.status = Some(false);
                        }
                        _ => {}
                    }
                }
            }
            if let Some(wait) = &mut self.oauth_wait {
                if now >= wait.until {
                    self.oauth_wait = None;
                    self.status = Some(false);
                } else {
                    if app.online && wait.request.is_none() {
                        if let Some(callback) = wait
                            .loopback
                            .as_mut()
                            .and_then(|receiver| receiver.try_recv().ok())
                        {
                            wait.loopback = None;
                            if let Some(draft) = &self.draft {
                                wait.request = Some(ephemeral(
                                    app,
                                    "POST",
                                    format!("{REMOTE}/{}/oauth/complete", draft.id),
                                    json!(callback),
                                ));
                                wait.poll_at = now;
                            }
                        }
                    }
                    if app.online && wait.request.is_none() && wait.poll_at <= now {
                        if let Some(draft) = &self.draft {
                            wait.request = Some(ephemeral(
                                app,
                                "POST",
                                format!("{REMOTE}/{}/oauth/status", draft.id),
                                json!({"attempt":wait.attempt}),
                            ));
                            wait.poll_at = now + Duration::from_secs(2);
                        }
                    }
                    ui.ctx().request_repaint_after(Duration::from_secs(2));
                }
            }
        }
        if let Some(value) = self.save.and_then(|id| app.responses.remove(&id)) {
            self.save = None;
            match value
                .ok()
                .and_then(|v| serde_json::from_value::<RemoteMcp>(v).ok())
            {
                Some(entry) => {
                    self.connections.record(
                        &entry.reference,
                        ConnectionStatus::Connected,
                        Instant::now(),
                    );
                    let items = self.entries.saved.get_or_insert_with(Vec::new);
                    items.retain(|other| other.reference.id != entry.reference.id);
                    items.push(entry.clone());
                    items.sort_by(|a, b| a.reference.id.cmp(&b.reference.id));
                    self.draft = Some(RemoteDraft::from_entry(&entry));
                    self.status = None;
                    app.notice_success(crate::tr!("Remote-MCP gespeichert."));
                    self.verified_attempt = None;
                    changed = true;
                }
                None => {
                    if self.verified_attempt.take().is_some() {
                        self.status = Some(false);
                    }
                    app.notice_error(crate::tr!("Remote-MCP konnte nicht gespeichert werden. Bei unklarer Zustellung zuerst neu laden."));
                }
            }
        }
        if let Some(value) = self.test.and_then(|id| app.responses.remove(&id)) {
            self.test = None;
            self.status = Some(value.is_ok_and(|v| v["status"] == "connected"));
        }
        self.entries.refresh(ui, app, REMOTE);
        changed
    }

    pub(super) fn busy(&self) -> bool {
        self.save.is_some()
            || self.test.is_some()
            || self.oauth_start.is_some()
            || self.oauth_wait.is_some()
            || self.discovery.is_some()
    }

    pub(super) fn start_oauth(&mut self, app: &mut App) {
        let Some(draft) = self.draft.as_ref().filter(|draft| draft.valid()) else {
            eprintln!("MCP OAuth: discovery did not provide complete client settings");
            self.status = Some(false);
            return;
        };
        if uses_loopback(&draft.auth) {
            match oauth_loopback::bind() {
                Ok(listener) => self.oauth_listener = Some(listener),
                Err(error) => {
                    eprintln!(
                        "MCP OAuth: local callback port could not be bound ({:?})",
                        error.kind()
                    );
                    self.status = Some(false);
                    return;
                }
            }
        }
        self.oauth_start = Some(ephemeral(
            app,
            "POST",
            format!("{REMOTE}/{}/oauth/prepare", draft.id),
            json!(draft.body()),
        ));
        self.status = None;
    }

    pub(super) fn fields(&mut self, ui: &mut egui::Ui, app: &mut App) {
        let blocked = design::offline(app.online).or(design::pending(self.busy()));
        let editable = blocked.is_none();
        ui.scope(|ui| {
            if let Some(draft) = &mut self.draft {
                design::settings_field(ui, "Name", |ui| {
                    ui.add_enabled(editable, design::singleline(&mut draft.name).char_limit(80));
                });
                design::settings_field(ui, crate::tr!("HTTPS-Endpunkt"), |ui| {
                    if ui
                        .add_enabled(
                            editable,
                            design::singleline(&mut draft.url)
                                .hint_text(design::input_hint("https://example.org/mcp"))
                                .char_limit(1024),
                        )
                        .changed()
                    {
                        draft.auth_view = AuthView::Unchecked;
                        draft.auth = RemoteMcpAuth::None;
                        draft.key.clear();
                        self.status = None;
                        self.verified_attempt = None;
                    }
                });
                if design::button(
                    ui,
                    egui::Button::new(crate::tr!("Authentifizierung prüfen")),
                    blocked.or((!draft.url.starts_with("https://")
                        || draft.name.trim().is_empty())
                    .then_some(crate::tr!("Gib einen Namen und einen HTTPS-Endpunkt ein."))),
                )
                .clicked()
                {
                    if (draft.auth_view == AuthView::Manual && draft.manual_chosen)
                        || (draft.auth_view == AuthView::Saved
                            && matches!(draft.auth, RemoteMcpAuth::Header { .. }))
                    {
                        self.test = Some(ephemeral(
                            app,
                            "POST",
                            format!("{REMOTE}/{}/verify", draft.id),
                            json!(draft.body()),
                        ));
                    } else {
                        let url = draft.url.clone();
                        let request = ephemeral(
                            app,
                            "POST",
                            format!("{REMOTE}/discover"),
                            json!(ProbeRemoteMcpAuth { url: url.clone() }),
                        );
                        self.discovery = Some((request, draft.id.clone(), url));
                    }
                    self.status = None;
                    self.verified_attempt = None;
                }
                if let Some(success) = self.status {
                    let (icon, color, label) = if success {
                        (
                            egui_phosphor::regular::CHECK,
                            crate::app::GREEN,
                            crate::tr!("Verbindung erfolgreich"),
                        )
                    } else {
                        (
                            egui_phosphor::regular::X,
                            crate::app::RED,
                            crate::tr!("Verbindung fehlgeschlagen"),
                        )
                    };
                    ui.horizontal(|ui| {
                        ui.colored_label(color, icon);
                        ui.colored_label(color, label);
                    });
                } else if self.oauth_wait.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::tr!("Anmeldung im Browser abschließen …"));
                        if design::button(ui, egui::Button::new(crate::tr!("Warten beenden")), None)
                            .clicked()
                        {
                            self.oauth_wait = None;
                            self.status = Some(false);
                        }
                    });
                } else if self.discovery.is_some()
                    || self.oauth_start.is_some()
                    || self.test.is_some()
                {
                    ui.spinner();
                }
                ui.add_space(design::SETTINGS_FIELD_GAP);
                if !editable
                    || draft.auth_view == AuthView::Unchecked
                    || matches!(draft.auth, RemoteMcpAuth::OAuth { .. })
                        && draft.auth_view != AuthView::Manual
                {
                    return;
                }
                let old = match draft.auth {
                    RemoteMcpAuth::None => 0,
                    RemoteMcpAuth::Header { bearer: true, .. } => 1,
                    RemoteMcpAuth::Header { bearer: false, .. } => 2,
                    RemoteMcpAuth::OAuth { .. } => 3,
                };
                let mut selected = if draft.auth_view == AuthView::Manual && !draft.manual_chosen {
                    4
                } else {
                    old
                };
                let options = [
                    (0, crate::tr!("Keine")),
                    (1, crate::tr!("Bearer-Token")),
                    (2, crate::tr!("API-Key-Header")),
                ];
                if draft.auth_view == AuthView::Manual {
                    design::settings_field(ui, crate::tr!("Authentifizierung"), |ui| {
                        let mut items = options.to_vec();
                        if selected == 4 {
                            items.insert(0, (4, crate::tr!("Bitte auswählen")));
                        }
                        dropdown(ui, "mcp-auth", &mut selected, &items);
                    });
                }
                if selected == 4 {
                    return;
                }
                if draft.auth_view == AuthView::Manual {
                    draft.manual_chosen = true;
                }
                if old != selected {
                    draft.auth = match selected {
                        1 => RemoteMcpAuth::Header {
                            name: "authorization".into(),
                            bearer: true,
                        },
                        2 => RemoteMcpAuth::Header {
                            name: "X-API-Key".into(),
                            bearer: false,
                        },
                        _ => RemoteMcpAuth::None,
                    };
                    draft.key.clear();
                    self.status = None;
                }
                if let RemoteMcpAuth::Header { name, bearer } = &mut draft.auth {
                    if !*bearer {
                        design::settings_field(ui, crate::tr!("Header-Name"), |ui| {
                            if ui.add(design::singleline(name).char_limit(80)).changed() {
                                self.status = None;
                            }
                        });
                    }
                    let label = if draft.has_key {
                        crate::tr!("Schlüssel hinterlegt · neuen Wert zum Ersetzen eingeben")
                    } else {
                        crate::tr!("Schlüssel")
                    };
                    design::settings_field(ui, label, |ui| {
                        if ui
                            .add(
                                design::singleline(&mut draft.key)
                                    .password(true)
                                    .char_limit(4096),
                            )
                            .changed()
                        {
                            self.status = None;
                        }
                    });
                }
            }
        });
    }

    pub(super) fn submit(&mut self, app: &mut App) {
        let Some(draft) = self
            .draft
            .as_ref()
            .filter(|draft| draft.valid() && self.status == Some(true))
        else {
            return;
        };
        let (method, path, body) = if matches!(draft.auth, RemoteMcpAuth::OAuth { .. }) {
            let Some(attempt) = &self.verified_attempt else {
                return;
            };
            (
                "POST",
                format!("{REMOTE}/{}/oauth/commit", draft.id),
                json!({"attempt":attempt,"name":draft.name}),
            )
        } else {
            ("PUT", format!("{REMOTE}/{}", draft.id), json!(draft.body()))
        };
        self.save = Some(ephemeral(app, method, path, body));
    }
}

pub(super) fn uses_loopback(auth: &RemoteMcpAuth) -> bool {
    matches!(auth, RemoteMcpAuth::OAuth { redirect_uri, .. } if redirect_uri == MCP_OAUTH_LOOPBACK_REDIRECT)
}
