use crate::{app::{App, AMBER, GREEN, MUTED, RED}, design};
use factory_protocol::provider_usage::{ProviderUsage, UsageIssue};
use std::time::{Duration, Instant};

const ORANGE: egui::Color32 = egui::Color32::from_rgb(244, 145, 54);

fn bar_color(remaining: Option<f64>, time_remaining: Option<f64>) -> egui::Color32 {
    let Some(percent)=remaining else {return MUTED;};
    if let Some(time)=time_remaining {
        let deficit=time*100.0-percent;
        if deficit>40.0 {RED} else if deficit>0.0 {ORANGE} else {GREEN}
    } else {
        // Keep absolute quota warnings when the provider supplies no reset time.
        if percent<=5.0 {RED} else if percent<=20.0 {AMBER} else {GREEN}
    }
}

#[derive(Default)]
pub(crate) struct State {
    scope: Option<(u64,factory_core::BootId)>,
    request: u64,
    loading: bool,
    polled: Option<Instant>,
    rows: Vec<ProviderUsage>,
    error: Option<String>,
}

pub(crate) fn poll(app: &mut App, ctx: &egui::Context) {
    let scope=app.snapshot.as_ref().map(|snapshot|(app.backend.generation,snapshot.boot_id));
    let state=&mut app.ai_providers;
    if state.scope!=scope {
        *state=State {scope,request:state.request,..Default::default()};
    }
    if !app.online || !app.backend.is_connected() || scope.is_none() || state.loading {return;}
    let interval=Duration::from_secs(if state.error.is_some() || state.rows.is_empty() || state.rows.iter().any(|row|
        row.issue.is_none() && row.checked_unix_ms.is_none()
        || matches!(row.issue,Some(UsageIssue::RequestFailed | UsageIssue::AuthenticationRequired))) {2} else {30});
    let remaining=state.polled.map_or(Duration::ZERO,|last|interval.saturating_sub(last.elapsed()));
    if remaining.is_zero() {
        state.request=state.request.wrapping_add(1);
        state.loading=true;
        app.backend.provider_usage(state.request);
    } else {ctx.request_repaint_after(remaining);}
}

pub(crate) fn receive(app: &mut App, request: u64,
    result: Result<Vec<ProviderUsage>,crate::backend::Failure>) {
    let scope=app.snapshot.as_ref().map(|snapshot|(app.backend.generation,snapshot.boot_id));
    let state=&mut app.ai_providers;
    if state.request!=request || state.scope!=scope {return;}
    state.loading=false;
    state.polled=Some(Instant::now());
    match result {
        Ok(rows)=>{state.rows=rows;state.error=None;}
        Err(error)=>{
            state.error=Some(error.message);
            for row in &mut state.rows {
                row.windows.clear();
                row.issue=Some(UsageIssue::RequestFailed);
            }
        }
    }
}

fn menu_rows(app: &App) -> Vec<ProviderUsage> {
    let mut rows=app.ai_providers.rows.iter().filter(|row| {
        app.models.factory.value.as_ref().is_none_or(|settings|
            settings.accesses.iter().any(|access|access.id==row.access_id))
            && app.models.access_state(&row.access_id)
                .is_none_or(|status|matches!(status,"ready"|"local_only"|"checking"))
    }).cloned().collect::<Vec<_>>();
    // The existing connected-access catalog is authoritative even when the
    // independent quota endpoint fails, is missing on an older server, or
    // returns no quota row. Do not equate missing quota data with no providers.
    for access in app.models.ready_catalog() {
        if let Some(row)=rows.iter_mut().find(|row|row.access_id==access.id) {
            row.name=access.name;
        } else {
            rows.push(ProviderUsage {provider_id:access.id.clone(),access_id:access.id,name:access.name,
                issue:app.ai_providers.error.as_ref().map(|_|UsageIssue::RequestFailed),..Default::default()});
        }
    }
    rows
}

pub(crate) fn timestamp(ms: u64) -> String {
    i64::try_from(ms).ok().and_then(chrono::DateTime::from_timestamp_millis)
        .map(|date|date.with_timezone(&chrono::Local).format("%d.%m. %H:%M").to_string())
        .unwrap_or_else(||"—".into())
}

pub(crate) fn sample<'a>(app:&'a App,alias:&str) -> Option<&'a ProviderUsage> {
    let scope=app.snapshot.as_ref().map(|snapshot|(app.backend.generation,snapshot.boot_id));
    (scope.is_some() && app.ai_providers.scope==scope).then(||
        app.ai_providers.rows.iter().find(|row|row.access_id==alias)).flatten()
}

pub(crate) fn query_error(app:&App) -> Option<&str> {
    let scope=app.snapshot.as_ref().map(|snapshot|(app.backend.generation,snapshot.boot_id));
    (scope.is_some() && app.ai_providers.scope==scope).then(||
        app.ai_providers.error.as_deref()).flatten()
}

/// An explicit configuration change invalidates only its old display data.
/// The existing shared poller supplies the next result, not a dialog-specific query.
pub(crate) fn invalidate(app:&mut App,alias:&str) {
    let state=&mut app.ai_providers;
    state.rows.retain(|row|row.access_id!=alias);
    state.polled=None;
    state.request=state.request.wrapping_add(1);
    state.loading=false;
}

pub(crate) fn issue_text(issue:UsageIssue,provider:&str) -> &'static str {
    match issue {
        UsageIssue::NotReported=>crate::tr!("Dieser Provider meldet kein Restkontingent."),
        UsageIssue::AuthenticationRequired if provider=="google"=>crate::tr!("Google-Cloud-Zugriff abgelehnt. Prüfe den Service-Account-Schlüssel, die Rolle „Monitoring Viewer“ und die aktivierte Cloud Monitoring API."),
        UsageIssue::AuthenticationRequired=>crate::tr!("Kontingentabfrage erfordert eine gültige Anmeldung."),
        UsageIssue::RequestFailed=>crate::tr!("Kontingentabfrage fehlgeschlagen. Wird automatisch erneut versucht."),
        UsageIssue::CloudConfigurationRequired=>crate::tr!("Optional: In den Factory-Settings am Gemini-Zugang die Google-Cloud-Kontingentanzeige einrichten."),
        UsageIssue::CloudMetricsUnavailable=>crate::tr!("Google Cloud liefert für dieses Projekt derzeit keine passenden Gemini-Kontingentmesswerte. Verbrauch und Limits sind in Google AI Studio verfügbar."),
        UsageIssue::CloudPermissionDenied=>crate::tr!("Google Cloud verweigert den Lesezugriff (HTTP 403). Prüfe die technische Projekt-ID und die Rolle „Monitoring Viewer“ des Service Accounts im Zielprojekt."),
        UsageIssue::CloudApiDisabled=>crate::tr!("Die Cloud Monitoring API ist für die Abfrage nicht aktiviert. Aktiviere sie im Zielprojekt und gegebenenfalls im Projekt des Service Accounts."),
        UsageIssue::CloudResourceNotFound=>crate::tr!("Google Cloud findet das angefragte Projekt oder die Metrik nicht (HTTP 404). Verwende die technische Projekt-ID, nicht den Anzeigenamen."),
        UsageIssue::CloudInvalidRequest=>crate::tr!("Google Cloud hat die Monitoring-Abfrage abgelehnt (HTTP 400). Prüfe zuerst die technische Projekt-ID. Bei korrekter ID muss die Factory-Abfrage korrigiert werden."),
        UsageIssue::CloudBillingRequired=>crate::tr!("Google verlangt für das Lesen der Monitoring-Messwerte ein aktiviertes Abrechnungskonto. Das kann auch die Gemini-Nutzung dieses Projekts kostenpflichtig machen. Ohne Abrechnung die Kontingente in Google AI Studio ansehen."),
    }
}

fn tooltip(row: &ProviderUsage, online: bool, now: u64) -> design::InfoTooltip {
    let mut lines=vec![row.name.clone(),provider(row).unwrap_or(&row.provider_id).to_owned()];
    if let Some(plan)=&row.plan {lines.push(format!("{}: {plan}",crate::tr!("Abo")));}
    if row.provider_id=="google" {
        lines.push(crate::tr!("Google-Cloud-Messstand, verzögert. Der Balken zeigt das knappste gemeldete Modellkontingent, kein gemeinsames Guthaben.").into());
    }
    if !online {lines.push(crate::tr!("Keine Verbindung zur Factory.").into());}
    let mut windows = Vec::new();
    for window in &row.windows {
        let period=if window.duration_seconds<3600 {
            format!("{} {}",window.duration_seconds as f64/60.0,crate::tr!("Minuten"))
        } else if window.duration_seconds>=86400 {
            format!("{} {}",window.duration_seconds as f64/86400.0,crate::tr!("Tage"))
        } else {
            format!("{} {}",window.duration_seconds as f64/3600.0,crate::tr!("Stunden"))
        };
        let scope=window.scope.as_ref().map(|scope|format!("{scope}: ")).unwrap_or_default();
        windows.push(format!("{scope}{period}: {:.0} % {}",window.remaining_percent,crate::tr!("verbleibend")));
        if let Some(reset)=window.resets_unix_ms {
            windows.push(format!("{}: {}",crate::tr!("Zurücksetzung"),timestamp(reset)));
        }
    }
    let mut status = Vec::new();
    if let Some(issue)=row.issue {
        status.push(issue_text(issue,&row.provider_id).into());
    } else if online && row.remaining_percent(now).is_none() {
        status.push(crate::tr!("Kontingent wird aktualisiert.").into());
    }
    if let Some(checked)=row.checked_unix_ms {
        status.push(format!("{}: {}",crate::tr!("Aktualisiert"),timestamp(checked)));
    }
    design::InfoTooltip::new(lines.remove(0), lines.join("\n"))
        .section(crate::tr!("Kontingent"), windows.join("\n"))
        .section(crate::tr!("Status"), status.join("\n"))
}

fn provider(row: &ProviderUsage) -> Option<&'static str> {
    crate::model_settings::provider_label(&row.access_id,&row.provider_id)
}

fn reset_countdown(value: &ProviderUsage, online: bool, now: u64) -> Option<String> {
    let reset=online.then(||value.resets_unix_ms(now)).flatten()?;
    let minutes=reset.saturating_sub(now)/60_000;
    Some(if minutes>=1440 {format!("{}d {}h",minutes/1440,minutes/60%24)}
        else if minutes>=60 {format!("{}h {}m",minutes/60,minutes%60)}
        else if minutes>0 {format!("{minutes}m")} else {"<1m".into()})
}

fn row(ui: &mut egui::Ui, value: &ProviderUsage, online: bool, now: u64, error: Option<&str>) {
    let remaining=online.then(||value.remaining_percent(now)).flatten();
    let time_remaining=online.then(||value.remaining_time_fraction(now)).flatten();
    let width=(ui.available_width()-28.0).max(0.0);
    // No icon: start at the navigation's leading content edge, not its label column.
    let label=remaining.map_or_else(||"—".into(),|percent|format!("{percent:.0} %"));
    let right=ui.painter().layout_no_wrap(label,egui::FontId::proportional(12.0),MUTED);
    let reset_color=MUTED.gamma_multiply(0.7);
    let secondary_font=egui::FontId::proportional(9.0);
    let reset=reset_countdown(value,online,now).map(|label|
        ui.painter().layout_no_wrap(label,secondary_font.clone(),reset_color));
    let name=ui.painter().layout(value.name.clone(),egui::FontId::proportional(13.0),
        ui.visuals().text_color(),(width-right.size().x-12.0).max(0.0));
    let provider=provider(value)
        .filter(|provider| {
            let (provider,name)=(provider.to_lowercase(),value.name.to_lowercase());
            // Partial names such as "Claude" must keep the distinguishing label.
            !name.contains(&provider) && provider.split(" (").next()!=Some(name.trim())
        }).map(|label|ui.painter().layout(label.into(),secondary_font,MUTED,
            (width-reset.as_ref().map_or(0.0,|text|text.size().x+10.0)).max(0.0)));
    let second_top=4.0+name.size().y.max(right.size().y)+2.0;
    let second_height=provider.as_ref().map_or(0.0,|text|text.size().y)
        .max(reset.as_ref().map_or(0.0,|text|text.size().y));
    let bar_top=second_top+second_height+6.0;
    let (rect,response)=ui.allocate_exact_size(egui::vec2(width+28.0,bar_top+4.0+16.0),egui::Sense::hover());
    let rect=egui::Rect::from_min_max(rect.min+egui::vec2(14.0,0.0),rect.max-egui::vec2(14.0,0.0));
    ui.painter().galley(rect.left_top()+egui::vec2(0.0,4.0),name,ui.visuals().text_color());
    if let Some(provider)=provider {
        ui.painter().galley(rect.left_top()+egui::vec2(0.0,second_top),provider,MUTED);
    }
    if let Some(reset)=reset {
        ui.painter().galley(egui::pos2(rect.right()-reset.size().x,rect.top()+second_top),reset,reset_color);
        ui.ctx().request_repaint_after(Duration::from_secs(30));
    }
    ui.painter().galley(egui::pos2(rect.right()-right.size().x,rect.top()+4.0),right,MUTED);
    let bar=egui::Rect::from_min_size(egui::pos2(rect.left(),rect.top()+bar_top),egui::vec2(rect.width(),4.0));
    let color=bar_color(remaining,time_remaining);
    ui.painter().rect_filled(bar,2,if remaining.is_some() {design::SEPARATOR_COLOR} else {MUTED.gamma_multiply(0.45)});
    if let Some(percent)=remaining {
        let fill=egui::Rect::from_min_size(bar.min,egui::vec2(bar.width()*percent as f32/100.0,bar.height()));
        ui.painter().rect_filled(fill,2,color);
    }
    if let Some(time_remaining)=time_remaining {
        let x=bar.left()+bar.width()*time_remaining as f32;
        ui.painter().line_segment([
            egui::pos2(x,bar.center().y-5.0),egui::pos2(x,bar.center().y+5.0),
        ],egui::Stroke::new(1.5_f32,ui.visuals().text_color()));
    }
    let details=tooltip(value,online,now).section(crate::tr!("Fehler"), error.unwrap_or_default());
    response.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Label,true,details.plain_text()));
    details.show(response);
    #[cfg(test)]
    ui.ctx().data_mut(|data|data.insert_temp(egui::Id::new(("test-provider-bar",&value.access_id)),(bar,remaining,color)));
}

pub(crate) fn menu(ui: &mut egui::Ui, app: &App) {
    ui.add_space(16.0);
    ui.separator();
    ui.add_space(10.0);
    if !app.settings.sidebar_collapsed { ui.colored_label(MUTED,"AI PROVIDER"); }
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    let rows=menu_rows(app);
    for (index, value) in rows.iter().enumerate() {
        if app.settings.sidebar_collapsed {
            compact_row(ui, value, app.online, now, app.ai_providers.error.as_deref(), index);
        } else { row(ui,value,app.online,now,app.ai_providers.error.as_deref()); }
    }
    if rows.is_empty() {
        let label=if !app.online {crate::tr!("Keine Verbindung zur Factory.")}
        else if app.ai_providers.polled.is_none() {
            crate::tr!("Provider werden geladen …")
        } else if app.ai_providers.error.is_some() {
            crate::tr!("Provider konnten nicht geladen werden. Wird automatisch erneut versucht.")
        } else {crate::tr!("Keine aktiven Provider")};
        if app.settings.sidebar_collapsed {
            design::navigation_icon(ui, egui_phosphor::regular::CLOUD, "AI Provider", false, &[], None, label);
        } else { egui::Frame::NONE.inner_margin(egui::Margin {left:14,right:14,top:0,bottom:0}).show(ui,|ui| {
            let response=ui.label(egui::RichText::new(label).color(MUTED).small());
            if let Some(error)=&app.ai_providers.error {response.on_hover_text(error);}
        }); }
    }
}

fn compact_row(ui: &mut egui::Ui, value: &ProviderUsage, online: bool, now: u64, error: Option<&str>, index: usize) {
    // Unlike the historical account-summary row, the rail covers every known
    // limit window, including model-specific ones. Expired windows are unknown.
    let binding = online.then_some(value).filter(|value| value.issue.is_none())
        .and_then(|value| value.windows.iter().filter(|window|
            window.remaining_percent.is_finite()
                && window.resets_unix_ms.is_none_or(|reset| reset > now))
            .min_by(|a, b| a.remaining_percent.total_cmp(&b.remaining_percent)));
    let remaining = binding.map(|window| window.remaining_percent.clamp(0.0, 100.0));
    let usage = remaining.map(|percent| (100.0 - percent).clamp(0.0, 100.0));
    let provider_name = provider(value).unwrap_or(&value.provider_id);
    let abbreviation = match provider_name {
        name if name.contains("Claude") || name.contains("Anthropic") => "CL".to_owned(),
        name if name.contains("OpenAI") => "OA".to_owned(),
        name if name.contains("Google") || name.contains("Gemini") => "GE".to_owned(),
        name if name.contains("GitHub") => "GH".to_owned(),
        name => name.chars().filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase(),
    };
    // The catalog index also distinguishes multiple accounts of one provider.
    let label = format!("{abbreviation}{number}", number = index + 1);
    let details = tooltip(value, online, now).section(crate::tr!("Fehler"), error.unwrap_or_default());
    let description = details.plain_text();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::click());
    if response.hovered() || response.has_focus() { ui.painter().rect_filled(rect, 5, design::HOVER_FILL); }
    ui.painter().text(rect.center() - egui::vec2(0.0, 5.0), egui::Align2::CENTER_CENTER,
        label, egui::FontId::proportional(12.0), ui.visuals().text_color());
    let bar = egui::Rect::from_min_size(rect.left_bottom() + egui::vec2(5.0, -9.0), egui::vec2(34.0, 3.0));
    ui.painter().rect_filled(bar, 1, design::SEPARATOR_COLOR);
    if let Some(percent) = usage {
        ui.painter().rect_filled(egui::Rect::from_min_size(bar.min,
            egui::vec2(bar.width() * percent as f32 / 100.0, bar.height())), 1,
            bar_color(remaining, binding.and_then(|window| window.resets_unix_ms
                .filter(|_| window.duration_seconds > 0).map(|reset|
                    (reset.saturating_sub(now) as f64 / (window.duration_seconds as f64 * 1000.0)).clamp(0.0, 1.0)))));
    } else {
        // Missing data is an explicitly marked unknown, not a zero-filled meter.
        ui.painter().text(bar.center(), egui::Align2::CENTER_CENTER, "—",
            egui::FontId::proportional(10.0), MUTED);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &description));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if usage.is_none() {
        response.on_hover_text(crate::tr!("Auslastung nicht verfügbar"))
    } else { response };
    let response = details.show(response);
    design::rail_popup(&response).show(|ui| {
        egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 32.0).max(0.0)).show(ui, |ui| {
            row(ui, value, online, now, error);
            ui.label(&description);
        });
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-rail-provider-panel", &value.access_id)), ui.min_rect()));
    });
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-rail-provider", &value.access_id)), (rect, bar, usage, description)));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sidebar_rail_provider_uses_highest_known_usage_and_opens_cached_details() {
        use factory_protocol::provider_usage::UsageWindow;
        let ctx = egui::Context::default();
        let mut value = ProviderUsage { access_id: "account".into(), provider_id: "openai".into(),
            name: "Work account".into(), windows: vec![
                UsageWindow { scope: None, duration_seconds: 18_000, remaining_percent: 70.0, resets_unix_ms: Some(999_999) },
                UsageWindow { scope: Some("model".into()), duration_seconds: 604_800, remaining_percent: 12.0, resets_unix_ms: Some(888_888) },
                UsageWindow { scope: None, duration_seconds: 60, remaining_percent: 0.0, resets_unix_ms: Some(50) },
            ], ..Default::default() };
        let draw = |value: &ProviderUsage, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 360.0))),
            events, ..Default::default()
        }, |ctx| {
            egui::SidePanel::left("rail").exact_width(56.0).show(ctx, |ui| compact_row(ui, value, true, 100, None, 0));
        });
        let data = || ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect, Option<f64>, String)>(
            egui::Id::new(("test-rail-provider", "account")))).unwrap();
        let _ = draw(&value, vec![]);
        let (target, bar, usage, tooltip) = data();
        assert_eq!(usage, Some(88.0));
        assert!(target.contains_rect(bar));
        assert!(tooltip.contains("model"));
        assert!(tooltip.contains("12 %"));
        assert!(tooltip.contains(&timestamp(888_888)));
        assert!(tooltip.contains(&timestamp(999_999)));
        let _ = draw(&value, crate::tests::click_events(target.center()));
        let _ = draw(&value, vec![]);
        let panel = ctx.data(|d| d.get_temp::<egui::Rect>(
            egui::Id::new(("test-rail-provider-panel", "account")))).unwrap();
        assert!(panel.left() >= 56.0);
        assert!(ctx.content_rect().contains_rect(panel));
        let (_, remaining, _) = ctx.data(|d| d.get_temp::<(egui::Rect, Option<f64>, egui::Color32)>(
            egui::Id::new(("test-provider-bar", "account")))).unwrap();
        assert_eq!(remaining, None, "Historical details retain expired-window semantics");
        value.windows.clear();
        let _ = draw(&value, vec![]);
        assert_eq!(data().2, None);
        value.issue = Some(UsageIssue::RequestFailed);
        let _ = draw(&value, vec![]);
        assert_eq!(data().2, None);
    }

    #[test]
    fn sidebar_rail_details_and_width_changes_never_invalidate_the_shared_poll() {
        let mut app = crate::tests::fixture();
        app.ai_providers.loading = false;
        app.ai_providers.polled = Some(Instant::now());
        app.ai_providers.request = 71;
        app.ai_providers.rows = vec![ProviderUsage { access_id: "account".into(),
            provider_id: "openai".into(), name: "Work".into(), ..Default::default() }];
        let ctx = egui::Context::default();
        for collapsed in [true, false, true] {
            app.settings.sidebar_collapsed = collapsed;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| menu(ui, &app));
            });
            assert_eq!(app.ai_providers.request, 71);
            assert!(!app.ai_providers.loading);
            assert!(app.ai_providers.polled.is_some());
            assert_eq!(app.ai_providers.rows.len(), 1);
        }
    }
    #[test]
    fn refreshing_an_empty_catalog_does_not_alternate_loading_and_empty_labels() {
        let mut app=crate::tests::fixture();
        app.models=Default::default();
        app.ai_providers.polled=Some(Instant::now());
        let ctx=egui::Context::default();
        let mut labels=Vec::new();
        for loading in [false,true,false,true] {
            app.ai_providers.loading=loading;
            let output=ctx.run(egui::RawInput::default(),|ctx| {
                egui::CentralPanel::default().show(ctx,|ui|menu(ui,&app));
            });
            let text=output.shapes.iter().filter_map(|shape|match &shape.shape {
                egui::Shape::Text(text)=>Some(text.galley.text().to_owned()),_=>None,
            }).collect::<Vec<_>>();
            if labels.is_empty() {labels=text;} else {assert_eq!(text,labels);}
        }
        assert!(labels.iter().any(|label|label==crate::tr!("Keine aktiven Provider")));
    }

    #[test]
    fn quota_color_compares_remaining_time_using_percentage_points() {
        for (remaining,time,color) in [
            (50.01,0.5,GREEN),(50.0,0.5,GREEN),(49.99,0.5,ORANGE),
            (30.0,0.5,ORANGE),(10.0,0.5,ORANGE),(9.99,0.5,RED),
            (60.0,1.0,ORANGE),(59.99,1.0,RED),(5.0,0.04,GREEN),
            (0.0,0.2,ORANGE),
        ] {
            assert_eq!(bar_color(Some(remaining),Some(time)),color);
        }
        assert_eq!(bar_color(None,Some(0.5)),MUTED);
        for (remaining,color) in [(0.0,RED),(5.0,RED),(20.0,AMBER),(20.01,GREEN)] {
            assert_eq!(bar_color(Some(remaining),None),color);
        }
    }

    #[test]
    fn row_names_the_provider_behind_the_access() {
        use factory_protocol::models::{CLAUDE_AGENT_ACCESS, COPILOT_ACCESS_PREFIX, KeyModelProvider};
        let draw=|value:&ProviderUsage,width:f32|{
            let ctx=egui::Context::default();
            let output=ctx.run(egui::RawInput::default(),|ctx| {
                egui::CentralPanel::default().show(ctx,|ui| {
                    ui.allocate_ui(egui::vec2(width,60.0),|ui|row(ui,value,true,100,None));
                });
            });
            output.shapes.into_iter().filter_map(|shape|match shape.shape {
                egui::Shape::Text(text)=>Some(text),
                _=>None,
            }).collect::<Vec<_>>()
        };
        let text=|value:&ProviderUsage|{
            let shapes=draw(value,300.0);
            let mut job=(*shapes.iter().find(|text|text.galley.job.text==value.name).unwrap().galley.job).clone();
            if let Some(label)=shapes.iter().find(|text|text.galley.job.text!=value.name && text.galley.job.text!="—") {
                job.append(&format!("  {}",label.galley.job.text),0.0,label.galley.job.sections[0].format.clone());
            }
            job
        };
        let usage=|access_id:&str,provider_id:&str,name:&str|ProviderUsage {access_id:access_id.into(),
            provider_id:provider_id.into(),name:name.into(),..Default::default()};
        let claude=usage(CLAUDE_AGENT_ACCESS,CLAUDE_AGENT_ACCESS,"Test");
        let job=text(&claude);
        assert_eq!(job.text,"Test  Claude Agent (OpenCode)");
        assert_eq!(job.sections[1].format.color,MUTED);
        assert_eq!(job.sections[1].format.font_id.size,9.0);
        assert!(tooltip(&claude,true,100).plain_text().starts_with("Test\nClaude Agent (OpenCode)\n"));
        let legacy=usage("factory-test","openai","Work");
        assert_eq!(text(&legacy).text,"Work  OpenAI (ChatGPT)");
        assert!(tooltip(&legacy,true,100).plain_text().starts_with("Work\nOpenAI (ChatGPT)\n"));
        let fallback=format!("factory-openai-{}",factory_core::RequestId::new());
        assert_eq!(text(&usage(&fallback,&fallback,"Work")).text,"Work  OpenAI (ChatGPT)");
        let copilot=format!("{COPILOT_ACCESS_PREFIX}{}",factory_core::RequestId::new());
        assert_eq!(text(&usage(&copilot,"github-copilot","Work")).text,"Work  GitHub Copilot");
        for key in KeyModelProvider::ALL {
            assert_eq!(text(&usage(&key.new_access_id(),"openai","Work")).text,format!("Work  {}",key.label()));
        }
        let free=usage(factory_protocol::models::OPENCODE_FREE_ACCESS,"","Work");
        assert_eq!(text(&free).text,format!("Work  {}",crate::tr!("OpenCode (kostenlos)")));
        let gemini=KeyModelProvider::Gemini.new_access_id();
        for (access,name) in [(CLAUDE_AGENT_ACCESS,"Claude"),(&gemini,"AI")] {
            assert!(text(&usage(access,"",name)).text.len()>name.len(),"{name} must keep its provider label");
        }
        for name in ["OpenAI (ChatGPT)","OpenAI"," OpenAI ","My OpenAI (ChatGPT)"] {
            assert_eq!(text(&usage("factory-test","openai",name)).text,name);
        }
        assert_eq!(text(&usage(CLAUDE_AGENT_ACCESS,"","claude agent")).text,"claude agent");
        assert_eq!(text(&usage("custom","custom","Mine")).text,"Mine");
        assert!(tooltip(&usage("custom","custom","Mine"),false,100).plain_text().starts_with("Mine\ncustom\n"));
        assert_eq!(text(&usage("factory-google-invalid","","Mine")).text,"Mine");
        let mut narrow=usage(CLAUDE_AGENT_ACCESS,CLAUDE_AGENT_ACCESS,"Test");
        narrow.windows=vec![factory_protocol::provider_usage::UsageWindow {scope:None,duration_seconds:18000,
            remaining_percent:83.0,resets_unix_ms:Some(100+111*60_000)}];
        let shapes=draw(&narrow,140.0);
        let name=shapes.iter().find(|text|text.galley.job.text.starts_with("Test")).unwrap();
        let reset=shapes.iter().find(|text|text.galley.job.text=="1h 51m").unwrap();
        assert_eq!(name.galley.rows.len(),1);
        assert_eq!(name.galley.job.text,"Test");
        let provider=shapes.iter().find(|text|text.galley.job.text=="Claude Agent (OpenCode)").unwrap();
        assert!(provider.pos.y>name.pos.y);
        assert!(provider.galley.rows.len()>1);
        assert!(provider.pos.x+provider.galley.size().x<=reset.pos.x-9.0);
        assert_eq!(provider.pos.y,reset.pos.y);
    }
    #[test]
    fn wrapped_provider_stays_with_its_bar_and_separate_from_next_provider() {
        let value=ProviderUsage {access_id:"claude-agent".into(),name:"Claude Local".into(),
            windows:vec![factory_protocol::provider_usage::UsageWindow {scope:None,duration_seconds:18000,
                remaining_percent:83.0,resets_unix_ms:Some(100+111*60_000)}],..Default::default()};
        for width in [168.0,264.0] {
            let ctx=egui::Context::default();
            let output=ctx.run(egui::RawInput::default(),|ctx| {
                egui::CentralPanel::default().show(ctx,|ui| {
                    ui.set_width(width);
                    row(ui,&value,true,100,None);
                    row(ui,&ProviderUsage {access_id:"next".into(),name:"Next Provider".into(),..Default::default()},true,100,None);
                });
            });
            let text=|label:&str|output.shapes.iter().find_map(|shape|match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text==label=>Some(text),
                _=>None,
            }).unwrap();
            let provider=text("Claude Agent (OpenCode)");
            let reset=text("1h 51m");
            let next=text("Next Provider");
            let bar=ctx.data(|data|data.get_temp::<(egui::Rect,Option<f64>,egui::Color32)>(
                egui::Id::new(("test-provider-bar","claude-agent"))).unwrap()).0;
            assert!((provider.pos.y-reset.pos.y).abs()<0.1);
            assert!(provider.pos.x+provider.galley.size().x+9.0<=reset.pos.x);
            assert!(!provider.galley.rows.iter().flat_map(|row|&row.glyphs).any(|glyph|glyph.chr=='…'));
            let above=bar.top()-(provider.pos.y+provider.galley.size().y)
                .max(reset.pos.y+reset.galley.size().y);
            assert!((above-6.0).abs()<0.1);
            assert!(next.pos.y-bar.bottom()>above+10.0);
        }
    }
    #[test]
    fn time_marker_decreases_with_remaining_time_and_is_hidden_offline() {
        let value=ProviderUsage {windows:vec![
            factory_protocol::provider_usage::UsageWindow {scope:None,duration_seconds:604800,
                remaining_percent:80.0,resets_unix_ms:Some(604800000)}],..Default::default()};
        for (online,now,fraction) in [
            (true,0,1.0),(true,151200000,0.75),(true,302400000,0.5),
            (true,453600000,0.25),(false,302400000,0.5),
        ] {
            let ctx=egui::Context::default();
            let output=ctx.run(egui::RawInput::default(),|ctx| {
                egui::CentralPanel::default().show(ctx,|ui| {
                    row(ui,&value,online,now,None);
                });
            });
            let bar=ctx.data(|data|data.get_temp::<(egui::Rect,Option<f64>,egui::Color32)>(
                egui::Id::new(("test-provider-bar",""))).unwrap()).0;
            let marker=output.shapes.iter().find_map(|shape|match &shape.shape {
                egui::Shape::LineSegment {points,..}
                    if (points[0].x-points[1].x).abs()<0.01
                        && (points[1].y-points[0].y-10.0).abs()<0.01=>Some(points),
                _=>None,
            });
            assert_eq!(marker.is_some(),online);
            if let Some(points)=marker {
                assert!((points[0].x-(bar.left()+bar.width()*fraction)).abs()<0.01);
                assert_eq!(points[0].y,bar.center().y-5.0);
                assert_eq!(points[1].y,bar.center().y+5.0);
            }
        }
    }
    #[test]
    fn countdown_is_dimmed_on_second_line_and_right_aligned_with_percentage() {
        let value=ProviderUsage {name:"OpenAI Sub".into(),windows:vec![
            factory_protocol::provider_usage::UsageWindow {scope:None,duration_seconds:604800,
                remaining_percent:85.0,resets_unix_ms:Some(7740*60_000+100)}],..Default::default()};
        for width in [220.0,300.0] {
            let ctx=egui::Context::default();
            let output=ctx.run(egui::RawInput::default(),|ctx| {
                egui::CentralPanel::default().show(ctx,|ui| {
                    ui.set_width(width);
                    row(ui,&value,true,100,None);
                });
            });
            let text=|label:&str|output.shapes.iter().find_map(|shape|match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text==label=>Some(text),
                _=>None,
            }).unwrap();
            let name=text("OpenAI Sub");
            let reset=text("5d 9h");
            let percent=text("85 %");
            assert!(name.pos.x+name.galley.size().x<percent.pos.x);
            assert!(reset.pos.y>name.pos.y);
            assert!((reset.pos.x+reset.galley.size().x-percent.pos.x-percent.galley.size().x).abs()<0.1);
            assert_eq!(name.pos.y,percent.pos.y);
            assert_eq!(reset.galley.job.sections[0].format.color,MUTED.gamma_multiply(0.7));
            assert_eq!(reset.galley.job.sections[0].format.font_id.size,9.0);
            assert_eq!(name.galley.job.sections[0].format.font_id.size,13.0);
            assert_eq!(percent.galley.job.sections[0].format.font_id.size,12.0);
            assert_eq!(percent.galley.job.sections[0].format.color,MUTED);
        }
    }
    #[test]
    fn countdown_uses_binding_window_and_compact_units() {
        let now=100;
        let mut value=ProviderUsage {windows:vec![
            factory_protocol::provider_usage::UsageWindow {scope:None,duration_seconds:604800,
                remaining_percent:40.0,resets_unix_ms:None}],..Default::default()};
        assert_eq!(reset_countdown(&value,true,now),None);
        for (minutes,label) in [(7740,"5d 9h"),(1440,"1d 0h"),(1439,"23h 59m"),
            (60,"1h 0m"),(59,"59m"),(0,"<1m")] {
            value.windows[0].resets_unix_ms=Some(now+minutes*60_000+1);
            assert_eq!(reset_countdown(&value,true,now).as_deref(),Some(label));
            assert_eq!(reset_countdown(&value,false,now),None);
        }
        value.windows[0].resets_unix_ms=Some(now);
        assert_eq!(reset_countdown(&value,true,now),None);
        value.issue=Some(UsageIssue::RequestFailed);
        assert_eq!(reset_countdown(&value,true,now),None);
    }
    #[test]
    fn quota_bar_starts_without_an_empty_icon_column_and_offline_values_are_gray() {
        let ctx=egui::Context::default();
        let value=ProviderUsage {access_id:"account".into(),name:"ChatGPT".into(),
            windows:vec![factory_protocol::provider_usage::UsageWindow {scope:None,duration_seconds:18000,
                remaining_percent:40.0,resets_unix_ms:Some(10000)}],..Default::default()};
        for online in [true,false] {
            let _=ctx.run(egui::RawInput::default(),|ctx| {
                egui::CentralPanel::default().show(ctx,|ui| {
                    ui.set_width(220.0);
                    let width=ui.available_width();
                    let left=ui.cursor().left();
                    row(ui,&value,online,100,None);
                    let (bar,remaining,color)=ctx.data(|data|data.get_temp::<(egui::Rect,Option<f64>,egui::Color32)>(
                        egui::Id::new(("test-provider-bar","account"))).unwrap());
                    assert!((bar.left()-left-14.0).abs()<0.1);
                    assert!((bar.right()-(left+width-14.0)).abs()<0.1);
                    assert_eq!(remaining,online.then_some(40.0));
                    if !online {assert_eq!(color,MUTED);}
                });
            });
        }
        let missing=ProviderUsage {issue:Some(UsageIssue::NotReported),..value};
        assert!(tooltip(&missing,true,100).plain_text().contains("Restkontingent") ||
            tooltip(&missing,true,100).plain_text().contains("quota"));
    }
}
