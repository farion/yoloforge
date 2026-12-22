use super::*;

#[derive(serde::Deserialize)]
struct CloudSettings {
    project_id:String,
    client_email:String,
}

pub(super) struct Dialog {
    alias:String,
    name:String,
    server:String,
    open:bool,
    settings:Load<CloudSettings>,
    initialized:bool,
    enabled:bool,
    project:String,
    account_json:String,
    save:Option<u64>,
}

impl Dialog {
    pub(super) fn open(dialog:&mut Option<Self>,alias:&str,name:&str,server:&str) {
        if let Some(dialog)=dialog.as_mut().filter(|d|d.alias==alias && d.server==server) {
            dialog.open=true;
        } else {
            *dialog=Some(Self {alias:alias.into(),name:name.into(),server:server.into(),open:true,settings:Load::default(),
                initialized:false,enabled:false,project:String::new(),account_json:String::new(),save:None});
        }
    }

    fn path(&self) -> String { format!("/v1/model-settings/accesses/{}/cloud-usage",self.alias) }

    pub(super) fn show(&mut self,ctx:&egui::Context,app:&mut App) {
        if self.server!=app.server {
            self.open=false;
            self.account_json.clear();
            return;
        }
        if let Some(result)=self.save.and_then(|id|app.responses.remove(&id)) {
            self.save=None;
            match result {
                Ok(value) if value["saved"]==true => {
                    self.account_json.clear();
                    self.initialized=false;
                    self.settings=Load::default();
                    crate::ai_providers::invalidate(app,&self.alias);
                    app.notice_success(crate::tr!("Gemini-Kontingentanzeige gespeichert."));
                }
                Ok(_)=>app.notice_error(crate::tr!("Cloud-Einstellungen konnten nicht gespeichert werden.")),
                Err(error)=>app.notice_error(error.message),
            }
        }
        if !self.open {return;}
        self.settings.load(app,&self.path());
        if !self.initialized {
            if let Some(settings)=&self.settings.value {
                self.project=settings.project_id.clone();
                self.enabled=!self.project.is_empty();
                self.initialized=true;
            }
        }
        let pending=self.save.is_some();
        let mut close=false;
        let response=egui::Modal::new(egui::Id::new("gemini-cloud-usage"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
            .show(ctx,|ui| {
                let size=design::dialog_content_size(ctx.content_rect().size());
                ui.set_width(size.x.min(480.0));
                let bottom=ui.cursor().top()+size.y;
                close=design::dialog_header(ui,crate::tr!("Gemini-Kontingentanzeige")).clicked();
                ui.separator();
                let body=egui::ScrollArea::vertical().id_salt("cloud-usage-fields")
                    .max_height(design::settings_body_height(ui,bottom).max(24.0))
                    .auto_shrink([false,true]).show(ui,|ui| {
                    ui.label(&self.name);
                    ui.label(crate::tr!("Optional: Google-Cloud-Messwerte für das Projekt des Gemini-API-Schlüssels. Gemini funktioniert auch ohne diese Anbindung."));
                    if let Some(error)=&self.settings.error {
                        ui.colored_label(RED,error);
                        if ui.button(crate::tr!("Erneut versuchen")).clicked() {
                            self.settings.fetch(app,&self.path());
                        }
                    }
                    if self.initialized && self.enabled {
                        self.show_status(ui,app);
                    }
                    design::action_scope(ui,design::saving(pending)
                        .or((!self.initialized).then_some(crate::tr!("Cloud-Einstellungen werden geladen …"))),|ui| {
                        ui.checkbox(&mut self.enabled,crate::tr!("Cloud-Kontingentanzeige aktivieren"));
                        if self.enabled {
                            design::settings_field(ui,crate::tr!("Google-Cloud-Projekt-ID"),|ui| {
                                let field=ui.add(design::singleline(&mut self.project)
                                    .hint_text(design::input_hint("mein-gemini-projekt")).desired_width(f32::INFINITY));
                                #[cfg(not(test))]
                                let _=field;
                                #[cfg(test)]
                                ctx.data_mut(|d|d.insert_temp(egui::Id::new("test-cloud-project"),field.rect));
                                ui.label(egui::RichText::new(crate::tr!("Die technische Projekt-ID verwenden, nicht den frei wählbaren Projektnamen. AI-Studio-IDs sehen oft wie „gen-lang-client-1234567890“ aus.")).color(MUTED));
                                let link=ui.hyperlink_to(crate::tr!("Projekt-ID des Gemini-API-Schlüssels in AI Studio nachsehen"),"https://aistudio.google.com/apikey");
                                design::action_tooltip(ui,link,None);
                                if let Some(project)=self.settings.value.as_ref()
                                    .and_then(|s|account_project(&s.client_email)).map(str::to_owned) {
                                    if project!=self.project.trim() {
                                        ui.label(crate::tr!("Service-Account-Projekt: {}. Ein anderes Zielprojekt ist möglich, benötigt aber eine eigene Lesefreigabe.",&project));
                                        if ui.button(crate::tr!("Diese Projekt-ID übernehmen")).clicked() {self.project=project;}
                                    }
                                }
                            });
                            design::settings_field(ui,crate::tr!("Service-Account-Schlüssel (JSON)"),|ui| {
                                let hint=if self.settings.value.as_ref().is_some_and(|s|!s.client_email.is_empty()) {
                                    crate::tr!("Leer lassen, um den gespeicherten Schlüssel zu behalten")
                                } else {crate::tr!("Inhalt der heruntergeladenen JSON-Datei einfügen")};
                                ui.add(design::singleline(&mut self.account_json).password(true)
                                    .hint_text(design::input_hint(hint)).desired_width(f32::INFINITY));
                                if let Some(settings)=&self.settings.value {
                                    if !settings.client_email.is_empty() {ui.colored_label(MUTED,&settings.client_email);}
                                }
                            });
                            ui.label(crate::tr!("Im selben Google-Cloud-Projekt die Cloud Monitoring API aktivieren und dem Service Account die Rolle „Monitoring Viewer“ geben. Dann unter „Schlüssel“ einen neuen JSON-Schlüssel erstellen."));
                            for (label,url) in [
                                (crate::tr!("Service Account und JSON-Schlüssel erstellen"),self.console_url()),
                                (crate::tr!("Anleitung: Service-Account-Schlüssel erstellen"),"https://cloud.google.com/iam/docs/creating-managing-service-account-keys".into()),
                                (crate::tr!("Cloud Monitoring API aktivieren"),self.api_url()),
                            ] {
                                let link=ui.hyperlink_to(label,url);
                                design::action_tooltip(ui,link,None);
                            }
                            ui.label(egui::RichText::new(crate::tr!("Abfrage jede Minute im Hintergrund. Google liefert die Messwerte verzögert. Monitoring-Abfragen können nach Verbrauch des Freikontingents Kosten verursachen.")).color(MUTED));
                            ui.label(egui::RichText::new(crate::tr!("Google kann für den Messwertzugriff ein aktiviertes Abrechnungskonto verlangen. Das kann auch die Gemini-Nutzung im Projekt kostenpflichtig machen. YoloForge aktiviert keine Abrechnung.")).color(crate::app::AMBER));
                            let link=ui.hyperlink_to(crate::tr!("Google-Cloud-Monitoring-Preise"),"https://cloud.google.com/products/observability/pricing");
                            design::action_tooltip(ui,link,None);
                        }
                    });
                });
                #[cfg(not(test))]
                let _=body;
                #[cfg(test)]
                ctx.data_mut(|d| {
                    let mut visible=body.inner_rect;
                    visible.set_height(visible.height().min(body.content_size.y));
                    d.insert_temp(egui::Id::new("test-cloud-body"),visible);
                });
                ui.separator();
                let key_stored=self.settings.value.as_ref().is_some_and(|s|!s.client_email.is_empty());
                let invalid=self.enabled && (!valid_project(self.project.trim())
                    || (self.account_json.trim().is_empty() && !key_stored));
                let blocked=design::offline(app.online).or(design::saving(pending))
                    .or((!self.initialized).then_some(crate::tr!("Cloud-Einstellungen werden geladen …")))
                    .or((!app.access.as_ref().is_some_and(|a|a.role==DeviceRole::Admin))
                        .then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")))
                    .or(invalid.then_some(crate::tr!("Gib eine gültige Projekt-ID und einen Service-Account-Schlüssel ein.")));
                let bottom=ui.cursor().top();
                let save=design::settings_footer(ui,bottom,|ui| {
                    let save=design::settings_save_button(ui,blocked);
                    #[cfg(test)]
                    ctx.data_mut(|d|d.insert_temp(egui::Id::new("test-cloud-save"),(save.rect,save.enabled())));
                    if pending {ui.spinner();}
                    save.clicked()
                });
                if save {
                    self.save=Some(ephemeral(app,"POST",self.path(),json!({
                        "project_id":self.enabled.then(||self.project.trim()),
                        "service_account_json":(self.enabled && !self.account_json.trim().is_empty())
                            .then(||self.account_json.trim())
                    })));
                }
                #[cfg(test)]
                ctx.data_mut(|d|d.insert_temp(egui::Id::new("test-cloud-dialog"),ui.min_rect()));
            });
        if close || response.should_close() {self.open=false;}
    }

    fn console_url(&self) -> String {
        project_url("https://console.cloud.google.com/iam-admin/serviceaccounts",self.project.trim())
    }

    fn api_url(&self) -> String {
        project_url("https://console.cloud.google.com/apis/library/monitoring.googleapis.com",self.project.trim())
    }

    fn show_status(&self,ui:&mut egui::Ui,app:&App) {
        use factory_protocol::provider_usage::UsageIssue;
        ui.add_space(8.0);
        ui.strong(crate::tr!("Google-Cloud-Abfrage"));
        let saved=self.settings.value.as_ref().is_some_and(|s|s.project_id==self.project.trim() && !s.project_id.is_empty());
        if !self.account_json.trim().is_empty() || !saved {
            ui.colored_label(crate::app::BLUE,crate::tr!("Änderungen noch nicht gespeichert. Speichern startet die Hintergrundabfrage."));
        } else if !app.online {
            ui.colored_label(RED,crate::tr!("Keine Verbindung zur Factory."));
        } else if let Some(error)=crate::ai_providers::query_error(app) {
            ui.colored_label(RED,error);
        } else if let Some(sample)=crate::ai_providers::sample(app,&self.alias) {
            if let Some(issue)=sample.issue {
                let color=match issue {
                    UsageIssue::CloudMetricsUnavailable|UsageIssue::NotReported=>crate::app::AMBER,
                    UsageIssue::CloudConfigurationRequired=>crate::app::BLUE,
                    _=>RED,
                };
                ui.colored_label(color,crate::ai_providers::issue_text(issue,"google"));
                if matches!(issue,UsageIssue::CloudBillingRequired|UsageIssue::CloudMetricsUnavailable) {
                    let link=ui.hyperlink_to(crate::tr!("Kontingente in Google AI Studio ansehen"),"https://aistudio.google.com/rate-limit");
                    design::action_tooltip(ui,link,None);
                }
            } else if let Some(remaining)=sample.remaining_percent(now()) {
                ui.colored_label(crate::app::GREEN,crate::tr!("Messwerte empfangen: {:.0} % im knappsten gemeldeten Kontingent.",remaining));
            } else {
                ui.colored_label(crate::app::BLUE,crate::tr!("Wartet auf das Ergebnis der Google-Cloud-Hintergrundabfrage."));
            }
            if let Some(checked)=sample.checked_unix_ms {
                ui.label(egui::RichText::new(crate::tr!("Aktualisiert: {}",crate::ai_providers::timestamp(checked))).color(MUTED));
            }
        } else {
            ui.colored_label(crate::app::BLUE,crate::tr!("Wartet auf das Ergebnis der Google-Cloud-Hintergrundabfrage."));
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn account_project(email:&str) -> Option<&str> {
    email.rsplit_once('@')?.1.strip_suffix(".iam.gserviceaccount.com").filter(|p|valid_project(p))
}

fn valid_project(project:&str) -> bool {
    (6..=30).contains(&project.len()) && project.starts_with(|c:char|c.is_ascii_lowercase())
        && project.ends_with(|c:char|c.is_ascii_alphanumeric())
        && project.bytes().all(|b|b.is_ascii_lowercase() || b.is_ascii_digit() || b==b'-')
}

fn project_url(base:&str,project:&str) -> String {
    if valid_project(project) {format!("{base}?project={project}")} else {base.into()}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_dialog_names_the_technical_project_not_the_account_display_name() {
        assert_eq!(account_project("yoloforge-kontingent@gen-lang-client-0686541407.iam.gserviceaccount.com"),
            Some("gen-lang-client-0686541407"));
        assert_eq!(account_project("user@example.org"),None);
    }

    #[test]
    fn cloud_dialog_displays_cached_background_errors_without_an_extra_status_request() {
        use factory_protocol::provider_usage::{ProviderUsage,UsageIssue};
        crate::i18n::set_language(crate::i18n::Language::German);
        let mut app=crate::tests::fixture();
        let ctx=app.backend.context().clone();
        crate::ai_providers::poll(&mut app,&ctx);
        crate::ai_providers::receive(&mut app,0,Ok(vec![ProviderUsage {access_id:"alias".into(),
            provider_id:"google".into(),issue:Some(UsageIssue::CloudPermissionDenied),checked_unix_ms:Some(now()),
            ..Default::default()}]));
        let mut dialog=None;
        Dialog::open(&mut dialog,"alias","Gemini",&app.server);
        let d=dialog.as_mut().unwrap();
        d.initialized=true;
        d.enabled=true;
        d.project="gen-lang-client-0686541407".into();
        d.settings.value=Some(CloudSettings {project_id:d.project.clone(),client_email:"reader".into()});
        let before=app.next_request;
        let mut text=String::new();
        for _ in 0..3 {
            let output=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1440.0,1100.0))),
                ..Default::default()},|ctx|d.show(ctx,&mut app));
            for shape in output.shapes {
                if let egui::Shape::Text(t)=shape.shape {text.push_str(t.galley.text());}
            }
        }
        assert!(text.contains("HTTP 403"),"{text}");
        assert_eq!(app.next_request,before,"The dialog reuses the already running provider-usage poller");
    }

    #[test]
    fn cloud_save_keeps_the_dialog_open_for_the_query_result_and_drops_old_project_quota() {
        let mut app=crate::tests::fixture();
        let ctx=app.backend.context().clone();
        let mut dialog=None;
        Dialog::open(&mut dialog,"alias","Gemini",&app.server);
        let d=dialog.as_mut().unwrap();
        d.account_json="private draft".into();
        d.save=Some(900);
        app.responses.insert(900,Ok(json!({"saved":true})));
        let _=ctx.run(egui::RawInput::default(),|ctx|d.show(ctx,&mut app));
        assert!(d.open);
        assert!(d.account_json.is_empty());
        assert!(d.save.is_none());
        assert!(crate::ai_providers::sample(&app,"alias").is_none());
    }

    #[test]
    fn cloud_key_link_targets_the_selected_project_without_url_injection() {
        let base="https://console.cloud.google.com/iam-admin/serviceaccounts";
        assert_eq!(project_url(base,"my-gemini-project"),format!("{base}?project=my-gemini-project"));
        for project in ["","bad&project=other","https://elsewhere","bad/project","BAD"] {
            assert_eq!(project_url(base,project),base);
        }
    }

    #[test]
    fn cloud_dialog_keeps_drafts_when_closed_and_never_loads_the_stored_key() {
        let mut dialog=None;
        Dialog::open(&mut dialog,"alias","Gemini","factory");
        let d=dialog.as_mut().unwrap();
        d.project="my-project".into();
        d.account_json="private draft".into();
        d.open=false;
        Dialog::open(&mut dialog,"alias","Gemini","factory");
        let d=dialog.unwrap();
        assert!(d.open);
        assert_eq!(d.project,"my-project");
        assert_eq!(d.account_json,"private draft");
        assert!(serde_json::from_value::<CloudSettings>(json!({"project_id":"my-project","client_email":"reader"})).is_ok());
    }

    #[test]
    fn cloud_dialog_masks_the_key_and_keeps_save_visible_on_small_screens() {
        crate::i18n::set_language(crate::i18n::Language::German);
        for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,1000.0)] {
            let mut app=crate::tests::fixture();
            app.access=Some(factory_protocol::AccessView {role:DeviceRole::Admin,device_id:None,runner_id:None});
            let mut dialog=None;
            Dialog::open(&mut dialog,"alias","Gemini",&app.server);
            let d=dialog.as_mut().unwrap();
            d.initialized=true;
            d.enabled=true;
            d.project="my-project".into();
            d.account_json="dummy-cloud-private-key".into();
            d.settings.value=Some(CloudSettings {project_id:"my-project".into(),client_email:"".into()});
            let ctx=app.backend.context().clone();
            for frame in 0..3 {
                let output=ctx.run(egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                    ..Default::default()},|ctx|d.show(ctx,&mut app));
                let (save,enabled)=ctx.data_mut(|data|data.get_temp::<(egui::Rect,bool)>(egui::Id::new("test-cloud-save"))).unwrap();
                let body=ctx.data_mut(|data|data.get_temp::<egui::Rect>(egui::Id::new("test-cloud-body"))).unwrap();
                // egui's initial modal sizing pass disables interaction, not geometry.
                if frame>0 {assert!(enabled);}
                assert!(save.bottom()<size.y && save.right()<size.x);
                assert!(body.bottom()+12.0<=save.top(),"{body:?} {save:?}");
                for shape in output.shapes {
                    if let egui::Shape::Text(text)=shape.shape {
                        assert!(!text.galley.text().contains("dummy-cloud-private-key"));
                    }
                }
            }
            assert!(!serde_json::to_string(&app.settings).unwrap().contains("dummy-cloud-private-key"));
            app.server="other-factory".into();
            d.show(&ctx,&mut app);
            assert!(d.account_json.is_empty());
            assert!(!d.open);
        }
    }
}
