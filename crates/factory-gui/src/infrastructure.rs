//! Live topology and explicit management of desktop-owned runners.
use crate::{
    app::{App, AMBER, BLUE, GREEN, MUTED, RED},
    model::{command_project, server_supports, session_title, timestamp},
};
use egui::{Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use factory_core::*;
use factory_protocol::{RunnerIssue, Snapshot};
mod compatibility;
use compatibility::{Compatibility, State as CompatibilityState};

impl Compatibility {
    fn color(&self) -> Color32 {
        match self.state { CompatibilityState::Compatible => GREEN, CompatibilityState::Limited => AMBER,
            CompatibilityState::Blocked => RED, CompatibilityState::Unknown => MUTED }
    }
    fn icon(&self) -> &'static str {
        use egui_phosphor::regular as icons;
        match self.state { CompatibilityState::Compatible => icons::CHECK_CIRCLE, CompatibilityState::Limited => icons::WARNING,
            CompatibilityState::Blocked => icons::WARNING_CIRCLE, CompatibilityState::Unknown => icons::QUESTION }
    }
}

pub(crate) fn version_text(version: Option<&str>, protocol: Option<u16>) -> String {
    let version = version.map(str::trim).filter(|v| !v.is_empty()).map_or_else(
        || crate::tr!("Version unbekannt").into(),
        |v| if v.starts_with('v') { v.into() } else { format!("v{v}") });
    protocol.map_or_else(|| version.clone(), |protocol|
        crate::tr!("{version} · Protokoll {protocol}", version = version, protocol = protocol))
}

fn opencode_version(status: &OpenCodeStatus) -> Option<&str> {
    match status { OpenCodeStatus::Ready { version } | OpenCodeStatus::Unsupported { version } => Some(version),
        _ => None }
}

pub(crate) fn is_opencode_read_transport_issue(issue: &RunnerIssue) -> bool {
    // Runner health formats error chains with `: ` between causes.
    issue.automatically_retried()
        && issue.message.rsplit(": ").next() == Some("OpenCode read transport unavailable")
}

pub(crate) fn opencode_read_notice() -> &'static str {
    crate::tr!("Der Runner kann gerade keine Session-Daten von OpenCode abrufen und versucht es automatisch erneut.")
}

pub(crate) fn is_result_delivery_issue(issue: &RunnerIssue) -> bool {
    issue.is_result_delivery() && issue.automatically_retried()
}

pub(crate) fn result_delivery_notice() -> &'static str {
    crate::tr!("Ergebnis lokal gespeichert. Die Übertragung an die Factory wird automatisch erneut versucht. Andere Aufträge können weiterlaufen.")
}

pub(crate) fn runner_issue_status(issues: &[RunnerIssue]) -> Option<(&'static str, Color32)> {
    if issues.iter().any(|issue| !issue.automatically_retried()) {
        Some((crate::tr!("Fehlerhaft"), RED))
    } else if issues.iter().any(is_result_delivery_issue) {
        Some((crate::tr!("Ergebnisübertragung ausstehend"), AMBER))
    } else if !issues.is_empty() {
        Some((crate::tr!("Automatischer Wiederholungsversuch folgt."), AMBER))
    } else {
        None
    }
}

pub(crate) fn runner_issue_lines(issues: &[RunnerIssue]) -> impl Iterator<Item = String> + '_ {
    issues.iter().any(is_opencode_read_transport_issue).then(opencode_read_notice)
        .into_iter().map(str::to_owned)
        .chain(issues.iter().any(is_result_delivery_issue).then(|| format!("{}: {}",
            crate::tr!("Ergebnisübertragung ausstehend"), result_delivery_notice())))
        .chain(issues.iter().filter(|issue| !is_opencode_read_transport_issue(issue) && !is_result_delivery_issue(issue))
            .map(|issue| format!("{}: {}", issue.operation, issue.message)))
}

#[derive(Clone, Debug)]
struct Node {
    role: Option<String>,
    resources: Option<ResourceDisplay>,
    version: String,
    compatibility: Option<Compatibility>,
    service: Option<String>,
    id: String,
    icon: &'static str,
    title: String,
    address: Option<String>,
    status: String,
    activity: String,
    sync: Option<(String, Color32)>,
    detail: String,
    color: Color32,
}

#[derive(Clone, Debug)]
pub(crate) struct ResourceDisplay {
    pub(crate) lines: [String; 3],
    detail: String,
    color: Color32,
}

fn memory_text(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 { format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0)) }
    else { format!("{:.0} MiB", bytes as f64 / (1024.0 * 1024.0)) }
}

pub(crate) fn resource_display(usage: Option<&factory_core::resources::ResourceUsage>, online: bool) -> ResourceDisplay {
    let Some(usage) = usage.filter(|usage| usage.valid()) else {
        return ResourceDisplay {
            lines: [crate::tr!("CPU / RAM: nicht verfügbar").into(), String::new(), String::new()],
            detail: crate::tr!("Noch keine Ressourcenmessung verfügbar. Factory und Runner benötigen eine Version mit Ressourcenmessung.").into(),
            color: MUTED,
        };
    };
    if !online {
        return ResourceDisplay {
            lines: [crate::tr!("CPU / RAM: Stand veraltet").into(), String::new(), String::new()],
            detail: crate::tr!("Letzte Ressourcenmessung: {}", timestamp(usage.captured_unix_ms)),
            color: MUTED,
        };
    }
    let cpu = |value: Option<f32>| value.map_or_else(|| "—".into(), |value| format!("{value:.0} %"));
    ResourceDisplay {
        lines: [
            format!("CPU {} · Host {}", cpu(usage.process_cpu_percent), cpu(usage.host_cpu_percent)),
            format!("RAM {:.0} MiB", usage.process_memory_bytes as f64 / (1024.0 * 1024.0)),
            crate::tr!("Host-RAM: {} / {}", memory_text(usage.host_memory_used_bytes), memory_text(usage.host_memory_total_bytes)),
        ],
        detail: crate::tr!("RAM: Summe des residenten Speichers (RSS) des Dienstprozesses inklusive Kindprozessen (z. B. OpenCode), in MiB. Gemeinsam genutzte Seiten können in der Summe mehrfach enthalten sein. Dienst-CPU: 100 % entspricht einem CPU-Kern; Host-CPU: 100 % entspricht allen Kernen. Host-RAM ist der Arbeitsspeicher des gesamten Betriebssystems, kein Containerlimit. Messung alle 5 Sekunden.\nLetzte Messung: {}",
            timestamp(usage.captured_unix_ms)),
        color: if usage.host_cpu_percent.is_some_and(|cpu| cpu >= 85.0) { AMBER } else { MUTED },
    }
}

pub(crate) fn runner_sync(status: Option<factory_protocol::project_sync::RunnerStatus>, online: bool) -> (String, Color32) {
    let Some(status) = status else { return (crate::tr!("Sync-Status unbekannt").into(), MUTED); };
    if status.projects == 0 { return (crate::tr!("Keine Sync-Projekte").into(), MUTED); }
    if status.behind == 0 {
        return if online { (crate::tr!("Sync aktuell").into(), GREEN) }
            else { (crate::tr!("Sync zuletzt aktuell").into(), MUTED) };
    }
    let behind = if status.behind == 1 { crate::tr!("1 Projekt hinterher").into() }
        else { crate::tr!("{} Projekte hinterher", status.behind) };
    if !online { return (behind, MUTED); }
    if status.blocked > 0 && status.syncing {
        (crate::tr!("{} · Sync blockiert · Andere Syncs laufen", behind), BLUE)
    } else if status.syncing {
        (crate::tr!("{} · Sync läuft", behind), BLUE)
    } else if status.blocked > 0 {
        (crate::tr!("{} · Sync blockiert", behind), AMBER)
    } else {
        (behind, AMBER)
    }
}

#[derive(Default)]
struct Graph {
    columns: Vec<(&'static str, Vec<Node>)>,
    edges: Vec<(String, String, Color32)>,
    internet: bool,
    internet_client: Option<String>,
    internet_clients: std::collections::BTreeSet<String>,
    internet_runners: std::collections::BTreeSet<String>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Default)]
pub(crate) struct Activity {
    pub(crate) running: usize,
    pub(crate) waiting: usize,
    pub(crate) queued: usize,
}
impl Activity {
    fn observed(app: &App) -> Option<&std::collections::BTreeMap<RunnerId, factory_protocol::RunnerActivity>> {
        app.header_presence.as_ref()?.activity.as_ref()
    }

    fn record_count(&mut self, count: &factory_protocol::RunnerActivity) {
        self.running += count.running;
        self.waiting += count.waiting;
        self.queued += count.queued;
    }

    fn trackable(snapshot: &Snapshot, command: &RunnerCommand) -> bool {
        command.kind != CommandKind::CheckOpenCode
            && !crate::model::session_closed(snapshot, command)
            && !snapshot.runtime_terminations.iter().any(|entry| entry.command_id == command.id)
            && !snapshot.controls.iter().any(|control| control.stream_id == command.stream_id
                && control.state != factory_core::PauseState::Released)
            && snapshot.streams.iter().find(|stream| stream.id == command.stream_id).is_none_or(|stream|
                stream.runner_id == command.runner_id && stream.ownership_epoch == command.ownership_epoch)
            && (command.kind != CommandKind::RunAgent || !snapshot.commands.iter().any(|newer|
                newer.kind == CommandKind::RunAgent && newer.session_root() == command.session_root()
                    && newer.created_unix_ms > command.created_unix_ms))
    }

    fn command_activity(snapshot: &Snapshot, command: &RunnerCommand) -> Option<CommandActivity> {
        if !matches!(command.state, CommandState::Pending | CommandState::Accepted) || !Self::trackable(snapshot, command) {
            return None;
        }
        let phase = command.agent_progress.as_ref().map(|progress| progress.phase);
        match (command.state, phase) {
            (CommandState::Pending, _) => Some(CommandActivity::Queued),
            (_, None | Some(AgentPhase::Starting | AgentPhase::Running | AgentPhase::WaitingInput))
                if snapshot.questions.iter().any(|question| question.command_id == command.id
                    && crate::model::needs_answer(question) && crate::model::visible_question(question)) => Some(CommandActivity::Waiting),
            (_, None | Some(AgentPhase::Starting | AgentPhase::Running | AgentPhase::Finalizing)) => Some(CommandActivity::Running),
            _ => None,
        }
    }

    pub(crate) fn command_running(snapshot: &Snapshot, command: &RunnerCommand) -> bool {
        Self::command_activity(snapshot, command) == Some(CommandActivity::Running)
    }

    pub(crate) fn from_commands<'a>(
        snapshot: &Snapshot,
        commands: impl Iterator<Item = &'a RunnerCommand>,
    ) -> Self {
        let mut result = Self::default();
        for c in commands {
            match Self::command_activity(snapshot, c) {
                Some(CommandActivity::Queued) => result.queued += 1,
                Some(CommandActivity::Waiting) => result.waiting += 1,
                Some(CommandActivity::Running) => result.running += 1,
                None => {}
            }
        }
        result
    }
    pub(crate) fn text(&self) -> String {
        let mut parts = Vec::new();
        if self.running > 0 { parts.push(crate::tr!("{} aktiv", self.running)); }
        if self.waiting == 1 { parts.push(crate::tr!("1 wartet auf Antwort").into()); }
        else if self.waiting > 1 { parts.push(crate::tr!("{} warten auf Antwort", self.waiting)); }
        if self.queued > 0 { parts.push(crate::tr!("{} eingereiht", self.queued)); }
        if parts.is_empty() { crate::tr!("Leerlauf").into() } else { parts.join(" · ") }
    }
    fn color(&self) -> Color32 {
        if self.waiting > 0 {
            crate::app::PURPLE
        } else if self.running > 0 {
            BLUE
        } else if self.queued > 0 {
            AMBER
        } else {
            GREEN
        }
    }
}

#[derive(PartialEq, Eq)]
enum CommandActivity { Running, Waiting, Queued }

fn runner_key(id: RunnerId) -> String {
    format!("runner:{id}")
}
fn ping_text(ping_ms: Option<u64>) -> String {
    ping_ms.map_or_else(|| crate::tr!("Ping unbekannt").into(),
        |ping| crate::tr!("Ping {} ms", ping))
}
pub(crate) fn address_with_ping(ip: Option<std::net::IpAddr>, ping_ms: Option<u64>) -> String {
    let address = ip.map_or_else(|| crate::tr!("IP unbekannt").into(), |ip| ip.to_string());
    format!("{address} · {}", ping_text(ping_ms))
}
fn runner_is_online(runner: &factory_protocol::RunnerView, _now: u64) -> bool {
    // The server evaluates the heartbeat lease. Re-aging a cached timestamp
    // against the desktop clock manufactured outages between refreshes.
    runner.connection == ConnectionState::Online
}
fn instance_key(runner: RunnerId, id: &str) -> String {
    format!("opencode:{runner}:{id}")
}
fn activity_details(snapshot: &Snapshot, commands: &[&RunnerCommand]) -> String {
    let mut detail = String::new();
    for command in commands
        .iter()
        .filter(|c| Activity::command_activity(snapshot, c).is_some())
        .take(8)
    {
        let project = command_project(snapshot, command)
            .and_then(|id| snapshot.projects.iter().find(|p| p.id == id))
            .map_or(crate::tr!("Projekt unbekannt"), |p| p.name.as_str());
        detail.push_str(&format!(
            "\n{project} · {} · {}",
            session_title(snapshot, command),
            crate::model::command_status(command)
        ));
    }
    if commands.len() > 8 {
        detail.push_str(crate::tr!("\nWeitere Aufträge in der Session- und Runner-Ansicht."));
    }
    detail
}

fn infrastructure(app: &App, now: u64) -> Graph {
    use egui_phosphor::regular as icons;
    // This desktop can additionally classify its outbound connection itself.
    let internet = crate::connection_info::via_internet(app);
    let internet_client = if !internet {
        None
    } else if app.clients.is_empty() {
        Some("this-desktop".into())
    } else {
        app.backend.desktop_id.and_then(|desktop_id| {
            app.clients.iter().find(|client| {
                let matches_desktop = client.id.rsplit_once(':')
                    .and_then(|(_, id)| id.parse::<RequestId>().ok()) == Some(desktop_id);
                matches_desktop && app.access.as_ref()
                    .is_none_or(|access| access.device_id == client.device_id)
            }).map(|client| format!("client:{}", client.id))
        })
    };
    let clients=app.clients.iter().map(|client| {
        let fresh=app.online && now.saturating_sub(client.observed_unix_ms)<30_000;
        Node {role:None,resources:None,version:version_text(client.version.as_deref(),client.protocol_version),
            compatibility:Some(compatibility::client(app.snapshot.as_deref(),client.protocol_version,fresh)),
            service:None,address:Some(address_with_ping(client.ip,client.ping_ms.filter(|_| fresh))),id:format!("client:{}",client.id),icon:match client.name.as_str() {
                "Desktop"=>icons::DESKTOP,
                "Android"=>icons::DEVICE_MOBILE,
                _=>icons::TERMINAL_WINDOW,
            },
            title:if client.name == "Desktop" {
                client.operating_system.as_deref().filter(|os| !os.trim().is_empty())
                    .map_or_else(|| client.name.clone(), |os| format!("{} ({os})", client.name))
            } else { client.name.clone() },status:if fresh {crate::tr!("Kürzlich aktiv")} else {crate::tr!("Kontakt veraltet")}.into(),
            activity:String::new(),
            sync:None,
            detail:crate::tr!("Client: {}\nGerät: {}\nLetzter authentifizierter Kontakt: {}\nKeine dauerhafte Verbindungsgarantie. Clients ohne Präsenzheader sind nicht einzeln erkennbar.", client.id,client.device_id.map_or_else(||crate::tr!("Gemeinsamer Serverzugang").into(),|id|id.to_string()),timestamp(client.observed_unix_ms)),
            color:if fresh {GREEN} else {MUTED}}
    }).collect::<Vec<_>>();
    let clients = if clients.is_empty() {
        vec![Node {role:None,resources:None,version:version_text(Some(env!("CARGO_PKG_VERSION")),Some(factory_protocol::PROTOCOL_VERSION)),
            compatibility:Some(compatibility::server(app.snapshot.as_deref(),app.online)),
            service:None,address:Some(crate::tr!("IP unbekannt").into()),id:"this-desktop".into(),icon:icons::DESKTOP,title:format!("{} ({})",crate::tr!("Dieser Desktop"),factory_protocol::client_operating_system()),status:crate::tr!("Lokal geöffnet").into(),activity:crate::tr!("Weitere Clients unbekannt").into(),sync:None,detail:crate::tr!("Dieser Desktop ist lokal geöffnet. Es liegen noch keine bestätigten Client-Beobachtungen vor. Ältere Server/Clients benötigen ein Update für die Client-Präsenz.").into(),color:BLUE}]
    } else {
        clients
    };
    let activity = if let Some(observed) = Activity::observed(app) {
        let mut total = Activity::default();
        for count in observed.values() { total.record_count(count); }
        total
    } else {
        app.snapshot.as_ref().map(|s| Activity::from_commands(s, s.commands.iter())).unwrap_or_default()
    };
    let server=Node {role:None,version:version_text(app.snapshot.as_ref().map(|s|s.server_version.as_str()),app.snapshot.as_ref().map(|s|s.protocol_version)),
        resources:Some(resource_display(app.snapshot.as_ref().and_then(|s|s.server_resources.as_ref()), app.online)),
        compatibility:Some(compatibility::server(app.snapshot.as_deref(),app.online)),
        service:None,address:Some(app.server.clone()),id:"server".into(),icon:icons::HARD_DRIVES,title:crate::tr!("Factory-Server").into(),
        status:if app.online {crate::tr!("Verbunden")} else {"Offline"}.into(),activity:activity.text(),
        sync:None,
        detail:crate::tr!("{}\nVersion: {}\nBoot: {}\nNur der aktuell verbundene Factory-Server ist bekannt.", app.server,app.snapshot.as_ref().map_or(crate::tr!("unbekannt"),|s|s.server_version.as_str()),app.snapshot.as_ref().map_or_else(||crate::tr!("unbekannt").into(),|s|s.boot_id.to_string())),
        color:if app.online {GREEN} else {MUTED}};
    let edges = clients
        .iter()
        .map(|c| {
            (
                c.id.clone(),
                "server".into(),
                if app.online { c.compatibility.as_ref().map_or(c.color,Compatibility::color) } else { MUTED },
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
        internet_clients: app.clients.iter().filter(|client| app.online
            && now.saturating_sub(client.observed_unix_ms)<30_000
            && (client.reported_internet || client.ip.is_some_and(crate::connection_info::public_peer)))
            .map(|client| format!("client:{}",client.id)).collect(),
        internet_runners: Default::default(),
    }
}

/// A project is a view onto shared infrastructure, not a new instance.
fn workers(app: &App, project: Option<ProjectId>, unassigned: bool, now: u64) -> Graph {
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
        let age = now.saturating_sub(r.last_seen_unix_ms);
        let healthy = app.online && runner_is_online(r, now);
        let workspace_error = r.resources.as_ref().and_then(|usage| usage.workspace_error.as_deref());
        let a = if let Some(observed) = Activity::observed(app).filter(|_| project.is_none() && !unassigned) {
            let mut activity = Activity::default();
            if let Some(count) = observed.get(&r.id) { activity.record_count(count); }
            activity
        } else {
            Activity::from_commands(s, commands.iter().copied())
        };
        let (status, color) = if !app.online {
            (crate::tr!("Stand veraltet"), MUTED)
        } else if healthy && workspace_error.is_some() {
            (crate::tr!("Arbeitsbereich nicht verfügbar"), RED)
        } else if let Some(status) = runner_issue_status(&r.issues).filter(|_| healthy) {
            status
        } else if healthy {
            ("Online", GREEN)
        } else if r.connection == ConnectionState::Unreachable || age >= 60_000 {
            (crate::tr!("Nicht erreichbar"), MUTED)
        } else {
            (crate::tr!("unbekannt"), AMBER)
        };
        let count = instances.iter().filter(|i| i.runner_id == r.id && healthy && now.saturating_sub(i.observed_unix_ms) < 30_000)
            .map(|i| &i.id).collect::<std::collections::BTreeSet<_>>().len();
        let service = if healthy && workspace_error.is_some() {
                workspace_error.unwrap().to_owned()
            } else if healthy && !r.issues.is_empty() {
                runner_issue_lines(&r.issues).collect::<Vec<_>>().join("\n")
            } else if !healthy { crate::tr!("OpenCode: Stand veraltet").into() }
            else if count > 1 { crate::tr!("OpenCode: {count} Server bestätigt", count = count) }
            else if count == 1 || matches!(r.opencode, OpenCodeStatus::Ready { .. }) { crate::tr!("OpenCode: bereit").into() }
            else {
                match r.opencode {
                    OpenCodeStatus::NotConfigured => crate::tr!("OpenCode: nicht eingerichtet"),
                    OpenCodeStatus::Unavailable => crate::tr!("OpenCode: nicht erreichbar"),
                    OpenCodeStatus::Unsupported { .. } => crate::tr!("OpenCode: Version nicht unterstützt"),
                    OpenCodeStatus::Ready { .. } => unreachable!(),
                }.into()
            };
        let version = version_text(Some(&r.version),None);
        let version = opencode_version(&r.opencode).map_or(version.clone(), |runtime|
            crate::tr!("{version} · OpenCode {runtime}", version = version, runtime = runtime));
        runners.push(Node {role:Some(crate::design::runner_role_label(r.no_intents()).into()),
            version,compatibility:Some(compatibility::runner(s,r,healthy)),
            resources:Some(resource_display(r.resources.as_ref(), healthy)),
            service:Some(service),address:Some(address_with_ping(r.ip,r.ping_ms.filter(|_| healthy))),id:runner_key(r.id),icon:crate::design::runner_icon(r.no_intents()),title:r.name.clone(),status:status.into(),activity:a.text(),
            sync:Some(runner_sync(r.project_sync, healthy)),
            detail:crate::tr!("Runner: {}\nOrt: {:?}\nVersion: {}\nLetzter Kontakt: {}\nOpenCode-Fähigkeit: {:?}\n{}{}", r.id,r.location,r.version,timestamp(r.last_seen_unix_ms),r.opencode,a.text(),activity_details(s,&commands)),color});
        for instance in instances.iter().filter(|i| i.runner_id == r.id) {
            let commands = instance
                .commands
                .iter()
                .filter_map(|id| s.commands.iter().find(|c| c.id == *id))
                .filter(|c| scoped(c))
                .collect::<Vec<_>>();
            let a = Activity::from_commands(s, commands.iter().copied());
            let fresh = healthy && now.saturating_sub(instance.observed_unix_ms) < 30_000;
            let color = if fresh { a.color() } else { MUTED };
            let key = instance_key(r.id, &instance.id);
            nodes.push(Node {role:None,resources:None,version:version_text(opencode_version(&r.opencode),None),compatibility:None,sync:None,
                service:None,address:None,id:key.clone(),icon:icons::TERMINAL_WINDOW,title:format!("OpenCode · {}",crate::design::elide(&instance.id,6)),status:if fresh {crate::tr!("Präsenz bestätigt")} else {crate::tr!("Präsenz veraltet")}.into(),activity:a.text(),
                detail:crate::tr!("Instanz: {}\nRunner: {}\nBeobachtet: {}\n{}{}", instance.id,r.name,timestamp(instance.observed_unix_ms),a.text(),activity_details(s,&commands)),color});
            edges.push((runner_key(r.id), key, color));
        }
        if !has_instances {
            let key = format!("unknown:{}", r.id);
            nodes.push(Node {role:None,resources:None,version:version_text(opencode_version(&r.opencode),None),compatibility:None,sync:None,
                service:None,address:None,id:key.clone(),icon:icons::TERMINAL_WINDOW,title:"OpenCode".into(),status:crate::tr!("Keine Instanzmeldung").into(),activity:String::new(),detail:crate::tr!("Runner: {}", r.name),color:MUTED});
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
            role:None,
            resources:None,
            version:version_text(None,None), compatibility:None,
            service: None,
            sync: None,
            address: None,
            id: key,
            icon: icons::TERMINAL_WINDOW,
            title: "OpenCode".into(),
            status: crate::tr!("Runner unbekannt").into(),
            activity: crate::tr!("Runner fehlt in der Factory-Liste").into(),
            detail: crate::tr!("Instanz: {}\nRunner: {}\nBeobachtet: {}", instance.id,
                instance.runner_id,
                timestamp(instance.observed_unix_ms)),
            color: MUTED,
        });
    }
    Graph {
        columns: vec![("Runner", runners), (crate::tr!("OpenCode-Instanzen"), nodes)],
        edges,
        internet: false,
        internet_client: None,
        internet_clients: Default::default(),
        internet_runners: Default::default(),
    }
}

pub fn show(ui: &mut egui::Ui, app: &mut App) {
    egui::TopBottomPanel::bottom("infrastructure-actions")
        .show_separator_line(false)
        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 8)))
        .show_inside(ui, |ui| {
    ui.horizontal(|ui| {
        let blocked = crate::design::offline(app.online).or(crate::design::pending(app.local_runners_busy))
            .or(crate::design::incompatible(runner_management_incompatible(app)))
            .or((!app.access.as_ref().is_some_and(|a| a.role == DeviceRole::Admin))
                .then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")));
        let start = crate::design::button(ui, egui::Button::new(crate::tr!("Lokalen Runner starten")), blocked)
            .on_hover_text(crate::tr!("Einen zusätzlichen Runner auf diesem Rechner starten und an die verbundene Factory hängen (Admin-Zugang erforderlich)."));
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-local-runner-add"), start.rect));
        if start.clicked() {
            app.manage_local_runners(crate::local_runners::Action::Add);
        }
        if start_action_loading(app) { ui.spinner(); }
    });
        });
    ui.add_space(12.0);
    let now = now_ms();
    let mut scroll=crate::list_scroll::Scroll::prepare(ui,app.desktop_scroll_scope(),
        app.snapshot.iter().flat_map(|s|&s.commands).map(|c|c.id.to_string()).collect());
    scroll.autofill=false; // This is a graph, not a row-per-command list.
    let output=egui::ScrollArea::both()
        .id_salt("factory-overview")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let mut infra = infrastructure(app, now);
            // Service health belongs to the runner; no separate service/project boxes.
            let mut runners = workers(app, None, false, now).columns.into_iter()
                .next().map_or_else(Vec::new, |(_, nodes)| nodes);
            let removed: Vec<_> = app.local_runners.iter().filter(|r| app.runner_removed(r.id))
                .map(|r| runner_key(r.id)).collect();
            runners.retain(|node| !removed.contains(&node.id));
            let managed: Vec<_> = app.local_runners.iter().filter(|r| r.visible(&app.server)).collect();
            // Persisted runners stay manageable even before first registration or after a failed start.
            for runner in &managed {
                let key = runner_key(runner.id);
                if !runners.iter().any(|node| node.id == key) {
                    runners.push(Node {
                        role:Some(crate::design::runner_role_label(false).into()),
                        resources:Some(resource_display(None, false)),
                        version:version_text(None,None),
                        compatibility:None,
                        service: None,
                        id: key, icon: crate::design::RUNNER_ICON,
                        title: runner.name.clone(), address: Some(crate::tr!("IP unbekannt").into()),
                        status: if runner.removing { crate::tr!("Entfernen ausstehend") } else { crate::tr!("Wartet auf Runner-Verbindung") }.into(),
                        activity: crate::tr!("Lokal gespeichert").into(),
                        sync: Some(runner_sync(None, false)),
                        detail: crate::tr!("Von dieser GUI verwalteter lokaler Runner.").into(),
                        color: MUTED,
                    });
                }
            }
            let server_runners: std::collections::BTreeSet<_> = app.snapshot.iter()
                .flat_map(|snapshot| &snapshot.runners)
                .filter(|runner| runner.location == RunnerLocation::Server)
                .map(|runner| runner_key(runner.id))
                .collect();
            // A registered runner can belong to this desktop even when the
            // Factory is opened at a different URL than the runner uses.
            // Only the exact configured URL can show unregistered runners or
            // enable their management actions (see `managed` above).
            let desktop_runners: std::collections::BTreeSet<_> = app.local_runners.iter()
                .filter(|runner| !runner.removed)
                .map(|runner| runner_key(runner.id))
                .collect();
            // Preserve the straight first lane for the server-hosted runner.
            runners.sort_by_key(|runner| !server_runners.contains(&runner.id));
            if crate::connection_info::via_internet(app) {
                infra.internet_runners.extend(app.snapshot.iter()
                    .flat_map(|snapshot| &snapshot.runners)
                    .filter(|runner| runner_is_online(runner, now))
                    .filter(|runner| managed.iter().any(|local| local.id == runner.id))
                    .map(|runner| runner_key(runner.id)));
            }
            for runner in runners {
                infra.edges.push(("server".into(), runner.id.clone(),
                    runner.compatibility.as_ref().map_or(runner.color, Compatibility::color)));
                let column = if desktop_runners.contains(&runner.id) { 0 } else { 2 };
                infra.columns[column].1.push(runner);
            }
            let removable = if !app.local_runners_busy {
                managed.iter().map(|r| (runner_key(r.id), r.id)).collect()
            } else { vec![] };
            let loading = runner_loading(app, now);
            if let Some(action) = graph(ui, "all", &infra, &removable, &loading) {
                let id = match action {
                    RunnerNodeAction::Details(id) => {
                        if let Some(node) = infra.columns.iter().flat_map(|(_, nodes)| nodes).find(|node| node.id == runner_key(id)) {
                            let metadata = [node.status.as_str(), node.address.as_deref().unwrap_or_default(), node.detail.as_str()].join("\n");
                            crate::dialogs::RunnerEditor::open(app, id, node.title.clone(), metadata);
                        }
                        return;
                    }
                    RunnerNodeAction::Remove(id) | RunnerNodeAction::Restart(id) => id,
                };
                if let Some(runner) = managed.iter().find(|r| r.id == id) {
                    app.dialog = Some(match action {
                        RunnerNodeAction::Remove(_) => crate::dialogs::Dialog::RemoveLocalRunner { id, name: runner.name.clone() },
                        RunnerNodeAction::Restart(_) => crate::dialogs::Dialog::RestartLocalRunner { id, name: runner.name.clone() },
                        RunnerNodeAction::Details(_) => unreachable!(),
                    });
                }
            }
        });
    let edge=scroll.finish(ui,&output);
    app.load_scroll_edge(edge);
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs(1));
}

fn start_action_loading(app: &App) -> bool {
    app.local_runners_busy && app.restarting_runner.is_none() && !app.restoring_local_runners
}

fn runner_loading(app: &App, now: u64) -> Vec<(String, &'static str)> {
    app.local_runners.iter().filter(|runner| runner.visible(&app.server) && !runner.removing)
        .filter_map(|runner| {
            let label = if app.restarting_runner == Some(runner.id) {
                crate::tr!("Neustart läuft …")
            } else if (app.restoring_local_runners || app.restore_local_runners_at.is_some())
                && !app.snapshot.iter().flat_map(|snapshot| &snapshot.runners)
                    .any(|registered| registered.id == runner.id && app.online && runner_is_online(registered, now))
            {
                crate::tr!("Runner wird gestartet …")
            } else {
                return None;
            };
            Some((runner_key(runner.id), label))
        }).collect()
}

pub(crate) fn runner_management_incompatible(app: &App) -> bool {
    app.snapshot.as_deref().is_none_or(|s| !server_supports(s, factory_protocol::RUNNER_MANAGEMENT_CAPABILITY))
}

#[derive(Clone, Copy)]
enum RunnerNodeAction { Details(RunnerId), Remove(RunnerId), Restart(RunnerId) }

const ROW_HEIGHT: f32 = 308.0;
const NODE_HEIGHT: f32 = 284.0;
const NODE_FILL: Color32 = Color32::from_rgb(29, 34, 43);
const MIN_NODE_WIDTH: f32 = 200.0;
const STANDARD_COLUMN_GAP: f32 = 40.0;
const LOCAL_RETURN_COLUMN_GAP: f32 = 72.0;
const RUNNER_ROLE_ROW_HEIGHT: f32 = 24.0;

fn runner_role_row_height(node: &Node) -> f32 {
    // Runner roles occupy y=123, between version and compatibility.
    // Reserve the slot independently of the role text or connectivity state.
    if node.id.starts_with("runner:") { RUNNER_ROLE_ROW_HEIGHT } else { 0.0 }
}

fn node_height(node: &Node) -> f32 {
    let height = if node.resources.is_some() { NODE_HEIGHT } else { NODE_HEIGHT - 72.0 };
    height + runner_role_row_height(node)
}

fn edge_route(a: Rect, b: Rect, server_on_left: bool, row: usize, rows: usize) -> [Pos2; 4] {
    let mut start = a.right_center();
    let mut end = b.left_center();
    // Keep the first server/runner lane horizontal even when the runner's
    // extra role row makes its card taller than the server card.
    if server_on_left && row == 0 && (b.top()..=b.bottom()).contains(&start.y) {
        end.y = start.y;
    }
    let mut fraction = 0.5;
    if row > 0 {
        // Separate ports at the server. Put the elbow of each lower branch
        // closer to the server so it cannot cross an earlier branch.
        let port_step = (72.0 / (rows - 1) as f32).min(24.0);
        let depth = row as f32 / (rows - 1) as f32;
        if server_on_left {
            start.y += row as f32 * port_step;
            fraction = 0.75 - 0.25 * depth;
        } else {
            end.y += row as f32 * port_step;
            fraction = 0.25 + 0.25 * depth;
        }
    }
    let elbow = egui::lerp(start.x..=end.x, fraction);
    [start, Pos2::new(elbow, start.y), Pos2::new(elbow, end.y), end]
}

fn local_runner_route(server: Rect, runner: Rect, row: usize, rows: usize) -> [Pos2; 4] {
    let depth = row as f32 / rows.saturating_sub(1).max(1) as f32;
    let end = runner.right_center();
    let gap = server.left() - end.x;
    // Clear the server card, then return directly into the runner's right port.
    let start = server.right_bottom() - Vec2::new(0.0, 10.0 + 10.0 * depth);
    let right = start.x + gap * (0.34 + 0.10 * depth);
    [start, Pos2::new(right, start.y), Pos2::new(right, end.y), end]
}

fn graph(ui: &mut egui::Ui, id: &str, graph: &Graph, removable: &[(String, RunnerId)], loading: &[(String, &str)]) -> Option<RunnerNodeAction> {
    let mut remove = None;
    if graph.columns.iter().all(|(_, nodes)| nodes.is_empty()) {
        ui.colored_label(
            MUTED,
            crate::tr!("Keine Runner oder Instanzen in diesem Bereich gemeldet."),
        );
        return None;
    }
    let n = graph.columns.len();
    let client_rows = graph.edges.iter().filter(|(_, to, _)| to == "server").count();
    let column_gap = if n == 3 && graph.columns[0].1.len() > client_rows {
        LOCAL_RETURN_COLUMN_GAP
    } else {
        STANDARD_COLUMN_GAP
    };
    let width = ui.available_width().max(n as f32 * (MIN_NODE_WIDTH + column_gap));
    let height = 40.0 + graph
        .columns
        .iter()
        .map(|(_, nodes)| nodes.iter().map(|node| node_height(node) + ROW_HEIGHT - NODE_HEIGHT).sum::<f32>())
        .fold(0.0, f32::max);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let col = width / n as f32;
    let node_width = (col - column_gap).min(280.0);
    let mut placements = vec![];
    for (column, (title, nodes)) in graph.columns.iter().enumerate() {
        let x = rect.left() + col * (column as f32 + 0.5);
        ui.painter().text(
            Pos2::new(x, rect.top() + 14.0),
            egui::Align2::CENTER_CENTER,
            title,
            FontId::proportional(14.0),
            MUTED,
        );
        let mut top = rect.top() + 42.0;
        for (row, node) in nodes.iter().enumerate() {
            let height = node_height(node);
            let center = Pos2::new(x, top + height * 0.5);
            placements.push((
                node,
                Rect::from_center_size(center, Vec2::new(node_width, height)),
                column,
                row,
            ));
            top += height + ROW_HEIGHT - NODE_HEIGHT;
        }
    }
    let mut internet_badges = Vec::new();
    for (from, to, color) in &graph.edges {
        let restarting_edge = loading.iter().any(|(key, _)| key == from || key == to);
        let color = if restarting_edge { BLUE } else { *color };
        let a = placements.iter().find(|(node, ..)| node.id == *from);
        let b = placements.iter().find(|(node, ..)| node.id == *to);
        if let (Some((source, a, _, source_row)), Some((destination, b, dest_col, dest_row))) = (a, b) {
            let from_server = from == "server";
            let (route, center) = if from_server && *dest_col == 0 {
                let route = local_runner_route(*a, *b, *dest_row - client_rows,
                    graph.columns[0].1.len() - client_rows);
                (route.to_vec(), route[2].lerp(route[3], 0.5))
            } else {
                let (row, rows) = if from_server {
                    (*dest_row, graph.columns[*dest_col].1.len())
                } else if to == "server" {
                    (*source_row, client_rows)
                } else {
                    (0, 1)
                };
                let route = edge_route(*a, *b, from_server, row, rows);
                (route.to_vec(), route[1].lerp(route[2], 0.5))
            };
            let target = if from_server { route[0] } else { route[route.len() - 1] };
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new(("test-infrastructure-edge-target", from, to)), target);
                d.insert_temp(egui::Id::new(("test-infrastructure-edge-route", from, to)), route.clone());
            });
            ui.painter().add(egui::epaint::PathShape::line(
                route,
                Stroke::new(2.0_f32, color.gamma_multiply(0.55)),
            ));
            ui.painter().circle_filled(target, 5.0, color);
            let internet = (to == "server" && (graph.internet_client.as_ref() == Some(from) || graph.internet_clients.contains(from)))
                || (from_server && graph.internet_runners.contains(to));
            if internet {
                internet_badges.push((center, ui.id().with(("internet-link", from, to))));
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(
                    egui::Id::new(("test-infrastructure-internet-edge", from, to)), center,
                ));
            }
            let compatibility = if from_server { destination.compatibility.as_ref() } else { source.compatibility.as_ref() };
            if let Some(compatibility) = compatibility.filter(|c| !internet && !restarting_edge && c.state != CompatibilityState::Unknown) {
                ui.painter().circle_filled(center, 13.0, Color32::from_rgb(21, 25, 32));
                ui.painter().text(center, egui::Align2::CENTER_CENTER, compatibility.icon(),
                    FontId::proportional(19.0), compatibility.color());
                let badge = crate::design::InfoTooltip::new(format!("{} / {}", source.title, destination.title), "")
                    .section(crate::tr!("Kompatibilität"), format!("{}\n{}", compatibility.label, compatibility.detail))
                    .show(ui.interact(Rect::from_center_size(center, Vec2::splat(26.0)),
                        ui.id().with(("compatibility-edge", from, to)), Sense::hover()));
                badge.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true,
                    format!("{} / {}: {}",source.title,destination.title,compatibility.label)));
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-infrastructure-compatibility-edge",from,to)),badge.rect));
            }
        }
    }
    for (center, id) in internet_badges {
        crate::connection_info::internet_link_badge(ui, ui.painter(), center, id);
    }
    for (node, rect, column, ..) in placements {
        let detail_offset = runner_role_row_height(node);
        let loading_label = loading.iter().find(|(key, _)| key == &node.id).map(|(_, label)| *label);
        let is_restarting = loading_label.is_some();
        let cloud = column == 2 || node.id == "server" && graph.internet;
        let runner_id = node.id.strip_prefix("runner:").and_then(|id| id.parse::<RunnerId>().ok());
        let managed_runner = removable.iter().find(|(key, _)| key == &node.id);
        let restart_rect = Rect::from_center_size(rect.right_top() - Vec2::new(34.0, 0.0), Vec2::splat(26.0));
        let response = ui.interact(rect, ui.id().with((id, &node.id)), if runner_id.is_some() && !is_restarting { Sense::click() } else { Sense::hover() });
        let response = if let Some(runner) = runner_id.filter(|_| !is_restarting) {
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true,
                node.role.as_ref().map_or_else(||node.title.clone(),|role|format!("{} · {role}",node.title))));
            if response.clicked() && !(managed_runner.is_some() && response.interact_pointer_pos().is_some_and(|pos| restart_rect.contains(pos))) {
                remove = Some(RunnerNodeAction::Details(runner));
            }
            response
        } else { response };
        let hovered = response.hovered() && !is_restarting;
        let border = if is_restarting { BLUE } else { node.color };
        ui.painter().rect_filled(
            rect,
            10,
            if hovered {
                Color32::from_rgb(45, 55, 70)
            } else {
                crate::design::tile_fill(NODE_FILL)
            },
        );
        ui.painter().rect_stroke(
            rect,
            10,
            Stroke::new(
                if hovered { 1.5_f32 } else { 1.0_f32 },
                border.gamma_multiply(if hovered { 1.0 } else { 0.5 }),
            ),
            egui::StrokeKind::Inside,
        );
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(("test-overview-node", id, &node.id)), rect));
        if let Some(label) = loading_label {
            response.widget_info(|| egui::WidgetInfo::labeled(
                egui::WidgetType::Label, true, format!("{}: {label}", node.title),
            ));
            if ui.is_rect_visible(rect) {
                let center = rect.center();
                let title = ui.painter().layout_job(crate::design::elided_text_job(
                    node.title.clone(), FontId::proportional(16.0), ui.visuals().text_color(), rect.width() - 28.0, 1,
                ));
                ui.painter().galley(rect.left_top() + Vec2::new(14.0, 12.0), title, ui.visuals().text_color());
                egui::Spinner::new().color(BLUE).paint_at(ui, Rect::from_center_size(
                    center - Vec2::new(0.0, 12.0), Vec2::splat(32.0),
                ));
                ui.painter().text(center + Vec2::new(0.0, 20.0), egui::Align2::CENTER_CENTER,
                    label, FontId::proportional(14.0), ui.visuals().text_color());
            }
            continue;
        }
        ui.painter().text(
            rect.left_top() + Vec2::new(14.0, 23.0),
            egui::Align2::LEFT_CENTER,
            node.icon,
            FontId::proportional(25.0),
            node.color,
        );
        let title_job = crate::design::elided_text_job(
            node.title.clone(),
            FontId::proportional(16.0),
            ui.visuals().text_color(),
            rect.width() - 60.0
                - if removable.iter().any(|(key, _)| key == &node.id) { 34.0 } else { 0.0 }
                - if cloud { 30.0 } else { 0.0 },
            1,
        );
        let title = ui.painter().layout_job(title_job);
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-infrastructure-title", &node.id)),
            Rect::from_min_size(rect.left_top() + Vec2::new(48.0, 12.0), title.size())));
        ui.painter()
            .with_clip_rect(rect.shrink(8.0).intersect(ui.clip_rect()))
            .galley(
                rect.left_top() + Vec2::new(48.0, 12.0),
                title,
                ui.visuals().text_color(),
            );
        if cloud {
            let center = rect.right_top() + Vec2::new(-16.0, 18.0);
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                egui_phosphor::regular::CLOUD,
                FontId::proportional(20.0),
                MUTED,
            );
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(
                egui::Id::new(("test-infrastructure-cloud", &node.id)),
                Rect::from_center_size(center, Vec2::splat(24.0)),
            ));
        }
        for (text, size, color, y) in node
            .address
            .as_ref()
            .map(|address| (address, 12.0, MUTED, 49.0))
            .into_iter()
            .chain(node.role.as_ref().map(|role| (role, 12.0, MUTED, 123.0)))
            .chain(node.service.as_ref().map(|service| (service, 12.0, MUTED, 146.0 + detail_offset)))
            .chain(node.sync.as_ref().map(|(sync, color)| (sync, 12.0, *color, 194.0 + detail_offset)))
            .chain(node.resources.iter().flat_map(|resources| resources.lines.iter().enumerate()
                .map(|(index, line)| (line, 12.0, resources.color, 218.0 + detail_offset + index as f32 * 23.0))))
            .chain([
                (&node.status, 14.0, node.color, 73.0),
                (&node.version, 12.0, MUTED, 99.0),
                (&node.activity, 12.0, MUTED, 171.0 + detail_offset),
            ])
        {
            let galley = ui.painter().layout_job(crate::design::elided_text_job(
                text.clone(),
                FontId::proportional(size),
                color,
                rect.width() - 28.0,
                1,
            ));
            let position = rect.left_top() + Vec2::new(14.0, y - galley.size().y / 2.0);
            #[cfg(test)]
            if !text.is_empty() && node.resources.as_ref().is_some_and(|resources| resources.lines.contains(text)) {
                ui.ctx().data_mut(|d| d.insert_temp(
                    egui::Id::new(("test-infrastructure-resource", &node.id, text)),
                    Rect::from_min_size(position, galley.size())));
            }
            #[cfg(test)]
            if node.address.as_ref() == Some(text) {
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-infrastructure-ip", &node.id)),
                    Rect::from_min_size(position, galley.size())));
            }
            #[cfg(test)]
            if text == &node.version {
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-infrastructure-version",&node.id)),
                    Rect::from_min_size(position,galley.size())));
            }
            ui.painter().galley(position, galley, color);
        }
        if let Some(compatibility) = node.compatibility.as_ref().filter(|c| c.state != CompatibilityState::Unknown) {
            let compatibility_y = 123.0 + detail_offset;
            let center = rect.left_top() + Vec2::new(22.0, compatibility_y);
            ui.painter().text(center, egui::Align2::CENTER_CENTER, compatibility.icon(),
                FontId::proportional(17.0), compatibility.color());
            let label = ui.painter().layout_job(crate::design::elided_text_job(
                compatibility.label.into(), FontId::proportional(13.0), compatibility.color(), rect.width()-52.0, 1));
            ui.painter().galley(rect.left_top() + Vec2::new(36.0,compatibility_y-label.size().y*0.5),label,compatibility.color());
            let badge = crate::design::InfoTooltip::new(compatibility.label, &compatibility.detail)
                .show(ui.interact(Rect::from_min_size(rect.left_top()+Vec2::new(12.0,compatibility_y-12.0),
                    Vec2::new(rect.width()-24.0,24.0)),ui.id().with(("compatibility",&node.id)),Sense::hover()));
            badge.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label,true,
                format!("{}: {}",compatibility.label,compatibility.detail)));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-infrastructure-compatibility",&node.id)),badge.rect));
        }
        // A disabled action still needs its own explanation, not the card's overview.
        let action_hovered = managed_runner.is_some() && ui.input(|input|
            input.pointer.hover_pos().is_some_and(|position|
                restart_rect.contains(position)
                    || Rect::from_center_size(rect.right_top(), Vec2::splat(26.0)).contains(position)));
        if !action_hovered { response.clone().on_hover_ui(|ui| {
            crate::design::tooltip_title(ui, &node.title);
            ui.monospace(&node.version);
            crate::design::tooltip_section(ui, crate::tr!("Status"));
            ui.colored_label(node.color, &node.status);
            if let Some((sync, color)) = &node.sync {
                crate::design::tooltip_section(ui, crate::tr!("Sync"));
                ui.colored_label(*color, sync);
                ui.label(crate::tr!("Vergleicht die bestätigten Git-Projektstände des Runners mit der Factory."));
            }
            if let Some(compatibility) = node.compatibility.as_ref().filter(|c| !c.detail.is_empty()) {
                crate::design::tooltip_section(ui, crate::tr!("Kompatibilität"));
                if compatibility.state != CompatibilityState::Unknown {
                    ui.colored_label(compatibility.color(),compatibility.label);
                }
                ui.add(egui::Label::new(&compatibility.detail).wrap());
            }
            crate::design::tooltip_section(ui, crate::tr!("Details"));
            ui.add(egui::Label::new(&node.detail).wrap());
            if let Some(resources) = &node.resources {
                crate::design::tooltip_section(ui, crate::tr!("Ressourcen"));
                for line in &resources.lines { if !line.is_empty() { ui.label(line); } }
                ui.add(egui::Label::new(&resources.detail).wrap());
            }
        }); }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Label,
                true,
                format!(
                    "{} · {}{} · {} · {}{}{}",
                    node.title,
                    node.address
                        .as_ref()
                        .map_or_else(String::new, |address| format!("{address} · ")),
                    node.status,
                    node.activity,
                    node.version,
                    node.sync.as_ref().map_or_else(String::new, |(sync, _)| format!(" · {sync}")),
                    node.resources.as_ref().map_or_else(String::new, |resources| format!(" · {}", resources.lines.join(" · "))),
                ),
            )
        });
        if let Some((_, runner)) = managed_runner {
            let button_rect = Rect::from_center_size(rect.right_top(), Vec2::splat(26.0));
            let button = ui.interact(button_rect, ui.id().with(("remove-local-runner", runner)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(crate::tr!("Lokalen Runner entfernen"));
            ui.painter().circle_filled(button_rect.center(), 13.0,
                if button.hovered() { crate::design::HOVER_FILL } else { Color32::from_rgb(29, 34, 43) });
            ui.painter().circle_stroke(button_rect.center(), 13.0,
                Stroke::new(1.0_f32, crate::design::SEPARATOR_COLOR));
            ui.painter().text(button_rect.center(), egui::Align2::CENTER_CENTER,
                egui_phosphor::regular::X, FontId::proportional(14.0), ui.visuals().text_color());
            button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, crate::tr!("Lokalen Runner entfernen")));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-local-runner-remove", *runner)), button.rect));
            if button.clicked() { remove = Some(RunnerNodeAction::Remove(*runner)); }
             let restart_id = ui.id().with(("restart-local-runner", runner));
             let restart = ui.interact(restart_rect, restart_id, Sense::click())
                 .on_hover_cursor(egui::CursorIcon::PointingHand)
                 .on_hover_text(crate::tr!("Lokalen Runner neu starten"));
            ui.painter().circle_filled(restart_rect.center(), 13.0,
                if restart.hovered() { crate::design::HOVER_FILL } else { Color32::from_rgb(29, 34, 43) });
            ui.painter().text(restart_rect.center(), egui::Align2::CENTER_CENTER,
                 egui_phosphor::regular::ARROWS_CLOCKWISE, FontId::proportional(14.0),
                 ui.visuals().text_color());
             restart.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, restart.enabled(), crate::tr!("Lokalen Runner neu starten")));
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-local-runner-restart", *runner)), restart.rect));
            if restart.clicked() { remove = Some(RunnerNodeAction::Restart(*runner)); }
        }
    }
    remove
}

#[cfg(test)]
mod tests {
    use super::*;
    use factory_protocol::{ClientPresence, OpenCodeInstance};
    use std::sync::Arc;

    #[test]
    fn infrastructure_runner_role_text_and_icon_are_visible_without_changing_status() {
        for no_intents in [false,true] {
            for online in [false,true] {
                let mut app=live_fixture();
                app.online=online;
                let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
                let runner=&mut snapshot.runners[0];
                runner.capabilities=if no_intents {
                    vec![factory_protocol::NO_INTENTS_CAPABILITY.into()]
                } else {vec![]};
                let node=workers(&app,None,false,now_ms()).columns[0].1.remove(0);
                let role=crate::design::runner_role_label(no_intents);
                let icon=crate::design::runner_icon(no_intents);
                assert_eq!(node.role.as_deref(),Some(role));
                assert_eq!(node.icon,icon);
                let ctx=app.backend.context().clone();
                let mut frame=None;
                for _ in 0..2 {
                    frame=Some(ctx.run(egui::RawInput {
                        screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(1360.0,900.0))),
                        ..Default::default()
                    },|ctx| {egui::CentralPanel::default().show(ctx,|ui|show(ui,&mut app));}));
                }
                let shapes=frame.unwrap().shapes;
                assert!(shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(text)
                    if text.galley.job.text==icon)));
                let role_text=shapes.iter().find_map(|shape|match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text==role=>Some(text),
                    _=>None,
                }).expect("Runner role is painted as text in Infrastructure");
                let version_text=shapes.iter().find_map(|shape|match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text==node.version
                        && text.pos.x==role_text.pos.x && text.pos.y<role_text.pos.y=>Some(text),
                    _=>None,
                }).expect("version stays above role");
                assert!(version_text.pos.y+version_text.galley.size().y<role_text.pos.y);
            }
        }
    }

    #[test]
    fn runner_role_does_not_overlap_compatibility_or_other_card_rows() {
        for scale in [1.0, 1.25, 2.0] {
            for width in [820.0, 1360.0] {
                for state in [CompatibilityState::Compatible, CompatibilityState::Limited,
                    CompatibilityState::Blocked, CompatibilityState::Unknown] {
                    let app = live_fixture();
                    let mut topology = workers(&app, None, false, now_ms());
                    topology.columns.truncate(1);
                    topology.columns.push(("Server", vec![]));
                    topology.columns.push(("Remote", vec![]));
                    let node = &mut topology.columns[0].1[0];
                    node.version = "v0.2.131 · OpenCode 2.4.1".into();
                    node.compatibility = Some(Compatibility {
                        state, label: "Server kompatibel", detail: "Server-Funktionen unterstützt".into(),
                    });
                    node.resources = Some(resource_display(Some(&resource_sample()), true));
                    let rows: Vec<_> = [&node.version, &node.status, &node.activity]
                        .into_iter().chain(node.service.iter())
                        .chain(node.sync.iter().map(|(text, _)| text))
                        .chain(node.resources.iter().flat_map(|resources| resources.lines.iter()))
                        .cloned().chain(["Server kompatibel".into()]).collect();
                    let key = node.id.clone();
                    let ctx = app.backend.context().clone();
                    for frame in 0..2 {
                        let mut input = egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0))),
                            ..Default::default()
                        };
                        input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap()
                            .native_pixels_per_point = Some(scale);
                        let mut role_bounds = Vec::new();
                        let output = ctx.run(input, |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                graph(ui, "role-layout", &topology, &[], &[]);
                                let card: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new((
                                    "test-overview-node", "role-layout", &key,
                                )))).unwrap();
                                // The role slot is at y=123 in 12 pt. Measure both
                                // roles/locales against the actual painted details.
                                for role in ["Nur Chats", "Chats & Intents", "Chats only"] {
                                    let galley = ui.painter().layout_no_wrap(
                                        role.into(), FontId::proportional(12.0), MUTED);
                                    let position = card.left_top() + Vec2::new(14.0, 123.0 - galley.size().y / 2.0);
                                    role_bounds.push(galley.mesh_bounds.translate(position.to_vec2()));
                                }
                            });
                        });
                        let card: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new((
                            "test-overview-node", "role-layout", &key,
                        )))).unwrap();
                        let badge: Option<Rect> = ctx.data_mut(|d| d.get_temp(egui::Id::new((
                            "test-infrastructure-compatibility", &key,
                        ))));
                        if state != CompatibilityState::Unknown {
                            let badge = badge.expect("Compatibility retains its tooltip hit target");
                            assert!(card.contains_rect(badge));
                            assert!(role_bounds.iter().all(|role| !badge.intersects(*role)),
                                "Role and compatibility tooltip must have separate hit areas");
                        } else {
                            assert!(badge.is_none());
                        }
                        let mut checked = 0;
                        let mut row_bounds = Vec::new();
                        for shape in &output.shapes {
                            if let egui::Shape::Text(text) = &shape.shape {
                                if rows.iter().any(|row| row == text.galley.text()) {
                                    let bounds = text.galley.mesh_bounds.translate(text.pos.to_vec2());
                                    assert!(card.contains_rect(bounds), "Card must contain {:?}", text.galley.text());
                                    assert!(role_bounds.iter().all(|role| !bounds.intersects(*role)),
                                        "scale {scale}, width {width}, frame {frame}, state {state:?}: {:?} overlaps runner role",
                                        text.galley.text());
                                    assert!(row_bounds.iter().all(|other| !bounds.intersects(*other)),
                                        "Following rows must not overlap: {:?}", text.galley.text());
                                    row_bounds.push(bounds);
                                    checked += 1;
                                }
                            }
                        }
                        assert!(checked >= 7, "Check actual version, service, activity, sync and resource text");
                    }
                }
            }
        }
    }

    fn resource_sample() -> factory_core::resources::ResourceUsage {
        factory_core::resources::ResourceUsage {
            logical_cpus: None,
            workspace_error: None,
            captured_unix_ms: now_ms(), host_cpu_percent: Some(79.0),
            host_memory_used_bytes: 6 * 1024 * 1024 * 1024,
            host_memory_total_bytes: 16 * 1024 * 1024 * 1024,
            process_cpu_percent: Some(125.0), process_memory_bytes: 358 * 1024 * 1024,
            own_process_memory_bytes: Some(98 * 1024 * 1024),
        }
    }

    #[test]
    fn resource_labels_distinguish_service_host_missing_and_offline_values() {
        let usage = resource_sample();
        let display = resource_display(Some(&usage), true);
        assert_eq!(display.lines[0], "CPU 125 % · Host 79 %");
        assert_eq!(display.lines[1], "RAM 358 MiB");
        assert_eq!(display.lines[2], crate::tr!("Host-RAM: {} / {}", "6.0 GiB", "16.0 GiB"));
        let missing = resource_display(None, true);
        assert_eq!(missing.lines[0], crate::tr!("CPU / RAM: nicht verfügbar"));
        let offline = resource_display(Some(&usage), false);
        assert_eq!(offline.lines[0], crate::tr!("CPU / RAM: Stand veraltet"));
        assert!(!offline.lines.iter().any(|line| line.contains("125")));
        let mut initial = usage;
        initial.process_cpu_percent = None;
        initial.host_cpu_percent = None;
        assert_eq!(resource_display(Some(&initial), true).lines[0], "CPU — · Host —");
        initial.own_process_memory_bytes=None;
        assert_eq!(resource_display(Some(&initial), true).lines[1], "RAM 358 MiB");
        initial.process_memory_bytes = 1536 * 1024 * 1024;
        assert_eq!(resource_display(Some(&initial), true).lines[1], "RAM 1536 MiB");
    }

    #[test]
    fn factory_and_runner_resource_lines_are_visible_inside_their_nodes() {
        for size in [Vec2::new(820.0, 560.0), Vec2::new(1360.0, 900.0)] {
            let mut app = live_fixture();
            let sample = resource_sample();
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.server_resources = Some(sample.clone());
            snapshot.runners[0].resources = Some(sample.clone());
            let runner = runner_key(snapshot.runners[0].id);
            let lines = resource_display(Some(&sample), true).lines;
            let ctx = app.backend.context().clone();
            for _ in 0..3 {
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default()
                }, |ctx| { egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app)); });
            }
            for node in ["server", runner.as_str()] {
                let card: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", node)))).unwrap();
                let mut previous_bottom = card.top() + 200.0;
                for line in &lines {
                    let rect: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-infrastructure-resource", node, line)))).unwrap();
                    assert!(card.contains_rect(rect), "{size:?}: {line}: {card:?} / {rect:?}");
                    assert!(rect.top() > previous_bottom, "Resource rows must not overlap");
                    previous_bottom = rect.bottom();
                }
            }
        }
    }

    fn live_fixture() -> App {
        let mut app = crate::tests::fixture();
        app.online = true;
        let now = now_ms();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.runners[0].last_seen_unix_ms = now;
        app.instances = vec![OpenCodeInstance {
            id: "instance-one".into(),
            runner_id: s.runners[0].id,
            commands: vec![s.commands[0].id],
            observed_unix_ms: now,
        }];
        app.clients = vec![ClientPresence {
            ping_ms: None,
            operating_system: None,
            version:Some(env!("CARGO_PKG_VERSION").into()),
            protocol_version:Some(factory_protocol::PROTOCOL_VERSION),
            ip: Some("192.0.2.10".parse().unwrap()),
            reported_internet: false,
            id: "client-test".into(),
            name: "Desktop".into(),
            device_id: None,
            observed_unix_ms: now,
        }];
        app
    }

    #[test]
    fn runner_details_summarize_duplicate_opencode_read_failures_and_keep_other_errors() {
        let mut app = live_fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let id = snapshot.runners[0].id;
        snapshot.runners[0].issues = vec![factory_protocol::RunnerIssue {
            retrying: None,
            operation: "Command 123".into(),
            message: "OpenCode read transport unavailable".into(),
        }, factory_protocol::RunnerIssue {
            retrying: None,
            operation: "Command polling and maintenance".into(),
            message: "Reading session: OpenCode read transport unavailable".into(),
        }, factory_protocol::RunnerIssue {
            retrying: None,
            operation: "Result delivery 123".into(),
            message: "Snapshot upload failed: HTTP 500".into(),
        }, factory_protocol::RunnerIssue {
            retrying: None,
            operation: "Command 123".into(),
            message: "Uploading snapshot bundle for command 123: Factory nicht erreichbar".into(),
        }];
        assert_eq!(runner_issue_lines(&snapshot.runners[0].issues).collect::<Vec<_>>(), [
            opencode_read_notice(), &format!("{}: {}", crate::tr!("Ergebnisübertragung ausstehend"), result_delivery_notice()),
        ]);
        crate::dialogs::RunnerEditor::open(&mut app, id, "Laptop".into(), "Online".into());
        let ctx = app.backend.context().clone();
        let render = |app: &mut App| ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
                ..Default::default()
            }, |ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); });
        let _ = render(&mut app); // Modal sizing pass.
        let output = render(&mut app);
        let visible = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()), _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(visible.iter().filter(|&&line| line == opencode_read_notice()).count(), 1, "{visible:?}");
        assert!(visible.contains(&crate::tr!("Ergebnisübertragung ausstehend")), "{visible:?}");
        assert!(visible.contains(&result_delivery_notice()), "{visible:?}");
        assert!(!visible.iter().any(|line| line.contains("Snapshot upload failed")), "{visible:?}");
        assert!(!visible.contains(&crate::tr!("Fehlerhaft")), "{visible:?}");
        assert!(!visible.iter().any(|line| line.contains("OpenCode read transport unavailable")), "{visible:?}");
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues
            .retain(|issue| !is_result_delivery_issue(issue));
        let output = render(&mut app);
        let visible = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()), _ => None,
        }).collect::<Vec<_>>();
        assert!(!visible.iter().any(|line| line.contains(crate::tr!("Ergebnisübertragung ausstehend"))), "{visible:?}");
        assert!(!visible.contains(&result_delivery_notice()), "{visible:?}");
        assert!(visible.contains(&opencode_read_notice()), "{visible:?}");
    }

    #[test]
    fn runner_operational_failure_is_red_and_preserves_the_reason() {
        let mut app = live_fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let id = snapshot.runners[0].id;
        snapshot.runners[0].issues = vec![factory_protocol::RunnerIssue {
            retrying: Some(false),
            operation: "Command 123".into(), message: "Workspace storage full".into(),
        }];
        let graph = workers(&app, app.settings.project, false, now_ms());
        let node = graph.columns.iter().flat_map(|(_, nodes)| nodes)
            .find(|node| node.id == runner_key(id)).unwrap();
        assert_eq!(node.color, RED);
        assert_eq!(node.status, crate::tr!("Fehlerhaft"));
        assert!(node.service.as_ref().unwrap().contains("Workspace storage full"));
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.clear();
        let graph = workers(&app, app.settings.project, false, now_ms());
        let node = graph.columns.iter().flat_map(|(_, nodes)| nodes)
            .find(|node| node.id == runner_key(id)).unwrap();
        assert_eq!(node.status, "Online");
    }

    #[test]
    fn pending_delivery_is_yellow_and_clears_after_recovery_without_hiding_other_errors() {
        let mut app = live_fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let id = snapshot.runners[0].id;
        snapshot.runners[0].issues = vec![RunnerIssue {
            retrying: None,
            operation: "Result delivery 123".into(), message: "Factory nicht erreichbar".into(),
        }, RunnerIssue {
            retrying: None,
            operation: "Command 123".into(),
            message: "Uploading snapshot bundle for command 123: Factory nicht erreichbar".into(),
        }];
        let read = |app: &App| {
            let graph = workers(app, app.settings.project, false, now_ms());
            graph.columns.iter().flat_map(|(_, nodes)| nodes)
                .find(|node| node.id == runner_key(id)).unwrap().clone()
        };
        let node = read(&app);
        assert_eq!(node.color, AMBER);
        assert_eq!(node.status, crate::tr!("Ergebnisübertragung ausstehend"));
        assert!(node.service.as_ref().unwrap().contains(result_delivery_notice()));
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.push(RunnerIssue {
            retrying: Some(false),
            operation: "Command 456".into(), message: "Workspace storage full".into(),
        });
        assert_eq!(read(&app).color, RED);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.remove(0);
        assert_eq!(read(&app).color, RED);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.clear();
        assert_eq!(read(&app).color, GREEN);
        assert_eq!(read(&app).status, "Online");
    }

    #[test]
    fn automatic_runner_retries_are_yellow_but_stopped_recovery_stays_red() {
        let mut issues = vec![RunnerIssue { retrying: None, operation: "Direct cleanup".into(), message: "HTTP 503".into() },
            RunnerIssue { retrying: None, operation: "Command 123".into(), message: "OpenCode read transport unavailable".into() }];
        assert_eq!(runner_issue_status(&issues).unwrap().1, AMBER);
        issues.push(RunnerIssue { retrying: Some(false), operation: "Command 456".into(), message: "Workspace storage full".into() });
        assert_eq!(runner_issue_status(&issues).unwrap().1, RED);
        issues.clear();
        assert!(runner_issue_status(&issues).is_none());
        for (operation, message) in [("Result delivery 123", "Factory nicht erreichbar"),
            ("Command 123", "OpenCode read transport unavailable")] {
            let issue = RunnerIssue { operation: operation.into(), message: message.into(), retrying: Some(false) };
            assert!(!is_result_delivery_issue(&issue));
            assert!(!is_opencode_read_transport_issue(&issue));
            assert_eq!(runner_issue_status(&[issue]).unwrap().1, RED);
        }
    }

    #[test]
    fn retry_recovery_cycles_never_show_a_red_runner() {
        let mut app = live_fixture();
        let id = app.snapshot.as_ref().unwrap().runners[0].id;
        let read = |app: &App| {
            let graph = workers(app, app.settings.project, false, now_ms());
            graph.columns.iter().flat_map(|(_, nodes)| nodes)
                .find(|node| node.id == runner_key(id)).unwrap().color
        };
        for (operation, retrying) in [("Command receive", None), ("Command wait 123", None),
            ("Command 123", None), ("New retry operation", Some(true))] {
            for _ in 0..10 {
                Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues = vec![RunnerIssue {
                    operation: operation.into(), message: "Factory nicht erreichbar".into(), retrying,
                }];
                assert_eq!(read(&app), AMBER);
                Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.clear();
                assert_eq!(read(&app), GREEN);
            }
        }
    }

    #[test]
    fn runner_storage_failure_is_red_and_preserves_the_concrete_error() {
        let mut app = live_fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let id = snapshot.runners[0].id;
        let project = app.settings.project;
        let mut usage = resource_sample();
        usage.workspace_error = Some("Workspace storage full: No space left on device".into());
        snapshot.runners[0].resources = Some(usage);
        let graph = workers(&app, project, false, now_ms());
        let node = graph.columns.iter().flat_map(|(_, nodes)| nodes)
            .find(|node| node.id == runner_key(id)).unwrap();
        assert_eq!(node.color, RED);
        assert_eq!(node.status, crate::tr!("Arbeitsbereich nicht verfügbar"));
        assert!(node.service.as_ref().unwrap().contains("No space left on device"));
    }

    #[test]
    fn runner_sync_labels_and_header_color_follow_confirmed_project_state() {
        use factory_protocol::project_sync::{ProjectStatus, RunnerStatus};
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        let ctx = app.backend.context().clone();
        // Check the base color; the separate header animation test checks pulsing.
        ctx.style_mut(|style| style.animation_time = 0.0);
        let mut slot = None;
        use egui_phosphor::regular::CPU;
        let id = app.snapshot.as_ref().unwrap().runners[0].id;
        let project = app.settings.project.unwrap();
        for (frame, (behind, blocked, syncing, color, label)) in [
            (3, 0, false, AMBER, "3 Projekte hinterher"),
            (3, 1, false, AMBER, "3 Projekte hinterher · Sync blockiert"),
            (3, 1, true, BLUE, "3 Projekte hinterher · Sync blockiert · Andere Syncs laufen"),
            (3, 0, true, BLUE, "3 Projekte hinterher · Sync läuft"),
            (0, 0, false, GREEN, "Sync aktuell"),
        ].into_iter().enumerate() {
            let runner = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0];
            runner.project_sync = Some(RunnerStatus {
                projects: 3, behind, blocked, syncing,
            });
            runner.project_sync_status.insert(project, ProjectStatus {
                confirmed: behind == 0, repair_pending: blocked > 0, syncing, ..Default::default()
            });
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
                time: Some((frame as f64 + 0.5) * 0.085),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            let rect: Rect = ctx.data(|data| data.get_temp(egui::Id::new(("test-header-runner", id)))).unwrap();
            assert_eq!(rect, *slot.get_or_insert(rect), "Sync changes must not reflow the header");
            let painted = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if rect.contains(text.pos) && text.galley.job.text == CPU =>
                    Some(text.galley.job.sections[0].format.color),
                _ => None,
            });
            assert_eq!(painted, Some(color), "{label}");
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.job.text == label)), "{label}");
        }
        let runner = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0];
        runner.connection = ConnectionState::Unreachable;
        assert_eq!(workers(&app, None, false, now_ms()).columns[0].1[0].sync.as_ref().unwrap().0,
            crate::tr!("Sync zuletzt aktuell"));
    }

    #[test]
    fn server_address_remains_visible_online_and_offline() {
        let mut app = live_fixture();
        for address in ["http://192.168.1.20:8080", "http://[::1]:8080"] {
            app.server = address.into();
            for online in [true, false] {
                app.online = online;
                let graph = infrastructure(&app, now_ms());
                let server = &graph.columns[1].1[0];
                assert_eq!(server.address.as_deref(), Some(address));
                assert_eq!(server.status, if online { "Verbunden" } else { "Offline" });
            }
        }
    }

    #[test]
    fn infrastructure_marks_this_desktops_internet_link_behind_a_reverse_proxy() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        app.server = "https://yoloforge.trigon-media.com".into();
        app.server_peer = Some("8.8.8.8".parse().unwrap());
        let desktop_id = RequestId::new();
        app.backend.desktop_id = Some(desktop_id);
        app.clients[0].id = format!("legacy:{desktop_id}");
        app.clients[0].ip = Some("192.168.64.4".parse().unwrap());
        let mut other = app.clients[0].clone();
        other.id = format!("legacy:{}", RequestId::new());
        app.clients.push(other);
        let own_key = format!("client:legacy:{desktop_id}");
        let ctx = app.backend.context().clone();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
            ..Default::default()
        };
        assert_eq!(infrastructure(&app, now_ms()).internet_client.as_deref(), Some(own_key.as_str()));
        for online in [true, false] {
            app.online = online;
            let output = ctx.run(input(), |ctx| app.draw_shell(ctx));
            let globes = output.shapes.iter().filter(|shape| matches!(
                &shape.shape, egui::epaint::Shape::Text(text)
                    if text.galley.job.text == crate::connection_info::INTERNET_ICON
            ));
            assert_eq!(globes.count(), usize::from(online));
            if online {
                let compatibility = ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
                    "test-infrastructure-compatibility-edge", &own_key, "server",
                ))));
                assert!(compatibility.is_none(), "The globe replaces the duplicate edge status");
            }
        }
        app.online = true;
        app.server_peer = Some("192.168.1.20".parse().unwrap());
        assert!(infrastructure(&app, now_ms()).internet_client.is_none());
    }

    #[test]
    fn infrastructure_marks_the_fresh_android_internet_edge_without_a_public_ip() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        let mut android = app.clients[0].clone();
        android.id = "android-test".into();
        android.name = "Android".into();
        android.ip = None;
        android.reported_internet = true;
        app.clients.push(android);
        let ctx = app.backend.context().clone();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
            ..Default::default()
        };
        let badge_id = egui::Id::new(("test-infrastructure-internet-edge", "client:android-test", "server"));
        for (online, age, reported, expected) in [
            (true, 0, true, true), (true, 0, false, false),
            (true, 30_000, true, false), (false, 0, true, false),
        ] {
            app.online = online;
            app.clients[1].observed_unix_ms = now_ms() - age;
            app.clients[1].reported_internet = reported;
            ctx.data_mut(|d| d.remove::<Pos2>(badge_id));
            let output = ctx.run(input(), |ctx| app.draw_shell(ctx));
            let globes = output.shapes.iter().filter(|shape| matches!(
                &shape.shape, egui::epaint::Shape::Text(text)
                    if text.galley.job.text == crate::connection_info::INTERNET_ICON
            ));
            assert_eq!(globes.count(), usize::from(expected));
            assert_eq!(ctx.data_mut(|d| d.get_temp::<Pos2>(badge_id)).is_some(), expected);
        }
    }

    #[test]
    fn runner_columns_and_ports_preserve_remote_and_local_routes() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        app.server = "https://factory.example".into();
        app.server_peer = Some("8.8.8.8".parse().unwrap());
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let mut hosted = snapshot.runners[0].clone();
        hosted.id = RunnerId::new();
        hosted.location = RunnerLocation::Server;
        hosted.connection = ConnectionState::Online;
        let hosted_key = runner_key(hosted.id);
        let mut remote = hosted.clone();
        remote.id = RunnerId::new();
        remote.location = RunnerLocation::Local;
        let remote_key = runner_key(remote.id);
        let desktop = &mut snapshot.runners[0];
        desktop.location = RunnerLocation::Local;
        desktop.connection = ConnectionState::Online;
        let desktop_key = runner_key(desktop.id);
        app.local_runners.push(crate::local_runners::fixture(desktop.id, &app.server));
        let pending = RunnerId::new();
        app.local_runners.push(crate::local_runners::fixture(pending, &app.server));
        let pending_key = runner_key(pending);
        snapshot.runners.push(remote);
        snapshot.runners.push(hosted);
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let headings: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) => match text.galley.job.text.as_str() {
                heading @ ("Local" | "Server" | "Remote") => Some(heading),
                _ => None,
            },
            _ => None,
        }).collect();
        assert_eq!(headings, ["Local", "Server", "Remote"]);
        let route = |key: &String| ctx.data_mut(|d| d.get_temp::<Vec<Pos2>>(
            egui::Id::new(("test-infrastructure-edge-route", "server", key)),
        )).unwrap();
        let card = |key: &str| ctx.data_mut(|d| d.get_temp::<Rect>(
            egui::Id::new(("test-overview-node", "all", key)),
        )).unwrap();
        let server = card("server");
        let local = card(&desktop_key);
        for key in ["server", "client:client-test", &desktop_key, &pending_key, &remote_key, &hosted_key] {
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(r)
                if r.rect == card(key) && r.fill == NODE_FILL.gamma_multiply(0.8))),
                "Idle infrastructure tile {key} must have a translucent fill");
        }
        assert_eq!(local.center().x, card("client:client-test").center().x);
        assert_eq!(local.center().x, card(&pending_key).center().x);
        assert!(local.right() < server.left());
        assert!(server.right() < card(&remote_key).left());
        assert_eq!(card(&remote_key).center().x, card(&hosted_key).center().x);
        let cloud = |key: &String| ctx.data_mut(|d| d.get_temp::<Rect>(
            egui::Id::new(("test-infrastructure-cloud", key)),
        ));
        assert!(cloud(&remote_key).is_some());
        assert!(cloud(&hosted_key).is_some());
        assert!(cloud(&desktop_key).is_none());
        assert!(ctx.data_mut(|d| d.get_temp::<Rect>(
            egui::Id::new(("test-infrastructure-cloud", "server")),
        )).is_some());
        let direct = route(&hosted_key);
        let remote = route(&remote_key);
        let local_route = route(&desktop_key);
        assert!(card(&hosted_key).height() > server.height(), "Runner role has its own vertical space");
        assert!(direct.iter().all(|point| point.y == direct[0].y));
        assert_eq!(direct[3].x, card(&hosted_key).left());
        assert!(card(&hosted_key).contains(direct[3]));
        assert_eq!(remote[0].x, server.right());
        assert_eq!(remote[3], card(&remote_key).left_center());
        assert_eq!(local_route[0].x, server.right());
        assert!(local_route[0].y > remote[0].y);
        assert!(local_route[1].x > server.right() && local_route[1].x < remote[1].x);
        assert!(local_route[2].y > server.bottom());
        assert_eq!(local_route[2].y, local.right_center().y);
        assert_eq!(local_route[3], local.right_center());
        assert_eq!(route(&pending_key)[3], card(&pending_key).right_center());
        let globe = |key: &String| ctx.data_mut(|d| d.get_temp::<Pos2>(
            egui::Id::new(("test-infrastructure-internet-edge", "server", key)),
        ));
        assert_eq!(globe(&hosted_key), None);
        assert_eq!(globe(&remote_key), None);
        assert_eq!(globe(&desktop_key), Some(local_route[2].lerp(local_route[3], 0.5)));
    }

    #[test]
    fn registered_local_runner_stays_left_when_factory_is_opened_at_another_url() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        app.server = "https://factory.example".into();
        let alternate_url = "http://192.168.1.20:7432";
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let local = snapshot.runners[0].id;
        let mut remote = snapshot.runners[0].clone();
        remote.id = RunnerId::new();
        let remote_key = runner_key(remote.id);
        snapshot.runners.push(remote);
        let unregistered = RunnerId::new();
        app.local_runners.push(crate::local_runners::fixture(local, alternate_url));
        app.local_runners.push(crate::local_runners::fixture(unregistered, alternate_url));
        let ctx = app.backend.context().clone();
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let card = |key: &str| ctx.data_mut(|d| d.get_temp::<Rect>(
            egui::Id::new(("test-overview-node", "all", key)),
        ));
        let local_key = runner_key(local);
        let local_card = card(&local_key).unwrap();
        let server = card("server").unwrap();
        assert!(local_card.right() < server.left());
        assert!(card(&remote_key).unwrap().left() > server.right());
        assert!(card(&runner_key(unregistered)).is_none());
        let route = ctx.data_mut(|d| d.get_temp::<Vec<Pos2>>(
            egui::Id::new(("test-infrastructure-edge-route", "server", &local_key)),
        )).unwrap();
        assert_eq!(route[0].x, server.right());
        assert_eq!(route.len(), 4);
        assert!(route[1].x > route[0].x);
        assert_eq!(route[1].y, route[0].y);
        assert_eq!(route[1].x, route[2].x);
        assert_eq!(route[2].y, local_card.center().y);
        assert_eq!(route.last(), Some(&local_card.right_center()));
        assert!(ctx.data_mut(|d| d.get_temp::<Rect>(
            egui::Id::new(("test-local-runner-remove", local)),
        )).is_none(), "Placement must not grant management on another URL");
    }

    #[test]
    fn lower_branches_never_cross_the_earlier_branches() {
        let card = |x, row| Rect::from_center_size(
            Pos2::new(x, 136.0 + row as f32 * ROW_HEIGHT), Vec2::new(200.0, NODE_HEIGHT),
        );
        for row in 1..5 {
            let a = edge_route(card(0.0, 0), card(240.0, row), true, row, 6);
            let b = edge_route(card(0.0, 0), card(240.0, row + 1), true, row + 1, 6);
            assert!(b[0].y > a[0].y && b[1].x < a[1].x && b[3].y > a[3].y);
            let a = edge_route(card(0.0, row), card(240.0, 0), false, row, 6);
            let b = edge_route(card(0.0, row + 1), card(240.0, 0), false, row + 1, 6);
            assert!(b[0].y > a[0].y && b[1].x > a[1].x && b[3].y > a[3].y);
        }
        let col = MIN_NODE_WIDTH + LOCAL_RETURN_COLUMN_GAP;
        let server = card(col, 0);
        let nearest_remote = edge_route(server, card(2.0 * col, 5), true, 5, 6);
        for row in 0..5 {
            let a = local_runner_route(server, card(0.0, row + 2), row, 6);
            let b = local_runner_route(server, card(0.0, row + 3), row + 1, 6);
            assert!(b[0].y < a[0].y && b[1].x > a[1].x && b[2].y > a[2].y);
            assert!(a[1].x - server.right() >= 24.0);
            assert!(b[1].x < nearest_remote[1].x);
            assert_eq!(a[2].y, a[3].y);
            assert_eq!(b[2].y, b[3].y);
            assert!(b[3].y > a[3].y);
        }
    }

    #[test]
    fn desktop_clients_show_their_own_operating_system() {
        let mut app = live_fixture();
        for os in ["Linux", "Windows", "macOS"] {
            app.clients[0].operating_system = Some(os.into());
            let graph = infrastructure(&app, now_ms());
            assert_eq!(graph.columns[0].1[0].title, format!("Desktop ({os})"));
            assert_eq!(graph.columns[0].1[0].icon, egui_phosphor::regular::DESKTOP);
        }
        app.clients[0].operating_system = None;
        assert_eq!(infrastructure(&app, now_ms()).columns[0].1[0].title, "Desktop");
        app.clients.clear();
        assert!(infrastructure(&app, now_ms()).columns[0].1[0].title
            .ends_with(&format!("({})", factory_protocol::client_operating_system())));
    }

    #[test]
    fn runner_and_desktop_show_ips_without_desktop_id_and_leave_name_clearance() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.runners[0].ip = Some("2001:db8::42".parse().unwrap());
        let runner = runner_key(s.runners[0].id);
        let graph = infrastructure(&app, now_ms());
        assert_eq!(graph.columns[0].1[0].title, "Desktop");
        assert_eq!(graph.columns[0].1[0].address.as_deref(), Some("192.0.2.10 · Ping unbekannt"));
        assert!(graph.columns[0].1[0].detail.contains("client-test"));
        let worker = workers(&app, None, false, now_ms());
        assert_eq!(worker.columns[0].1[0].address.as_deref(), Some("2001:db8::42 · Ping unbekannt"));
        let ctx = app.backend.context().clone();
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx));
        }
        for id in [&runner, "client:client-test"] {
            let title: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-infrastructure-title", id)))).unwrap();
            let ip: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-infrastructure-ip", id)))).unwrap();
            assert!(ip.top() - title.bottom() >= 10.0);
        }
        let server: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", "server")))).unwrap();
        let target: Pos2 = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-infrastructure-edge-target", "server", &runner)))).unwrap();
        assert_eq!(target, server.right_center());
    }

    #[test]
    fn versions_and_compatibility_are_visible_without_confusing_them_with_connectivity() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_version = "0.1.5".into();
        snapshot.server_capabilities = vec![TARGET_GIT_CAPABILITY.into()];
        snapshot.runners[0].version = "0.1.5".into();
        snapshot.runners[0].capabilities = vec!["target-git-v1".into()];
        snapshot.runners[0].opencode = OpenCodeStatus::Ready { version:"2.4.1".into() };
        snapshot.commands[0].kind = CommandKind::TargetGit;
        snapshot.commands[0].state = CommandState::Pending;
        snapshot.commands[0].agent_spec = None;
        snapshot.commands[0].agent_progress = None;
        snapshot.tickets[0].key = "YOLO-8".into();
        let runner = runner_key(snapshot.runners[0].id);
        let worker = workers(&app,None,false,now_ms());
        let node = &worker.columns[0].1[0];
        assert_eq!(node.status,"Online");
        assert_eq!(node.color,GREEN);
        assert!(node.version.contains("0.1.5") && node.version.contains("2.4.1"));
        let compatibility = node.compatibility.as_ref().unwrap();
        assert_eq!(compatibility.state,CompatibilityState::Blocked);
        assert!(compatibility.detail.contains("YOLO-8") && compatibility.detail.contains(TARGET_GIT_CAPABILITY));
        let ctx = app.backend.context().clone();
        for size in [Vec2::new(820.0,560.0),Vec2::new(1360.0,900.0)] {
            for _ in 0..3 {
                let _ = ctx.run(egui::RawInput {
                    screen_rect:Some(Rect::from_min_size(Pos2::ZERO,size)),..Default::default()
                },|ctx|app.draw_shell(ctx));
            }
            for id in ["client:client-test","server",runner.as_str()] {
                let card:Rect = ctx.data_mut(|d|d.get_temp(egui::Id::new(("test-overview-node","all",id)))).unwrap();
                let version:Rect = ctx.data_mut(|d|d.get_temp(egui::Id::new(("test-infrastructure-version",id)))).unwrap();
                let status:Rect = ctx.data_mut(|d|d.get_temp(egui::Id::new(("test-infrastructure-compatibility",id)))).unwrap();
                assert!(card.contains_rect(version) && card.contains_rect(status));
                assert!(version.bottom()<status.top(),"Version and compatibility rows must not overlap");
                assert_eq!(status.center().y - card.top(), if id == runner { 147.0 } else { 123.0 },
                    "Only runner cards reserve a role row; client/server layout stays unchanged");
            }
            assert!(ctx.data_mut(|d|d.get_temp::<Rect>(egui::Id::new((
                "test-infrastructure-compatibility-edge","server",&runner)))).is_some());
        }
        assert!(app.settings.pending.is_empty());
        assert!(!app.local_runners_busy);
    }

    #[test]
    fn cached_versions_remain_visible_but_compatibility_turns_unknown_offline() {
        let mut app = live_fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_version = "0.1.5".into();
        snapshot.runners[0].version = "0.1.4".into();
        app.online = false;
        let infra = infrastructure(&app,now_ms());
        assert!(infra.columns[1].1[0].version.contains("0.1.5"));
        assert_eq!(infra.columns[1].1[0].compatibility.as_ref().unwrap().state,CompatibilityState::Unknown);
        let worker = workers(&app,None,false,now_ms());
        assert!(worker.columns[0].1[0].version.contains("0.1.4"));
        assert_eq!(worker.columns[0].1[0].compatibility.as_ref().unwrap().state,CompatibilityState::Unknown);
    }

    #[test]
    fn opencode_status_distinguishes_missing_configuration_from_unavailable_service() {
        let mut app = live_fixture();
        app.instances.clear();
        for (status, expected) in [
            (OpenCodeStatus::NotConfigured, "OpenCode: nicht eingerichtet"),
            (OpenCodeStatus::Unavailable, "OpenCode: nicht erreichbar"),
            (OpenCodeStatus::Unsupported { version: "old".into() }, "OpenCode: Version nicht unterstützt"),
            (OpenCodeStatus::Ready { version: "test".into() }, "OpenCode: bereit"),
        ] {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].opencode = status;
            assert_eq!(workers(&app, None, false, now_ms()).columns[0].1[0].service.as_deref(), Some(expected));
        }
        app.online = false;
        assert_eq!(workers(&app, None, false, now_ms()).columns[0].1[0].service.as_deref(), Some("OpenCode: Stand veraltet"));
    }

    #[test]
    fn owned_runner_has_circular_corner_remove_action_that_only_opens_confirmation() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        let id = app.snapshot.as_ref().unwrap().runners[0].id;
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = render(&mut app, vec![]);
        let _ = render(&mut app, vec![]);
        let remove_id = egui::Id::new(("test-local-runner-remove", id));
        assert!(ctx.data_mut(|d| d.get_temp::<Rect>(remove_id)).is_none(), "Foreign runners have no remove action");
        app.local_runners.push(crate::local_runners::fixture(id, &app.server));
        let cached = app.snapshot.clone().unwrap();
        let _ = render(&mut app, vec![]);
        let card: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", runner_key(id))))).unwrap();
        let remove: Rect = ctx.data_mut(|d| d.get_temp(remove_id)).unwrap();
        assert_eq!(remove.center(), card.right_top());
        assert_eq!(remove.width(), remove.height());
        assert!(remove.right() > card.right() && remove.top() < card.top());
        let pos = remove.center();
        let _ = render(&mut app, vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]);
        assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::RemoveLocalRunner { id: selected, .. }) if selected == id));
        assert!(!app.local_runners_busy);
        assert!(Arc::ptr_eq(&cached, app.snapshot.as_ref().unwrap()));
        assert!(app.settings.pending.is_empty());
    }

    #[test]
    fn owned_runner_restart_icon_opens_a_distinct_confirmation_without_process_actions() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        let id = app.snapshot.as_ref().unwrap().runners[0].id;
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = render(&mut app, vec![]);
        let key = egui::Id::new(("test-local-runner-restart", id));
        assert!(ctx.data_mut(|d| d.get_temp::<Rect>(key)).is_none());
        app.local_runners.push(crate::local_runners::fixture(id, &app.server));
        let _ = render(&mut app, vec![]);
        let restart: Rect = ctx.data_mut(|d| d.get_temp(key)).unwrap();
        let remove: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-local-runner-remove", id)))).unwrap();
        assert!(!restart.intersects(remove), "Restart and removal must have separate hit targets");
        Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.clear();
        let _ = render(&mut app, crate::tests::click_events(restart.center()));
        assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::RestartLocalRunner { id: selected, .. }) if selected == id));
        assert!(!app.local_runners_busy);
        assert!(app.settings.pending.is_empty());
        app.dialog = None;
        let card: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", runner_key(id))))).unwrap();
        let _ = render(&mut app, crate::tests::click_events(card.center()));
        assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::RunnerDetails(_))), "The card itself still opens Runner details");
    }

    #[test]
    fn restart_replaces_only_the_target_card_until_the_local_runner_report() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        let id = app.snapshot.as_ref().unwrap().runners[0].id;
        let mut target = crate::local_runners::fixture(id, &app.server);
        let mut other = crate::local_runners::fixture(RunnerId::new(), &app.server);
        other.name = "Anderer Runner".into();
        app.local_runners = vec![target.clone(), other.clone()];

        let ctx = app.backend.context().clone();
        let mut time = 0.5;
        let mut draw = |app: &mut App| {
            time += 0.03;
            let frame = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
                time: Some(time),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            let card: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", runner_key(id))))).unwrap();
            let mut labels = Vec::new();
            let mut spinner = None;
            for shape in frame.shapes {
                match &shape.shape {
                    egui::Shape::Text(text) => labels.push(text.galley.job.text.clone()),
                    egui::Shape::Path(path) if card.contains_rect(shape.shape.visual_bounding_rect()) => {
                        spinner = Some(path.points.clone());
                    }
                    _ => {}
                }
            }
            (card, labels, spinner)
        };

        let _ = draw(&mut app);
        let (idle_card, labels, spinner) = draw(&mut app);
        assert!(labels.iter().any(|label| label == "Test-Runner"));
        assert!(spinner.is_none());
        let assert_same_card = |card: Rect| {
            assert!((card.center() - idle_card.center()).length() < 1.0);
            // The scroll area's animated gutter can change the available width
            // between frames even though the restart uses the same card layout.
            assert!((card.width() - idle_card.width()).abs() < 1.0);
            assert_eq!(card.height(), idle_card.height());
        };

        let snapshot = app.snapshot.clone();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = ConnectionState::Unreachable;
        app.restore_local_runners_at = Some(std::time::Instant::now());
        assert_eq!(runner_loading(&app, now_ms()).len(), 2);
        app.restore_local_runners_at = None;
        app.local_runners_busy = true;
        app.restoring_local_runners = true;
        assert!(!start_action_loading(&app));
        let (card, labels, spinner) = draw(&mut app);
        assert_same_card(card);
        assert!(labels.iter().any(|label| label == "Runner wird gestartet …"));
        assert!(!labels.iter().any(|label| label == "Neustart läuft …"));
        assert!(labels.iter().any(|label| label == &other.name));
        assert_ne!(draw(&mut app).2.unwrap(), spinner.unwrap(), "Startup spinner should animate in the card");
        app.snapshot = snapshot;
        assert!(runner_loading(&app, now_ms()).iter().all(|(key, _)| key != &runner_key(id)),
            "A healthy runner must stop showing startup progress");
        app.backend.emit_for_test(crate::backend::Event::LocalRunners(crate::local_runners::Report {
            runners: None,
            outcome: crate::local_runners::Outcome::Failed { diagnostic: "start failed".into(), message: None },
        }));
        app.receive();
        assert!(!app.restoring_local_runners);
        assert!(runner_loading(&app, now_ms()).is_empty());
        assert!(draw(&mut app).2.is_none());

        for result in [Ok(None), Err("restart timed out".into())] {
            app.local_runners_busy = true;
            app.restarting_runner = Some(id);
            assert!(!start_action_loading(&app));
            let (card, labels, spinner) = draw(&mut app);
            assert_same_card(card);
            assert!(labels.iter().any(|label| label == "Neustart läuft …"));
            assert!(labels.iter().any(|label| label == &other.name));
            assert!(labels.iter().any(|label| label == "Test-Runner"));
            assert_ne!(draw(&mut app).2.unwrap(), spinner.unwrap(), "The spinner should animate");

            // An unsuccessful attempt can still have a durable restart intent.
            target.restarting = result.is_err().then(RequestId::new);
            app.backend.emit_for_test(crate::backend::Event::LocalRunners(crate::local_runners::Report {
                runners: Some(vec![target.clone(), other.clone()]),
                outcome: match result {
                    Ok(message) => crate::local_runners::Outcome::Finished(message),
                    Err(diagnostic) => crate::local_runners::Outcome::Failed { diagnostic, message: None },
                },
            }));
            app.receive();
            let (card, labels, spinner) = draw(&mut app);
            assert_same_card(card);
            assert!(labels.iter().any(|label| label == "Test-Runner"));
            assert!(!labels.iter().any(|label| label == "Neustart läuft …"));
            assert!(spinner.is_none());
        }
    }

    #[test]
    fn restart_confirmation_is_independent_of_work_server_connection_role_and_capabilities() {
        let mut app = live_fixture();
        let id = app.snapshot.as_ref().unwrap().runners[0].id;
        app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands[0].state = CommandState::Pending;
        snapshot.commands[0].agent_progress = None;
        snapshot.streams[0].status = StreamState::Queued;
        let mut dialog = crate::dialogs::Dialog::RestartLocalRunner { id, name: "Local".into() };
        let ctx = app.backend.context().clone();
        for (online, admin, runner_connection, running, enabled) in [
            (true, true, ConnectionState::Online, false, true),
            (true, true, ConnectionState::Online, true, true),
            (true, true, ConnectionState::Unreachable, true, true),
            (false, true, ConnectionState::Unreachable, true, true),
            (true, false, ConnectionState::Unreachable, true, true),
        ] {
            app.online = online;
            app.access.as_mut().unwrap().role = if admin { DeviceRole::Admin } else { DeviceRole::Operator };
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.runners[0].connection = runner_connection;
            snapshot.commands[0].state =
                if running { CommandState::Accepted } else { CommandState::Pending };
            for _ in 0..3 {
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(820.0, 560.0))),
                    ..Default::default()
                }, |ctx| { assert!(!dialog.show(ctx, &mut app)); });
            }
            assert_eq!(ctx.data_mut(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))), Some(enabled));
        }
        app.access.as_mut().unwrap().role = DeviceRole::Admin;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners.clear();
        let _ = ctx.run(egui::RawInput::default(), |ctx| { assert!(!dialog.show(ctx, &mut app)); });
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))), Some(true));
        Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.clear();
        let _ = ctx.run(egui::RawInput::default(), |ctx| { assert!(!dialog.show(ctx, &mut app)); });
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))), Some(true));
        for state in [StreamState::WaitingInput, StreamState::Paused, StreamState::Pausing, StreamState::Blocked] {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).streams[0].status = state;
            let _ = ctx.run(egui::RawInput::default(), |ctx| { assert!(!dialog.show(ctx, &mut app)); });
            assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new("test-runner-restart-confirm-enabled"))), Some(true));
        }
        assert!(app.settings.pending.is_empty());
        assert!(!app.local_runners_busy);
    }

    #[test]
    fn restart_confirmation_stays_compact_and_keeps_footer_visible_with_long_content() {
        let mut app = live_fixture();
        let id = app.snapshot.as_ref().unwrap().runners[0].id;
        app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.commands[0].state = CommandState::Pending;
        snapshot.streams[0].status = StreamState::Queued;
        let ctx = app.backend.context().clone();
        let modal = egui::Id::new(("factory-runner-restart", id));
        let render = |dialog: &mut crate::dialogs::Dialog, app: &mut App, size| {
            for _ in 0..4 {
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                }, |ctx| { assert!(!dialog.show(ctx, app)); });
            }
            let rect = ctx.memory(|m| m.area_rect(modal)).unwrap();
            let button: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-runner-restart-confirm"))).unwrap();
            assert!(rect.contains_rect(button));
            assert!(rect.bottom() - button.bottom() < 40.0, "Footer should sit above the dialog padding: {rect:?} {button:?}");
            rect
        };
        let mut dialog = crate::dialogs::Dialog::RestartLocalRunner { id, name: "Lokaler Runner 5".into() };
        let compact = render(&mut dialog, &mut app, Vec2::new(1100.0, 1200.0));
        assert!(compact.width() <= 540.0 && compact.height() < 320.0, "{compact:?}");
        let mut long = crate::dialogs::Dialog::RestartLocalRunner { id, name: "Langer Runner-Name ".repeat(100) };
        let screen = Vec2::new(520.0, 400.0);
        let constrained = render(&mut long, &mut app, screen);
        assert!(constrained.height() > compact.height());
        assert!(constrained.top() >= 16.0 && constrained.bottom() <= screen.y - 16.0, "{constrained:?}");
        let (viewport, content): (Rect, Vec2) = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-runner-restart-body"))).unwrap();
        assert!(content.y > viewport.height(), "Only the long body should scroll");
        let compact_again = render(&mut dialog, &mut app, Vec2::new(1100.0, 1200.0));
        assert!((compact_again.height() - compact.height()).abs() < 1.0);
    }

    #[test]
    fn topology_links_exact_runner_and_instance_and_marks_waiting_work() {
        let app = live_fixture();
        let s = app.snapshot.as_ref().unwrap();
        let graph = workers(&app, None, false, now_ms());
        assert_eq!(graph.columns[0].1.len(), 1);
        assert_eq!(graph.columns[1].1.len(), 1);
        assert_eq!(graph.edges[0].0, runner_key(s.runners[0].id));
        assert_eq!(
            graph.edges[0].1,
            instance_key(s.runners[0].id, "instance-one")
        );
        assert_eq!(graph.columns[0].1[0].activity, "1 wartet auf Antwort");
        assert_eq!(graph.columns[0].1[0].color, GREEN, "Connectivity stays green; work and compatibility have separate indicators");
        assert!(graph.columns[1].1[0].detail.contains("Projekt 界"));
        assert!(graph.columns[1].1[0].detail.contains("Test-Runner"));
    }

    #[test]
    fn topology_does_not_count_answer_delivery_or_a_previous_turn() {
        let mut app = live_fixture();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        for question in &mut s.questions { question.state = factory_core::QuestionState::AnswerQueued; }
        let count = Activity::from_commands(s, s.commands.iter());
        assert_eq!((count.running, count.waiting), (0, 0));

        // A late question and an accepted state from the old turn do not make
        // it current again. Only the replacement is counted.
        s.questions[0].state = factory_core::QuestionState::Pending;
        let mut newer = s.commands[0].clone();
        let root = newer.id;
        newer.id = CommandId::new();
        newer.created_unix_ms += 1;
        newer.agent_spec.as_mut().unwrap().continuation = Some(factory_core::SessionContinuation {
            root_command_id: root, previous_command_id: root,
        });
        newer.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        s.commands.push(newer);
        let count = Activity::from_commands(s, s.commands.iter());
        assert_eq!((count.running, count.waiting), (1, 0));
    }

    #[test]
    fn topology_uses_global_server_counts_instead_of_counting_the_current_page() {
        let mut app = live_fixture();
        let s = app.snapshot.as_ref().unwrap();
        app.header_presence = Some(crate::connection_info::HeaderPresence {
            runners: s.runners.clone(), projects: None, work: None,
            activity: Some([(s.runners[0].id, factory_protocol::RunnerActivity {
                running: 2, waiting: 0, queued: 0,
            })].into()),
        });
        assert_eq!(infrastructure(&app, now_ms()).columns[1].1[0].activity, crate::tr!("{} aktiv", 2));
        assert_eq!(workers(&app, None, false, now_ms()).columns[0].1[0].activity, crate::tr!("{} aktiv", 2));
    }

    #[test]
    fn shared_instances_are_scoped_per_project_without_hiding_unassigned_services() {
        let mut app = live_fixture();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let first = s.projects[0].id;
        let mut other = s.projects[0].clone();
        other.id = ProjectId::new();
        other.name = "Anderes Projekt".into();
        let second = other.id;
        s.projects.push(other);
        let mut stream = s.streams[0].clone();
        stream.id = StreamId::new();
        stream.project_id = second;
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        command.stream_id = stream.id;
        command.state = CommandState::Pending;
        command.agent_progress = None;
        let mut ticket = s.tickets[0].clone();
        ticket.id = TicketId::new();
        ticket.project_id = second;
        ticket.execution_command = Some(command.id);
        stream.ticket_ids = vec![ticket.id];
        s.tickets.push(ticket);
        app.instances[0].commands.push(command.id);
        s.streams.push(stream);
        s.commands.push(command);
        app.instances.push(OpenCodeInstance {
            id: "idle-service".into(),
            runner_id: s.runners[0].id,
            commands: vec![],
            observed_unix_ms: now_ms(),
        });
        let one = workers(&app, Some(first), false, now_ms());
        let two = workers(&app, Some(second), false, now_ms());
        assert!(one.columns[1].1[0]
            .activity
            .contains("1 wartet auf Antwort"));
        assert!(two.columns[1].1[0]
            .activity
            .contains("1 eingereiht"));
        assert_eq!(one.columns[1].1.len(), 1);
        assert_eq!(two.columns[1].1.len(), 1);
        let unassigned = workers(&app, None, true, now_ms());
        assert_eq!(unassigned.columns[1].1.len(), 1);
        assert!(unassigned.columns[1].1[0].id.ends_with("idle-service"));
        assert!(!two.columns[1].1[0].detail.contains("Projekt 界"));
    }

    #[test]
    fn runner_status_follows_factory_while_presence_ages_locally() {
        let mut app = live_fixture();
        let observed = app.instances[0].observed_unix_ms;
        let later = observed + 61_000;
        let graph = workers(&app, None, false, later);
        // Runner liveness is server-authoritative; a cached timestamp must not
        // manufacture an outage when the desktop clock advances.
        assert_eq!(graph.columns[0].1[0].status, "Online");
        assert_eq!(graph.columns[0].1[0].color, GREEN);
        assert_eq!(graph.columns[1].1[0].color, MUTED);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = ConnectionState::Unreachable;
        assert_eq!(workers(&app, None, false, later).columns[0].1[0].color, MUTED);
        let infra = infrastructure(&app, later);
        assert_eq!(infra.columns[0].1[0].status, crate::tr!("Kontakt veraltet"));
        assert_eq!(infra.columns[0].1[0].color, MUTED);

        app.online = false;
        let graph = workers(&app, None, false, observed);
        assert_eq!(graph.columns[0].1[0].status, crate::tr!("Stand veraltet"));
        assert_eq!(graph.columns[0].1[0].color, MUTED);
        assert_eq!(graph.columns[1].1[0].color, MUTED);

        app.online = true;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = ConnectionState::Unreachable;
        let graph = workers(&app, None, false, observed);
        assert_eq!(graph.columns[0].1[0].status, crate::tr!("Nicht erreichbar"));
        assert_eq!(graph.columns[0].1[0].color, MUTED);
        assert_eq!(graph.columns[1].1[0].color, MUTED);

        app.instances.clear();
        let graph = workers(&app, None, false, observed);
        assert_eq!(graph.columns[1].1[0].status, "Keine Instanzmeldung");
    }

    #[test]
    fn runner_and_instance_details_end_with_reported_activity_in_both_languages() {
        use crate::i18n::{set_language, Language};

        let mut app = live_fixture();
        let observed = app.instances[0].observed_unix_ms;
        for language in [Language::German, Language::English] {
            set_language(language);
            let s = app.snapshot.as_ref().unwrap();
            let commands = [&s.commands[0]];
            let activity = Activity::from_commands(s, commands.iter().copied());
            let expected_end = format!("\n{}{}", activity.text(), activity_details(s, &commands));
            let graph = workers(&app, None, false, observed);
            assert!(graph.columns[0].1[0].detail.ends_with(&expected_end));
            assert!(graph.columns[1].1[0].detail.ends_with(&expected_end));
        }

        app.instances.clear();
        for (language, status) in [
            (Language::German, "Keine Instanzmeldung"),
            (Language::English, "No instance report"),
        ] {
            set_language(language);
            let graph = workers(&app, None, false, observed);
            let node = &graph.columns[1].1[0];
            let runner = &app.snapshot.as_ref().unwrap().runners[0];
            assert_eq!(node.status, status);
            assert_eq!(node.detail, format!("Runner: {}", runner.name));
        }
    }

    #[test]
    fn multiple_projects_and_servers_share_one_runner_tile() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        let mut second = app.instances[0].clone();
        second.id = "instance-two".into();
        app.instances.push(second);
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let runner = s.runners[0].id;
        let mut project = s.projects[0].clone();
        project.id = ProjectId::new();
        project.name = "Zweites Projekt".into();
        s.projects.push(project.clone());
        let mut stream = s.streams[0].clone();
        stream.id = StreamId::new();
        stream.project_id = project.id;
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        command.stream_id = stream.id;
        s.streams.push(stream);
        s.commands.push(command.clone());
        app.instances.push(OpenCodeInstance {
            id: "other-project".into(),
            runner_id: runner,
            commands: vec![command.id],
            observed_unix_ms: now_ms(),
        });
        let worker = workers(&app, None, false, now_ms());
        assert_eq!(worker.columns[0].1[0].service.as_deref(), Some("OpenCode: 3 Server bestätigt"));
        let ctx = app.backend.context().clone();
        for _ in 0..4 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1800.0, 900.0))),
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            );
        }
        for name in ["instance-one", "instance-two", "other-project"] {
            assert!(ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
                "test-overview-node", "all", instance_key(runner, name),
            )))).is_none(), "No separate service tile: {name}");
        }
        assert!(ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
            "test-overview-node", "all", runner_key(runner),
        )))).is_some());
        // A server shared across projects is counted only once.
        app.instances[0].commands.push(command.id);
        let worker = workers(&app, None, false, now_ms());
        assert_eq!(worker.columns[0].1[0].service.as_deref(), Some("OpenCode: 3 Server bestätigt"));
    }

    #[test]
    fn overview_has_bottom_runner_action_no_legend_and_hover_details() {
        let mut app = live_fixture();
        app.settings.page = crate::model::Page::Infrastructure;
        let ctx = app.backend.context().clone();
        let mut time = 0.0;
        for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
            for _ in 0..4 {
                time += 1.0;
                let _ = ctx.run(
                    egui::RawInput {
                        time: Some(time),
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| app.draw_shell(ctx),
                );
            }
            let group = "all";
            let node = ctx
                .data_mut(|d| {
                    d.get_temp::<Rect>(egui::Id::new((
                        "test-overview-node",
                        group,
                        "client:client-test",
                    )))
                })
                .unwrap();
            assert!(node.width() >= 200.0);
            let mut output = None;
            for frame in 0..6 {
                time += 1.0;
                output = Some(ctx.run(
                    egui::RawInput {
                        time: Some(time),
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        events: if frame == 0 {
                            vec![egui::Event::PointerMoved(node.center())]
                        } else {
                            vec![]
                        },
                        ..Default::default()
                    },
                    |ctx| app.draw_shell(ctx),
                ));
            }
            fn has_detail(shape: &egui::epaint::Shape) -> bool {
                match shape {
                    egui::epaint::Shape::Text(t) => t
                        .galley
                        .job
                        .text
                        .contains("Letzter authentifizierter Kontakt"),
                    egui::epaint::Shape::Vec(s) => s.iter().any(has_detail),
                    _ => false,
                }
            }
            let output = output.unwrap();
            assert!(
                output.shapes.iter().any(|s| has_detail(&s.shape)),
                "size={size:?} node={node:?}"
            );
            let text = output
                .shapes
                .iter()
                .filter_map(|s| {
                    if let egui::epaint::Shape::Text(t) = &s.shape {
                        Some(t.galley.job.text.as_str())
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            let factory = text.iter().position(|t| *t == "FACTORY").unwrap();
            assert_eq!(text[factory + 1], crate::model::Page::Infrastructure.icon());
            assert_eq!(text[factory + 2], "Infrastructure");
            assert!(!text.contains(&"Nach Projekt gruppieren"));
            assert!(!text.iter().any(|t| t.contains("Clients → Server")));
            let action = ctx
                .data_mut(|d| d.get_temp::<Rect>(egui::Id::new("test-local-runner-add")))
                .unwrap();
            assert!(action.top() > node.bottom());
            assert!(action.bottom() > size.y - 150.0, "{size:?} {action:?}");
            assert!(!text.contains(&"Bereit / Kontakt"));
            assert!(!text.contains(&"Unbekannt / veraltet"));
            assert!(app.settings.pending.is_empty());
            assert!(app.in_flight.is_empty());
        }
    }
}
