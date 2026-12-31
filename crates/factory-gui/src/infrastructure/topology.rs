use super::*;

pub(super) fn infrastructure(app: &App, now: u64) -> Graph {
    use egui_phosphor::regular as icons;
    let active = app
        .clients
        .iter()
        .filter(|client| app.online && now.saturating_sub(client.observed_unix_ms) < 30_000);
    // This desktop can additionally classify its outbound connection itself.
    let internet = crate::connection_info::via_internet(app);
    let internet_client = if !internet {
        None
    } else if active.clone().next().is_none() {
        Some("this-desktop".into())
    } else {
        app.backend.desktop_id.and_then(|desktop_id| {
            active
                .clone()
                .find(|client| {
                    let matches_desktop = client
                        .id
                        .rsplit_once(':')
                        .and_then(|(_, id)| id.parse::<RequestId>().ok())
                        == Some(desktop_id);
                    matches_desktop
                        && app
                            .access
                            .as_ref()
                            .is_none_or(|access| access.device_id == client.device_id)
                })
                .map(|client| format!("client:{}", client.id))
        })
    };
    let clients=active.clone().map(|client| {
        Node {problems:vec![],role:None,resources:None,version:version_text(client.version.as_deref(),client.protocol_version),
            compatibility:Some(compatibility::client(app.snapshot.as_deref(),client.protocol_version,true)),
            service:None,address:Some(address_with_ping(client.ip,client.ping_ms)),id:format!("client:{}",client.id),icon:match client.name.as_str() {
                "Desktop"=>icons::DESKTOP,
                "Android"=>icons::DEVICE_MOBILE,
                _=>icons::TERMINAL_WINDOW,
            },
            title:if client.name == "Desktop" {
                client.operating_system.as_deref().filter(|os| !os.trim().is_empty())
                    .map_or_else(|| client.name.clone(), |os| format!("{} ({os})", client.name))
            } else { client.name.clone() },status:crate::tr!("Kürzlich aktiv").into(),
            activity:String::new(),
            sync:None,
            detail:crate::tr!("Client: {}\nGerät: {}\nLetzter authentifizierter Kontakt: {}\nKeine dauerhafte Verbindungsgarantie. Clients ohne Präsenzheader sind nicht einzeln erkennbar.", client.id,client.device_id.map_or_else(||crate::tr!("Gemeinsamer Serverzugang").into(),|id|id.to_string()),timestamp(client.observed_unix_ms)),
            color:GREEN}
    }).collect::<Vec<_>>();
    let clients = if clients.is_empty() {
        vec![Node {problems:vec![],role:None,resources:None,version:version_text(Some(env!("CARGO_PKG_VERSION")),Some(factory_protocol::PROTOCOL_VERSION)),
            compatibility:Some(compatibility::server(app.snapshot.as_deref(),app.online)),
            service:None,address:Some(crate::tr!("IP unbekannt").into()),id:"this-desktop".into(),icon:icons::DESKTOP,title:format!("{} ({})",crate::tr!("Dieser Desktop"),factory_protocol::client_operating_system()),status:crate::tr!("Lokal geöffnet").into(),activity:crate::tr!("Weitere Clients unbekannt").into(),sync:None,detail:crate::tr!("Dieser Desktop ist lokal geöffnet. Es liegen noch keine bestätigten Client-Beobachtungen vor. Ältere Server/Clients benötigen ein Update für die Client-Präsenz.").into(),color:BLUE}]
    } else {
        clients
    };
    let activity = if let Some(observed) = Activity::observed(app) {
        let mut total = Activity::default();
        for count in observed.values() {
            total.record_count(count);
        }
        total
    } else {
        app.snapshot
            .as_ref()
            .map(|s| Activity::from_commands(s, s.commands.iter()))
            .unwrap_or_default()
    };
    let server = Node {
        problems: vec![],
        role: None,
        version: version_text(
            app.snapshot.as_ref().map(|s| s.server_version.as_str()),
            app.snapshot.as_ref().map(|s| s.protocol_version),
        ),
        resources: Some(resource_display(
            app.snapshot
                .as_ref()
                .and_then(|s| s.server_resources.as_ref()),
            app.online,
        )),
        compatibility: Some(compatibility::server(app.snapshot.as_deref(), app.online)),
        service: None,
        address: Some(app.server.clone()),
        id: "server".into(),
        icon: icons::HARD_DRIVES,
        title: crate::tr!("Factory-Server").into(),
        status: if app.online {
            crate::tr!("Verbunden")
        } else {
            "Offline"
        }
        .into(),
        activity: activity.text(),
        sync: None,
        detail: crate::tr!(
            "{}\nVersion: {}\nBoot: {}\nNur der aktuell verbundene Factory-Server ist bekannt.",
            app.server,
            app.snapshot
                .as_ref()
                .map_or(crate::tr!("unbekannt"), |s| s.server_version.as_str()),
            app.snapshot
                .as_ref()
                .map_or_else(|| crate::tr!("unbekannt").into(), |s| s.boot_id.to_string())
        ),
        color: if app.online { GREEN } else { MUTED },
    };
    let edges = clients
        .iter()
        .map(|c| {
            (
                c.id.clone(),
                "server".into(),
                if app.online {
                    c.compatibility
                        .as_ref()
                        .map_or(c.color, Compatibility::color)
                } else {
                    MUTED
                },
            )
        })
        .collect();
    Graph {
        columns: vec![
            (crate::tr!("Local"), clients),
            (crate::tr!("Server"), vec![server]),
            (crate::tr!("Remote"), vec![]),
        ],
        edges,
        internet,
        internet_client,
        internet_clients: active
            .filter(|client| {
                client.reported_internet
                    || client.ip.is_some_and(crate::connection_info::public_peer)
            })
            .map(|client| format!("client:{}", client.id))
            .collect(),
        internet_runners: Default::default(),
    }
}

/// A project is a view onto shared infrastructure, not a new instance.
pub(super) fn workers(app: &App, project: Option<ProjectId>, unassigned: bool, now: u64) -> Graph {
    use egui_phosphor::regular as icons;
    let Some(s) = app.snapshot.as_ref() else {
        return Graph::default();
    };
    let scoped = |c: &RunnerCommand| {
        if unassigned {
            command_project(s, c).is_none_or(|id| !s.projects.iter().any(|p| p.id == id))
        } else {
            project.is_none_or(|id| command_project(s, c) == Some(id))
        }
    };
    let instances = app
        .instances
        .iter()
        .filter(|i| {
            if project.is_none() && !unassigned {
                return true;
            }
            if i.commands.is_empty() {
                return unassigned;
            }
            i.commands.iter().any(|id| {
                s.commands
                    .iter()
                    .find(|c| c.id == *id)
                    .map_or(unassigned, scoped)
            })
        })
        .collect::<Vec<_>>();
    let mut runners = vec![];
    let mut nodes = vec![];
    let mut edges = vec![];
    for r in &s.runners {
        let commands = s
            .commands
            .iter()
            .filter(|c| c.runner_id == r.id && scoped(c))
            .collect::<Vec<_>>();
        let bound = project
            .and_then(|id| s.projects.iter().find(|p| p.id == id))
            .is_some_and(|p| {
                p.runner_bindings.contains_key(&r.id)
                    || p.setup
                        .as_ref()
                        .is_some_and(|setup| setup.runner_id == r.id)
            });
        let has_instances = instances.iter().any(|i| i.runner_id == r.id);
        if project.is_some() && !bound && commands.is_empty() && !has_instances {
            continue;
        }
        let assigned = s.projects.iter().any(|p| {
            p.runner_bindings.contains_key(&r.id)
                || p.setup
                    .as_ref()
                    .is_some_and(|setup| setup.runner_id == r.id)
                || s.streams
                    .iter()
                    .any(|w| w.project_id == p.id && w.runner_id == r.id)
        });
        if unassigned
            && assigned
            && !has_instances
            && !commands
                .iter()
                .any(|c| matches!(c.state, CommandState::Pending | CommandState::Accepted))
        {
            continue;
        }
        let healthy = app.online && runner_is_online(r, now);
        let diagnostics = runner_diagnostic_lines(r).collect::<Vec<_>>().join("\n");
        let a = if let Some(observed) =
            Activity::observed(app).filter(|_| project.is_none() && !unassigned)
        {
            let mut activity = Activity::default();
            if let Some(count) = observed.get(&r.id) {
                activity.record_count(count);
            }
            activity
        } else {
            Activity::from_commands(s, commands.iter().copied())
        };
        let (status, color) = if !app.online {
            ("Offline", MUTED)
        } else if healthy {
            ("Online", GREEN)
        } else {
            ("Offline", MUTED)
        };
        let count = instances
            .iter()
            .filter(|i| {
                i.runner_id == r.id
                    && healthy
                    && now.saturating_sub(i.observed_unix_ms) < RUNNER_LEASE_MS
            })
            .map(|i| &i.id)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let service = if !healthy {
            crate::tr!("OpenCode: Stand veraltet").into()
        } else if matches!(r.opencode, OpenCodeStatus::Ready { .. }) && count > 1 {
            crate::tr!("OpenCode: {count} Server bestätigt", count = count)
        } else {
            match r.opencode {
                OpenCodeStatus::NotConfigured => crate::tr!("OpenCode: nicht eingerichtet"),
                OpenCodeStatus::Unavailable => crate::tr!("OpenCode: nicht erreichbar"),
                OpenCodeStatus::Unsupported { .. } => {
                    crate::tr!("OpenCode: Version nicht unterstützt")
                }
                OpenCodeStatus::Ready { .. } => crate::tr!("OpenCode: bereit"),
            }
            .into()
        };
        let version = version_text(Some(&r.version), None);
        let version = opencode_version(&r.opencode).map_or(version.clone(), |runtime| {
            crate::tr!(
                "{version} · OpenCode {runtime}",
                version = version,
                runtime = runtime
            )
        });
        let mut detail=crate::tr!("Runner: {}\nOrt: {:?}\nVersion: {}\nLetzter Kontakt: {}\nOpenCode-Fähigkeit: {:?}\n{}{}", r.id,r.location,r.version,timestamp(r.last_seen_unix_ms),r.opencode,a.text(),activity_details(s,&commands));
        if !diagnostics.is_empty() {
            detail.push('\n');
            detail.push_str(&diagnostics);
        }
        runners.push(Node {
            problems: runner_problems(r),
            role: Some(crate::design::runner_role_label(r.no_intents()).into()),
            version,
            compatibility: Some(compatibility::runner(s, r, healthy)),
            resources: Some(resource_display(r.resources.as_ref(), healthy)),
            service: Some(service),
            address: Some(address_with_ping(r.ip, r.ping_ms.filter(|_| healthy))),
            id: runner_key(r.id),
            icon: crate::design::runner_icon(r.no_intents()),
            title: r.name.clone(),
            status: status.into(),
            activity: a.text(),
            sync: Some(runner_sync(r.project_sync, healthy)),
            detail,
            color,
        });
        for instance in instances.iter().filter(|i| i.runner_id == r.id) {
            let commands = instance
                .commands
                .iter()
                .filter_map(|id| s.commands.iter().find(|c| c.id == *id))
                .filter(|c| scoped(c))
                .collect::<Vec<_>>();
            let a = Activity::from_commands(s, commands.iter().copied());
            let fresh = healthy && now.saturating_sub(instance.observed_unix_ms) < RUNNER_LEASE_MS;
            let color = if fresh { a.color() } else { MUTED };
            let key = instance_key(r.id, &instance.id);
            nodes.push(Node {
                problems: vec![],
                role: None,
                resources: None,
                version: version_text(opencode_version(&r.opencode), None),
                compatibility: None,
                sync: None,
                service: None,
                address: None,
                id: key.clone(),
                icon: icons::TERMINAL_WINDOW,
                title: format!("OpenCode · {}", crate::design::elide(&instance.id, 6)),
                status: if fresh {
                    crate::tr!("Präsenz bestätigt")
                } else {
                    crate::tr!("Präsenz veraltet")
                }
                .into(),
                activity: a.text(),
                detail: crate::tr!(
                    "Instanz: {}\nRunner: {}\nBeobachtet: {}\n{}{}",
                    instance.id,
                    r.name,
                    timestamp(instance.observed_unix_ms),
                    a.text(),
                    activity_details(s, &commands)
                ),
                color,
            });
            edges.push((runner_key(r.id), key, color));
        }
        if !has_instances {
            let key = format!("unknown:{}", r.id);
            nodes.push(Node {
                problems: vec![],
                role: None,
                resources: None,
                version: version_text(opencode_version(&r.opencode), None),
                compatibility: None,
                sync: None,
                service: None,
                address: None,
                id: key.clone(),
                icon: icons::TERMINAL_WINDOW,
                title: "OpenCode".into(),
                status: crate::tr!("Keine Instanzmeldung").into(),
                activity: String::new(),
                detail: crate::tr!("Runner: {}", r.name),
                color: MUTED,
            });
            edges.push((runner_key(r.id), key, MUTED));
        }
    }
    // Keep orphan observations visible instead of silently dropping them.
    for instance in instances
        .iter()
        .filter(|i| !s.runners.iter().any(|r| r.id == i.runner_id))
    {
        let key = instance_key(instance.runner_id, &instance.id);
        nodes.push(Node {
            problems: vec![],
            role: None,
            resources: None,
            version: version_text(None, None),
            compatibility: None,
            service: None,
            sync: None,
            address: None,
            id: key,
            icon: icons::TERMINAL_WINDOW,
            title: "OpenCode".into(),
            status: crate::tr!("Runner unbekannt").into(),
            activity: crate::tr!("Runner fehlt in der Factory-Liste").into(),
            detail: crate::tr!(
                "Instanz: {}\nRunner: {}\nBeobachtet: {}",
                instance.id,
                instance.runner_id,
                timestamp(instance.observed_unix_ms)
            ),
            color: MUTED,
        });
    }
    Graph {
        columns: vec![
            ("Runner", runners),
            (crate::tr!("OpenCode-Instanzen"), nodes),
        ],
        edges,
        internet: false,
        internet_client: None,
        internet_clients: Default::default(),
        internet_runners: Default::default(),
    }
}
