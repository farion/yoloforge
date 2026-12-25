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
#[path = "../tests/unit/infrastructure/tests.rs"]
mod tests;
