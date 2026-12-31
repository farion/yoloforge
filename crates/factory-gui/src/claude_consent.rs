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
            crate::tr!(
                "Wird im Leerlauf automatisch aktiviert; laufende Sessions bleiben unverändert"
            )
        }
    }
}

#[derive(Default)]
pub(crate) struct Selection {
    choices: BTreeMap<Target, bool>,
}

impl Selection {
    pub fn checked(&mut self, row: &Row) -> bool {
        if row.granted {
            return true;
        }
        if !row.selectable() {
            return false;
        }
        *self.choices.entry(row.target).or_insert(true)
    }

    pub fn selected(&mut self, rows: &[Row]) -> Vec<Target> {
        rows.iter()
            .filter(|row| row.selectable() && self.checked(row))
            .map(|row| row.target)
            .collect()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, rows: &[Row]) {
        for row in rows {
            ui.push_id(row.target, |ui| {
                let mut checked = self.checked(row);
                // Every service has the same full-width row, including long names.
                ui.vertical(|ui| {
                    let response = ui
                        .scope(|ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.add_enabled(
                                row.selectable(),
                                egui::Checkbox::new(&mut checked, &row.name),
                            )
                            .on_hover_text(&row.name)
                        })
                        .inner;
                    if response.changed() {
                        self.choices.insert(row.target, checked);
                    }
                    #[cfg(test)]
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(
                            egui::Id::new(("test-claude-consent", row.target)),
                            (response.rect, response.enabled(), checked),
                        )
                    });
                    ui.indent("status", |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(row.status()).color(MUTED)).wrap(),
                        );
                    });
                    ui.set_min_width(ui.available_width());
                });
                ui.add_space(8.0);
            });
        }
    }
}

pub(crate) fn login_dir() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| directories::BaseDirs::new().map(|dirs| dirs.home_dir().join(".claude")))
        .filter(|dir| dir.is_dir())
}

pub(crate) fn rows(
    app: &App,
    options: Option<&ClaudeRunnerOptions>,
    login: Option<&std::path::Path>,
) -> Vec<Row> {
    let missing_login = login
        .is_none()
        .then_some(crate::tr!("Zuerst lokal claude auth login ausführen"));
    let local_factory = app.server == crate::persistence::LOCAL_FACTORY_URL;
    let factory_active = options.is_some_and(|options| options.factory_granted);
    let factory_pending =
        local_factory && !factory_active && app.settings.local_factory_claude_login.is_some();
    let mut rows = vec![Row {
        target: Target::Factory,
        name: crate::tr!("Factory – Integrator und Default-Modell").into(),
        local: local_factory,
        granted: factory_active || factory_pending,
        active: factory_active,
        blocked: if factory_pending {
            Some(crate::tr!("Wirkt nach einem Neustart von YoloForge"))
        } else if factory_active {
            None
        } else {
            missing_login
        },
    }];
    let mut runners = BTreeMap::new();
    if let Some(options) = options {
        for runner in &options.runners {
            runners.insert(
                runner.id,
                (
                    runner.name.clone(),
                    runner.catalog_ready && !runner.models.is_empty(),
                ),
            );
        }
    }
    if let Some(snapshot) = &app.snapshot {
        for runner in &snapshot.runners {
            runners
                .entry(runner.id)
                .or_insert((runner.name.clone(), false));
        }
    }
    for runner in app
        .local_runners
        .iter()
        .filter(|runner| runner.visible(&app.server))
    {
        runners
            .entry(runner.id)
            .or_insert((runner.name.clone(), false));
    }
    for (id, (name, catalog_granted)) in runners {
        let local = app
            .local_runners
            .iter()
            .find(|runner| runner.id == id && runner.visible(&app.server));
        let granted = local
            .and_then(|runner| runner.root().ok())
            .and_then(|root| std::fs::read(root.join("managed-opencode.json")).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|value| value["claude_agent_config_dir"].is_string());
        let blocked = missing_login.or(local
            .is_some_and(|runner| runner.removing)
            .then_some(crate::tr!("Dieser Runner wird gerade entfernt")));
        rows.push(Row {
            target: Target::Runner(id),
            name,
            local: local.is_some(),
            granted: granted || catalog_granted,
            active: catalog_granted,
            blocked,
        });
    }
    rows[1..].sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.target.cmp(&b.target))
    });
    rows
}

#[cfg(test)]
#[path = "../tests/unit/claude_consent/tests.rs"]
mod tests;
