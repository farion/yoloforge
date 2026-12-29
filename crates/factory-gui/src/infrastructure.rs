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

pub(crate) fn runner_issue_lines(issues: &[RunnerIssue]) -> impl Iterator<Item = String> + '_ {
    issues.iter().any(is_opencode_read_transport_issue).then(opencode_read_notice)
        .into_iter().map(str::to_owned)
        .chain(issues.iter().any(is_result_delivery_issue).then(|| format!("{}: {}",
            crate::tr!("Ergebnisübertragung ausstehend"), result_delivery_notice())))
        .chain(issues.iter().filter(|issue| !is_opencode_read_transport_issue(issue) && !is_result_delivery_issue(issue))
            .map(|issue| format!("{}: {}", issue.operation, issue.message)))
}

pub(crate) fn runner_diagnostic_lines(runner:&factory_protocol::RunnerView)->impl Iterator<Item=String>+'_ {
    runner.resources.as_ref().and_then(|usage|usage.workspace_error.clone()).into_iter()
        .chain(runner_issue_lines(&runner.issues))
}

fn runner_problems(runner:&factory_protocol::RunnerView)->Vec<(String,Color32)> {
    let mut problems=Vec::new();
    if let Some(error)=runner.resources.as_ref().and_then(|usage|usage.workspace_error.as_ref()) {
        problems.push((error.clone(),RED));
    }
    for issue in &runner.issues {
        problems.push((format!("{}: {}",issue.operation,issue.message),
            if issue.automatically_retried() {AMBER} else {RED}));
    }
    let runtime=match runner.opencode {
        OpenCodeStatus::Ready {..}=>None,
        OpenCodeStatus::Unavailable=>Some(crate::tr!("OpenCode: nicht erreichbar")),
        OpenCodeStatus::Unsupported {..}=>Some(crate::tr!("OpenCode: Version nicht unterstützt")),
        OpenCodeStatus::NotConfigured=>Some(crate::tr!("OpenCode: nicht eingerichtet")),
    };
    if let Some(runtime)=runtime {problems.push((runtime.into(),AMBER));}
    problems
}

#[derive(Clone, Debug)]
struct Node {
    problems:Vec<(String,Color32)>,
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
    pub(crate) lines: [String; 2],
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
            lines: [crate::tr!("CPU / RAM: nicht verfügbar").into(), String::new()],
            detail: crate::tr!("Noch keine Ressourcenmessung verfügbar. Factory und Runner benötigen eine Version mit Ressourcenmessung.").into(),
            color: MUTED,
        };
    };
    if !online {
        return ResourceDisplay {
            lines: [crate::tr!("CPU / RAM: Stand veraltet").into(), String::new()],
            detail: crate::tr!("Letzte Ressourcenmessung: {}", timestamp(usage.captured_unix_ms)),
            color: MUTED,
        };
    }
    let cpu = |value: Option<f32>| value.map_or_else(|| "—".into(), |value| format!("{value:.0} %"));
    ResourceDisplay {
        lines: [
            format!("CPU {} · RAM {:.0} MiB", cpu(usage.process_cpu_percent),usage.process_memory_bytes as f64 / (1024.0 * 1024.0)),
            format!("Host: CPU {} · RAM {} / {}",cpu(usage.host_cpu_percent),
                memory_text(usage.host_memory_used_bytes),memory_text(usage.host_memory_total_bytes)),
        ],
        detail: crate::tr!("RAM: Summe des residenten Speichers (RSS) des Dienstprozesses inklusive Kindprozessen (z. B. OpenCode), in MiB. Gemeinsam genutzte Seiten können in der Summe mehrfach enthalten sein. Dienst-CPU: 100 % entspricht einem CPU-Kern; Host-CPU: 100 % entspricht allen Kernen. Host-RAM ist der Arbeitsspeicher des gesamten Betriebssystems, kein Containerlimit. Messung alle 60 Sekunden.\nLetzte Messung: {}",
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
        Node {problems:vec![],role:None,resources:None,version:version_text(client.version.as_deref(),client.protocol_version),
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
        vec![Node {problems:vec![],role:None,resources:None,version:version_text(Some(env!("CARGO_PKG_VERSION")),Some(factory_protocol::PROTOCOL_VERSION)),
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
    let server=Node {problems:vec![],role:None,version:version_text(app.snapshot.as_ref().map(|s|s.server_version.as_str()),app.snapshot.as_ref().map(|s|s.protocol_version)),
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
        let healthy = app.online && runner_is_online(r, now);
        let diagnostics=runner_diagnostic_lines(r).collect::<Vec<_>>().join("\n");
        let a = if let Some(observed) = Activity::observed(app).filter(|_| project.is_none() && !unassigned) {
            let mut activity = Activity::default();
            if let Some(count) = observed.get(&r.id) { activity.record_count(count); }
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
        let count = instances.iter().filter(|i| i.runner_id == r.id && healthy
            && now.saturating_sub(i.observed_unix_ms) < RUNNER_LEASE_MS)
            .map(|i| &i.id).collect::<std::collections::BTreeSet<_>>().len();
        let service = if !healthy { crate::tr!("OpenCode: Stand veraltet").into() }
             else if matches!(r.opencode,OpenCodeStatus::Ready {..}) && count>1 {
                 crate::tr!("OpenCode: {count} Server bestätigt",count=count)
             }
             else {
                match r.opencode {
                    OpenCodeStatus::NotConfigured => crate::tr!("OpenCode: nicht eingerichtet"),
                    OpenCodeStatus::Unavailable => crate::tr!("OpenCode: nicht erreichbar"),
                    OpenCodeStatus::Unsupported { .. } => crate::tr!("OpenCode: Version nicht unterstützt"),
                    OpenCodeStatus::Ready { .. } => crate::tr!("OpenCode: bereit"),
                }.into()
            };
        let version = version_text(Some(&r.version),None);
        let version = opencode_version(&r.opencode).map_or(version.clone(), |runtime|
             crate::tr!("{version} · OpenCode {runtime}", version = version, runtime = runtime));
        let mut detail=crate::tr!("Runner: {}\nOrt: {:?}\nVersion: {}\nLetzter Kontakt: {}\nOpenCode-Fähigkeit: {:?}\n{}{}", r.id,r.location,r.version,timestamp(r.last_seen_unix_ms),r.opencode,a.text(),activity_details(s,&commands));
        if !diagnostics.is_empty() {detail.push('\n');detail.push_str(&diagnostics);}
        runners.push(Node {problems:runner_problems(r),role:Some(crate::design::runner_role_label(r.no_intents()).into()),
            version,compatibility:Some(compatibility::runner(s,r,healthy)),
            resources:Some(resource_display(r.resources.as_ref(), healthy)),
            service:Some(service),address:Some(address_with_ping(r.ip,r.ping_ms.filter(|_| healthy))),id:runner_key(r.id),icon:crate::design::runner_icon(r.no_intents()),title:r.name.clone(),status:status.into(),activity:a.text(),
            sync:Some(runner_sync(r.project_sync, healthy)),
             detail,color});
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
             nodes.push(Node {problems:vec![],role:None,resources:None,version:version_text(opencode_version(&r.opencode),None),compatibility:None,sync:None,
                service:None,address:None,id:key.clone(),icon:icons::TERMINAL_WINDOW,title:format!("OpenCode · {}",crate::design::elide(&instance.id,6)),status:if fresh {crate::tr!("Präsenz bestätigt")} else {crate::tr!("Präsenz veraltet")}.into(),activity:a.text(),
                detail:crate::tr!("Instanz: {}\nRunner: {}\nBeobachtet: {}\n{}{}", instance.id,r.name,timestamp(instance.observed_unix_ms),a.text(),activity_details(s,&commands)),color});
            edges.push((runner_key(r.id), key, color));
        }
        if !has_instances {
            let key = format!("unknown:{}", r.id);
            nodes.push(Node {problems:vec![],role:None,resources:None,version:version_text(opencode_version(&r.opencode),None),compatibility:None,sync:None,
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
            problems:vec![],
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
                        problems:vec![],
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
            for mut runner in runners {
                let local_error=managed.iter().find(|r|runner_key(r.id)==runner.id)
                    .and_then(|local|startup_error(app,local));
                let remote_error=app.snapshot.iter().flat_map(|s|&s.runners)
                    .find(|r|runner_key(r.id)==runner.id).and_then(|r|r.startup_error.clone());
                if let Some(error)=local_error.or(remote_error) {
                        runner.color=RED;
                        runner.status=crate::tr!("Start fehlgeschlagen").into();
                        runner.problems.insert(0,(format!("Runner-Start: {error}"),RED));
                        runner.compatibility=None;
                }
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

fn startup_error(app:&App,runner:&crate::local_runners::LocalRunner)->Option<String> {
    let remote=app.snapshot.iter().flat_map(|s|&s.runners).find(|r|r.id==runner.id);
    runner.startup.as_ref()?.error(app.online,remote).or_else(||remote?.startup_error.clone())
}

fn runner_loading(app: &App, now: u64) -> Vec<(String, &'static str)> {
    let mut loading:Vec<_>=app.local_runners.iter().filter(|runner| runner.visible(&app.server) && !runner.removing)
        .filter_map(|runner| {
            let label = if app.restarting_runner == Some(runner.id) {
                crate::tr!("Neustart läuft …")
            } else if runner.startup.is_some() {
                if startup_error(app,runner).is_some() {return None;}
                crate::tr!("Runner wird gestartet …")
            } else if (app.restoring_local_runners || app.restore_local_runners_at.is_some())
                && !app.snapshot.iter().flat_map(|snapshot| &snapshot.runners)
                    .any(|registered| registered.id == runner.id && app.online && runner_is_online(registered, now))
            {
                crate::tr!("Runner wird gestartet …")
            } else {
                return None;
            };
            Some((runner_key(runner.id), label))
        }).collect();
    for remote in app.snapshot.iter().flat_map(|s|&s.runners).filter(|r|app.online && r.starting) {
        let key=runner_key(remote.id);
        if !loading.iter().any(|(id,_)|id==&key) && !app.local_runners.iter().any(|r|
            r.id==remote.id && r.visible(&app.server) && startup_error(app,r).is_some()) {
            loading.push((key,crate::tr!("Runner wird gestartet …")));
        }
    }
    loading
}

pub(crate) fn runner_management_incompatible(app: &App) -> bool {
    app.snapshot.as_deref().is_none_or(|s| !server_supports(s, factory_protocol::RUNNER_MANAGEMENT_CAPABILITY))
}

#[derive(Clone, Copy)]
enum RunnerNodeAction { Details(RunnerId), Remove(RunnerId), Restart(RunnerId) }

include!("infrastructure/graph.rs");

#[cfg(test)]
#[path = "../tests/unit/infrastructure/tests.rs"]
mod tests;
