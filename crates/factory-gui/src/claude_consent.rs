//! Per-host consent, never credentials. Opening the form has no side effects.
use crate::app::{App, MUTED};
use factory_core::RunnerId;
use factory_protocol::models::ClaudeRunnerOptions;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Target {
    Factory,
    Runner(RunnerId),
}

pub(crate) struct Row {
    pub target: Target,
    pub name: String,
    pub granted: bool,
    pub active: bool,
    pub local: bool,
    pub blocked: Option<&'static str>,
}

impl Row {
    pub fn selectable(&self) -> bool {
        self.local && !self.granted && self.blocked.is_none()
    }

    fn status(&self) -> &'static str {
        if self.granted {
            if self.target == Target::Factory {
                self.blocked.unwrap_or(crate::tr!("Bereits freigegeben"))
            } else if self.active {
                crate::tr!("Claude-Integration aktiv")
            } else {
                crate::tr!("Freigabe gespeichert; automatischer Runner-Neustart im Leerlauf, danach werden Claude-Modelle geladen")
            }
        } else if !self.local {
            crate::tr!("Kein Zugriff, muss vor Ort manuell freigegeben werden.")
        } else if let Some(reason) = self.blocked {
            reason
        } else if self.target == Target::Factory {
            crate::tr!("Wirkt nach einem Neustart von YoloForge")
        } else {
            crate::tr!("Wird im Leerlauf automatisch aktiviert; laufende Sessions bleiben unverändert")
        }
    }
}

#[derive(Default)]
pub(crate) struct Selection {
    choices: BTreeMap<Target, bool>,
}

impl Selection {
    pub fn checked(&mut self, row: &Row) -> bool {
        if row.granted { return true; }
        if !row.selectable() { return false; }
        *self.choices.entry(row.target).or_insert(true)
    }

    pub fn selected(&mut self, rows: &[Row]) -> Vec<Target> {
        rows.iter().filter(|row| row.selectable() && self.checked(row))
            .map(|row| row.target).collect()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, rows: &[Row]) {
        for row in rows {
            ui.push_id(row.target, |ui| {
                let mut checked = self.checked(row);
                // Every service has the same full-width row, including long names.
                ui.vertical(|ui| {
                    let response = ui.scope(|ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        ui.add_enabled(row.selectable(), egui::Checkbox::new(&mut checked, &row.name))
                            .on_hover_text(&row.name)
                    }).inner;
                    if response.changed() {
                        self.choices.insert(row.target, checked);
                    }
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| data.insert_temp(
                        egui::Id::new(("test-claude-consent", row.target)),
                        (response.rect, response.enabled(), checked)));
                    ui.indent("status", |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(row.status()).color(MUTED)).wrap());
                    });
                    ui.set_min_width(ui.available_width());
                });
                ui.add_space(8.0);
            });
        }
    }
}

pub(crate) fn login_dir() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).filter(|dir| dir.is_absolute())
        .or_else(|| directories::BaseDirs::new().map(|dirs| dirs.home_dir().join(".claude")))
        .filter(|dir| dir.is_dir())
}

pub(crate) fn rows(app: &App, options: Option<&ClaudeRunnerOptions>, login: Option<&std::path::Path>) -> Vec<Row> {
    let missing_login = login.is_none().then_some(crate::tr!("Zuerst lokal claude auth login ausführen"));
    let local_factory = app.server == crate::persistence::LOCAL_FACTORY_URL;
    let factory_active = options.is_some_and(|options| options.factory_granted);
    let factory_pending = local_factory && !factory_active && app.settings.local_factory_claude_login.is_some();
    let mut rows = vec![Row {
        target: Target::Factory,
        name: crate::tr!("Factory – Integrator und Default-Modell").into(),
        local: local_factory,
        granted: factory_active || factory_pending,
        active: factory_active,
        blocked: if factory_pending {
            Some(crate::tr!("Wirkt nach einem Neustart von YoloForge"))
        } else if factory_active { None } else { missing_login },
    }];
    let mut runners = BTreeMap::new();
    if let Some(options) = options {
        for runner in &options.runners {
            runners.insert(runner.id, (runner.name.clone(), runner.catalog_ready && !runner.models.is_empty()));
        }
    }
    if let Some(snapshot) = &app.snapshot {
        for runner in &snapshot.runners {
            runners.entry(runner.id).or_insert((runner.name.clone(), false));
        }
    }
    for runner in app.local_runners.iter().filter(|runner| runner.visible(&app.server)) {
        runners.entry(runner.id).or_insert((runner.name.clone(), false));
    }
    for (id, (name, catalog_granted)) in runners {
        let local = app.local_runners.iter().find(|runner| runner.id == id && runner.visible(&app.server));
        let granted = local.and_then(|runner| runner.root().ok())
            .and_then(|root| std::fs::read(root.join("managed-opencode.json")).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|value| value["claude_agent_config_dir"].is_string());
        let blocked = missing_login
            .or(local.is_some_and(|runner| runner.removing).then_some(crate::tr!("Dieser Runner wird gerade entfernt")));
        rows.push(Row { target: Target::Runner(id), name, local: local.is_some(),
            granted: granted || catalog_granted, active: catalog_granted, blocked });
    }
    rows[1..].sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.target.cmp(&b.target)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_runner_without_restart_capability_remains_selectable() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        let id = snapshot.runners[0].id;
        snapshot.commands[0].state = factory_core::CommandState::Accepted;
        snapshot.server_capabilities.clear();
        assert!(crate::local_runners::restart_blocked(snapshot, id));
        app.local_runners = vec![serde_json::from_value(serde_json::json!({
            "id":id,"server":app.server,"name":"Busy Runner","device":null
        })).unwrap()];
        let login = tempfile::tempdir().unwrap();
        let items = rows(&app, None, Some(login.path()));
        let row = items.iter().find(|row| row.target == Target::Runner(id)).unwrap();
        assert!(row.selectable());
        assert!(Selection::default().selected(&items).contains(&Target::Runner(id)));
        assert_eq!(row.status(), crate::tr!("Wird im Leerlauf automatisch aktiviert; laufende Sessions bleiben unverändert"));
        let mut saved = Row { target: row.target, name: row.name.clone(),
            granted: true, active: false, local: true, blocked: None };
        assert_eq!(saved.status(), crate::tr!("Freigabe gespeichert; automatischer Runner-Neustart im Leerlauf, danach werden Claude-Modelle geladen"));
        saved.active = true;
        assert_eq!(saved.status(), crate::tr!("Claude-Integration aktiv"));
        app.local_runners[0].removing = true;
        assert!(!rows(&app, None, Some(login.path())).iter()
            .find(|row| row.target == Target::Runner(id)).unwrap().selectable());
    }

    #[test]
    fn rows_include_factory_offline_remote_and_all_local_runners_without_writing_consent() {
        let mut app = crate::tests::fixture();
        app.server = crate::persistence::LOCAL_FACTORY_URL.into();
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
            .server_capabilities.push(factory_core::RUNNER_RESTART_CAPABILITY.into());
        let login = tempfile::tempdir().unwrap();
        let local = RunnerId::new();
        let remote = RunnerId::new();
        let offline = RunnerId::new();
        app.local_runners = vec![serde_json::from_value(serde_json::json!({
            "id":local,"server":app.server,"name":"Laptop","device":null
        })).unwrap()];
        let options = ClaudeRunnerOptions {
            selected: None, factory_granted: false,
            runners: vec![
                factory_protocol::models::ClaudeRunner { id: remote, name: "Remote".into(),
                    online: true, catalog_ready: true, models: vec!["opus".into()] },
                factory_protocol::models::ClaudeRunner { id: offline, name: "Offline".into(),
                    online: false, catalog_ready: false, models: vec![] },
            ],
        };
        let mut selection = Selection::default();
        let items = rows(&app, Some(&options), Some(login.path()));
        assert_eq!(items.len(), 5); // Factory, local, two options, snapshot-only runner.
        assert!(items.iter().find(|row| row.target == Target::Runner(offline)).is_some());
        assert_eq!(selection.selected(&items), [Target::Factory, Target::Runner(local)]);
        let remote = items.iter().find(|row| row.target == Target::Runner(remote)).unwrap();
        assert!(remote.granted && !remote.selectable() && selection.checked(remote));
        assert!(app.settings.local_factory_claude_login.is_none());
        app.settings.local_factory_claude_login = Some(login.path().to_path_buf());
        let items = rows(&app, Some(&options), Some(login.path()));
        assert!(items[0].granted && !items[0].selectable());
        assert_eq!(items[0].status(), crate::tr!("Wirkt nach einem Neustart von YoloForge"));
        app.server = "https://remote.example".into();
        let items = rows(&app, Some(&options), Some(login.path()));
        assert!(!items[0].granted && !items[0].local && !selection.checked(&items[0]));
    }

    #[test]
    fn defaults_select_only_possible_grants_and_refresh_keeps_deselection() {
        let mut selection = Selection::default();
        let mut row = Row { target: Target::Factory, name: "Factory".into(),
            granted: false, active: false, local: true, blocked: None };
        assert!(selection.checked(&row));
        selection.choices.insert(row.target, false);
        assert!(!selection.checked(&row));
        assert!(selection.selected(std::slice::from_ref(&row)).is_empty());
        row.granted = true;
        assert!(selection.checked(&row));
        assert!(!row.selectable());
        row.local = false;
        assert!(selection.checked(&row)); // Remote can already have consent, too.
        row.granted = false;
        assert!(!selection.checked(&row));
        row.local = true;
        row.blocked = Some("busy");
        assert!(!selection.checked(&row));
    }

    #[test]
    fn checkboxes_are_interactive_only_for_new_local_grants() {
        let ctx = egui::Context::default();
        let rows = vec![
            Row { target: Target::Factory, name: "Factory".into(), granted: false, active: false, local: true, blocked: None },
            Row { target: Target::Runner(RunnerId::new()), name: "Already granted".into(), granted: true, active: false, local: true, blocked: None },
            Row { target: Target::Runner(RunnerId::new()), name: "Remote".into(), granted: false, active: false, local: false, blocked: None },
        ];
        let mut selection = Selection::default();
        let mut frame = |events| { let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| selection.show(ui, &rows));
        }); };
        frame(vec![]);
        for (row, enabled, checked) in [(&rows[0], true, true), (&rows[1], false, true), (&rows[2], false, false)] {
            let (_, actual_enabled, actual_checked) = ctx.data(|data| data.get_temp::<(egui::Rect, bool, bool)>(
                egui::Id::new(("test-claude-consent", row.target))).unwrap());
            assert_eq!((actual_enabled, actual_checked), (enabled, checked));
        }
        let (rect, _, _) = ctx.data(|data| data.get_temp::<(egui::Rect, bool, bool)>(
            egui::Id::new(("test-claude-consent", Target::Factory))).unwrap());
        for pressed in [true, false] {
            frame(vec![egui::Event::PointerMoved(rect.center()), egui::Event::PointerButton {
                pos: rect.center(), button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
            }]);
        }
        drop(frame);
        assert!(!selection.checked(&rows[0]));
    }
}
