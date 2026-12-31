use super::*;

fn relay_denied(reason: &'static str) -> Response {
    (
        StatusCode::FORBIDDEN,
        format!("YoloForge MCP-Relay: {reason}"),
    )
        .into_response()
}

pub(super) async fn authorized_remote(
    store: store::Store,
    runner: RunnerId,
    command: CommandId,
    id: String,
) -> std::result::Result<(RemoteMcp, Option<Vec<u8>>), Response> {
    match tokio::task::spawn_blocking(move || store.remote_for_command(runner, command, &id)).await
    {
        Ok(Ok(entry)) => Ok(entry),
        Ok(Err(store::StoreError::NotFound | store::StoreError::Forbidden(_))) => Err(
            relay_denied("Kein aktiver Auftrag mit passender MCP-Freigabe und Revision."),
        ),
        _ => Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "YoloForge MCP-Relay: Freigabeprüfung fehlgeschlagen.",
        )
            .into_response()),
    }
}

pub(super) async fn upstream(url: &url::Url) -> Option<reqwest::Client> {
    upstream_with_policy(url, false).await
}

pub(super) async fn upstream_with_policy(
    url: &url::Url,
    public_only: bool,
) -> Option<reqwest::Client> {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(310));
    let allowed = |ip| permitted_ip(ip) && (!public_only || discovery::public_address(ip));
    if let url::Host::Domain(host) = url.host()? {
        let port = url.port_or_known_default()?;
        let addrs: Vec<SocketAddr> = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::lookup_host((host, port)),
        )
        .await
        .ok()?
        .ok()?
        .take(32)
        .collect();
        if addrs.is_empty() || addrs.iter().any(|a| !allowed(a.ip())) {
            return None;
        }
        builder = builder.resolve_to_addrs(host, &addrs);
    } else if !url
        .host_str()?
        .trim_matches(['[', ']'])
        .parse()
        .is_ok_and(allowed)
    {
        return None;
    }
    builder.build().ok()
}

pub(super) fn upstream_auth(
    gateway: &Gateway,
    request: reqwest::RequestBuilder,
    meta: &RemoteMcp,
    sealed: Option<Vec<u8>>,
) -> Option<reqwest::RequestBuilder> {
    match &meta.auth {
        RemoteMcpAuth::None => Some(request),
        RemoteMcpAuth::Header { name, .. } => {
            Some(request.header(name, gateway.open_secret(&meta.reference.id, sealed?)?))
        }
        RemoteMcpAuth::OAuth { .. } => {
            let mut value = HeaderValue::from_bytes(&sealed?).ok()?;
            value.set_sensitive(true);
            Some(request.header(header::AUTHORIZATION, value))
        }
    }
}

pub(in super::super) async fn relay(
    State(app): State<App>,
    gateway: Option<Extension<Gateway>>,
    Path((runner, command, id)): Path<(RunnerId, CommandId, String)>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !matches!(method, Method::GET | Method::POST | Method::DELETE) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Some(Extension(gateway)) = gateway else {
        return missing();
    };
    if !valid_repo_skill_id(&id) {
        return relay_denied("Ungültige MCP-ID.");
    }
    let path = path_for(runner, command, &id);
    let Some(token) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|t| t.len() == 64)
    else {
        return relay_denied("Zugriffstoken fehlt oder hat ein ungültiges Format.");
    };
    let active = if runner == store::factory_merger::actor() {
        Some(RegistrationId(runner.0))
    } else {
        app.registry
            .read()
            .await
            .entries
            .get(&runner)
            .filter(|e| e.connection() != ConnectionState::Unreachable)
            .map(|e| e.registration)
    };
    if !active.is_some_and(|registration| {
        bool::from(
            token
                .as_bytes()
                .ct_eq(gateway.token(&path, registration).as_bytes()),
        )
    }) {
        return relay_denied(
            "Runner nicht erreichbar oder Zugriffstoken für diese Registrierung ungültig.",
        );
    }
    let (meta, sealed) =
        match authorized_remote(app.store.clone(), runner, command, id.clone()).await {
            Ok(entry) => entry,
            Err(response) => return response,
        };
    let Some(url) = valid_url(&meta.url) else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let Some(client) = upstream(&url).await else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let sealed = if matches!(meta.auth, RemoteMcpAuth::OAuth { .. }) {
        let token = oauth::header(&gateway, &app.store, &meta, sealed).await;
        if token.is_none() {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        match authorized_remote(app.store, runner, command, id).await {
            Ok((entry, _)) if entry.reference == meta.reference => {}
            Ok(_) => {
                return relay_denied("MCP-Revision nach OAuth-Aktualisierung nicht mehr gültig.")
            }
            Err(response) => return response,
        }
        token
    } else {
        sealed
    };
    forward(&gateway, &meta, sealed, client, url, method, headers, body).await
}
