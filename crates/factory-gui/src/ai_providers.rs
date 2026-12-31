use crate::{
    app::{App, AMBER, GREEN, MUTED, RED},
    design,
};
use factory_protocol::provider_usage::{ProviderUsage, UsageIssue};
use std::time::{Duration, Instant};

const ORANGE: egui::Color32 = egui::Color32::from_rgb(244, 145, 54);

fn bar_color(remaining: Option<f64>, time_remaining: Option<f64>) -> egui::Color32 {
    let Some(percent) = remaining else {
        return MUTED;
    };
    if let Some(time) = time_remaining {
        let deficit = time * 100.0 - percent;
        if deficit > 40.0 {
            RED
        } else if deficit > 0.0 {
            ORANGE
        } else {
            GREEN
        }
    } else {
        // Keep absolute quota warnings when the provider supplies no reset time.
        if percent <= 5.0 {
            RED
        } else if percent <= 20.0 {
            AMBER
        } else {
            GREEN
        }
    }
}

#[derive(Default)]
pub(crate) struct State {
    scope: Option<(u64, factory_core::BootId)>,
    polled: Option<Instant>,
    rows: Vec<ProviderUsage>,
    error: Option<String>,
}

pub(crate) fn receive(
    app: &mut App,
    boot: factory_core::BootId,
    result: Result<Vec<ProviderUsage>, crate::backend::Failure>,
) {
    let scope = Some((app.backend.generation, boot));
    let state = &mut app.ai_providers;
    if state.scope != scope {
        *state = State {
            scope,
            ..Default::default()
        };
    }
    state.polled = Some(Instant::now());
    match result {
        Ok(rows) => {
            state.rows = rows;
            state.error = None;
        }
        Err(error) => {
            state.error = Some(error.message);
        }
    }
}

fn menu_rows(app: &App) -> Vec<ProviderUsage> {
    let mut rows = app
        .ai_providers
        .rows
        .iter()
        .filter(|row| {
            app.models.factory.value.as_ref().is_none_or(|settings| {
                settings
                    .accesses
                    .iter()
                    .any(|access| access.id == row.access_id)
            }) && app
                .models
                .access_state(&row.access_id)
                .is_none_or(|status| matches!(status, "ready" | "local_only" | "checking"))
        })
        .cloned()
        .collect::<Vec<_>>();
    // The existing connected-access catalog is authoritative even when the
    // independent quota endpoint fails, is missing on an older server, or
    // returns no quota row. Do not equate missing quota data with no providers.
    for access in app.models.ready_catalog() {
        if let Some(row) = rows.iter_mut().find(|row| row.access_id == access.id) {
            row.name = access.name;
        } else {
            rows.push(ProviderUsage {
                provider_id: access.id.clone(),
                access_id: access.id,
                name: access.name,
                issue: app
                    .ai_providers
                    .error
                    .as_ref()
                    .map(|_| UsageIssue::RequestFailed),
                ..Default::default()
            });
        }
    }
    rows
}

pub(crate) fn timestamp(ms: u64) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|date| {
            date.with_timezone(&chrono::Local)
                .format("%d.%m. %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
}

pub(crate) fn sample<'a>(app: &'a App, alias: &str) -> Option<&'a ProviderUsage> {
    let scope = app
        .snapshot
        .as_ref()
        .map(|snapshot| (app.backend.generation, snapshot.boot_id));
    (scope.is_some() && app.ai_providers.scope == scope)
        .then(|| {
            app.ai_providers
                .rows
                .iter()
                .find(|row| row.access_id == alias)
        })
        .flatten()
}

pub(crate) fn query_error(app: &App) -> Option<&str> {
    let scope = app
        .snapshot
        .as_ref()
        .map(|snapshot| (app.backend.generation, snapshot.boot_id));
    (scope.is_some() && app.ai_providers.scope == scope)
        .then(|| app.ai_providers.error.as_deref())
        .flatten()
}

/// An explicit configuration change invalidates only its old display data.
/// The existing shared poller supplies the next result, not a dialog-specific query.
pub(crate) fn invalidate(app: &mut App, alias: &str) {
    app.backend.invalidate_provider_usage(alias);
}

pub(crate) fn issue_text(issue: UsageIssue, provider: &str) -> &'static str {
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
    let mut lines = vec![
        row.name.clone(),
        provider(row).unwrap_or(&row.provider_id).to_owned(),
    ];
    if let Some(plan) = &row.plan {
        lines.push(format!("{}: {plan}", crate::tr!("Abo")));
    }
    if row.provider_id == "google" {
        lines.push(crate::tr!("Google-Cloud-Messstand, verzögert. Der Balken zeigt das knappste gemeldete Modellkontingent, kein gemeinsames Guthaben.").into());
    }
    if !online {
        lines.push(crate::tr!("Keine Verbindung zur Factory.").into());
    }
    let mut windows = Vec::new();
    for window in &row.windows {
        let period = if window.duration_seconds < 3600 {
            format!(
                "{} {}",
                window.duration_seconds as f64 / 60.0,
                crate::tr!("Minuten")
            )
        } else if window.duration_seconds >= 86400 {
            format!(
                "{} {}",
                window.duration_seconds as f64 / 86400.0,
                crate::tr!("Tage")
            )
        } else {
            format!(
                "{} {}",
                window.duration_seconds as f64 / 3600.0,
                crate::tr!("Stunden")
            )
        };
        let scope = window
            .scope
            .as_ref()
            .map(|scope| format!("{scope}: "))
            .unwrap_or_default();
        windows.push(format!(
            "{scope}{period}: {:.0} % {}",
            window.remaining_percent,
            crate::tr!("verbleibend")
        ));
        if let Some(reset) = window.resets_unix_ms {
            windows.push(format!(
                "{}: {}",
                crate::tr!("Zurücksetzung"),
                timestamp(reset)
            ));
        }
    }
    let mut status = Vec::new();
    if let Some(issue) = row.issue {
        status.push(issue_text(issue, &row.provider_id).into());
    } else if online && row.remaining_percent(now).is_none() {
        status.push(crate::tr!("Kontingent wird aktualisiert.").into());
    }
    if let Some(checked) = row.checked_unix_ms {
        status.push(format!(
            "{}: {}",
            crate::tr!("Aktualisiert"),
            timestamp(checked)
        ));
    }
    design::InfoTooltip::new(lines.remove(0), lines.join("\n"))
        .section(crate::tr!("Kontingent"), windows.join("\n"))
        .section(crate::tr!("Status"), status.join("\n"))
}

fn provider(row: &ProviderUsage) -> Option<&'static str> {
    crate::model_settings::provider_label(&row.access_id, &row.provider_id)
}

fn reset_countdown(value: &ProviderUsage, online: bool, now: u64) -> Option<String> {
    let reset = online.then(|| value.resets_unix_ms(now)).flatten()?;
    let minutes = reset.saturating_sub(now) / 60_000;
    Some(if minutes >= 1440 {
        format!("{}d {}h", minutes / 1440, minutes / 60 % 24)
    } else if minutes >= 60 {
        format!("{}h {}m", minutes / 60, minutes % 60)
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        "<1m".into()
    })
}

fn row(ui: &mut egui::Ui, value: &ProviderUsage, online: bool, now: u64, error: Option<&str>) {
    let remaining = online.then(|| value.remaining_percent(now)).flatten();
    let time_remaining = online.then(|| value.remaining_time_fraction(now)).flatten();
    let width = (ui.available_width() - 28.0).max(0.0);
    // No icon: start at the navigation's leading content edge, not its label column.
    let label = remaining.map_or_else(|| "—".into(), |percent| format!("{percent:.0} %"));
    let right = ui
        .painter()
        .layout_no_wrap(label, egui::FontId::proportional(12.0), MUTED);
    let reset_color = MUTED.gamma_multiply(0.7);
    let secondary_font = egui::FontId::proportional(9.0);
    let reset = reset_countdown(value, online, now).map(|label| {
        ui.painter()
            .layout_no_wrap(label, secondary_font.clone(), reset_color)
    });
    let name = ui.painter().layout(
        value.name.clone(),
        egui::FontId::proportional(13.0),
        ui.visuals().text_color(),
        (width - right.size().x - 12.0).max(0.0),
    );
    let provider = provider(value)
        .filter(|provider| {
            let (provider, name) = (provider.to_lowercase(), value.name.to_lowercase());
            // Partial names such as "Claude" must keep the distinguishing label.
            !name.contains(&provider) && provider.split(" (").next() != Some(name.trim())
        })
        .map(|label| {
            ui.painter().layout(
                label.into(),
                secondary_font,
                MUTED,
                (width - reset.as_ref().map_or(0.0, |text| text.size().x + 10.0)).max(0.0),
            )
        });
    let second_top = 4.0 + name.size().y.max(right.size().y) + 2.0;
    let second_height = provider
        .as_ref()
        .map_or(0.0, |text| text.size().y)
        .max(reset.as_ref().map_or(0.0, |text| text.size().y));
    let bar_top = second_top + second_height + 6.0;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width + 28.0, bar_top + 4.0 + 16.0),
        egui::Sense::hover(),
    );
    let rect = egui::Rect::from_min_max(
        rect.min + egui::vec2(14.0, 0.0),
        rect.max - egui::vec2(14.0, 0.0),
    );
    ui.painter().galley(
        rect.left_top() + egui::vec2(0.0, 4.0),
        name,
        ui.visuals().text_color(),
    );
    if let Some(provider) = provider {
        ui.painter().galley(
            rect.left_top() + egui::vec2(0.0, second_top),
            provider,
            MUTED,
        );
    }
    if let Some(reset) = reset {
        ui.painter().galley(
            egui::pos2(rect.right() - reset.size().x, rect.top() + second_top),
            reset,
            reset_color,
        );
        ui.ctx().request_repaint_after(Duration::from_secs(30));
    }
    ui.painter().galley(
        egui::pos2(rect.right() - right.size().x, rect.top() + 4.0),
        right,
        MUTED,
    );
    let bar = egui::Rect::from_min_size(
        egui::pos2(rect.left(), rect.top() + bar_top),
        egui::vec2(rect.width(), 4.0),
    );
    paint_quota_bar(ui, bar, remaining, time_remaining, 2);
    let details =
        tooltip(value, online, now).section(crate::tr!("Fehler"), error.unwrap_or_default());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, true, details.plain_text())
    });
    details.show(response);
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new(("test-provider-bar", &value.access_id)),
            (bar, remaining, bar_color(remaining, time_remaining)),
        )
    });
}

fn paint_quota_bar(
    ui: &egui::Ui,
    bar: egui::Rect,
    remaining: Option<f64>,
    time_remaining: Option<f64>,
    radius: u8,
) {
    ui.painter().rect_filled(
        bar,
        radius,
        if remaining.is_some() {
            design::SEPARATOR_COLOR
        } else {
            MUTED.gamma_multiply(0.45)
        },
    );
    if let Some(percent) = remaining {
        let fill = egui::Rect::from_min_size(
            bar.min,
            egui::vec2(bar.width() * percent as f32 / 100.0, bar.height()),
        );
        ui.painter()
            .rect_filled(fill, radius, bar_color(remaining, time_remaining));
    }
    if let Some(time_remaining) = time_remaining {
        let x = bar.left() + bar.width() * time_remaining as f32;
        ui.painter().line_segment(
            [
                egui::pos2(x, bar.center().y - 5.0),
                egui::pos2(x, bar.center().y + 5.0),
            ],
            egui::Stroke::new(1.5_f32, ui.visuals().text_color()),
        );
    }
}

pub(crate) fn menu(ui: &mut egui::Ui, app: &App) {
    ui.add_space(16.0);
    ui.separator();
    ui.add_space(10.0);
    if !app.settings.sidebar_collapsed {
        ui.colored_label(MUTED, "AI PROVIDER");
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let rows = menu_rows(app);
    for (index, value) in rows.iter().enumerate() {
        if app.settings.sidebar_collapsed {
            compact_row(
                ui,
                value,
                app.online,
                now,
                app.ai_providers.error.as_deref(),
                index,
            );
        } else {
            row(
                ui,
                value,
                app.online,
                now,
                app.ai_providers.error.as_deref(),
            );
        }
    }
    if rows.is_empty() {
        let label = if !app.online {
            crate::tr!("Keine Verbindung zur Factory.")
        } else if app.ai_providers.polled.is_none() {
            crate::tr!("Provider werden geladen …")
        } else if app.ai_providers.error.is_some() {
            crate::tr!("Provider konnten nicht geladen werden. Wird automatisch erneut versucht.")
        } else {
            crate::tr!("Keine aktiven Provider")
        };
        if app.settings.sidebar_collapsed {
            design::navigation_icon(
                ui,
                egui_phosphor::regular::CLOUD,
                "AI Provider",
                false,
                &[],
                None,
                label,
            );
        } else {
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: 14,
                    right: 14,
                    top: 0,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    let response = ui.label(egui::RichText::new(label).color(MUTED).small());
                    if let Some(error) = &app.ai_providers.error {
                        response.on_hover_text(error);
                    }
                });
        }
    }
}

fn compact_row(
    ui: &mut egui::Ui,
    value: &ProviderUsage,
    online: bool,
    now: u64,
    error: Option<&str>,
    index: usize,
) {
    // Unlike the historical account-summary row, the rail covers every known
    // limit window, including model-specific ones. Expired windows are unknown.
    let binding = online
        .then_some(value)
        .filter(|value| {
            value
                .issue
                .is_none_or(|issue| issue == UsageIssue::RequestFailed)
        })
        .and_then(|value| {
            value
                .windows
                .iter()
                .filter(|window| {
                    window.remaining_percent.is_finite()
                        && window.resets_unix_ms.is_none_or(|reset| reset > now)
                })
                .min_by(|a, b| a.remaining_percent.total_cmp(&b.remaining_percent))
        });
    let remaining = binding.map(|window| window.remaining_percent.clamp(0.0, 100.0));
    let time_remaining = binding.and_then(|window| {
        window
            .resets_unix_ms
            .filter(|_| window.duration_seconds > 0)
            .map(|reset| {
                (reset.saturating_sub(now) as f64 / (window.duration_seconds as f64 * 1000.0))
                    .clamp(0.0, 1.0)
            })
    });
    let provider_name = provider(value).unwrap_or(&value.provider_id);
    let abbreviation = match provider_name {
        name if name.contains("Claude") || name.contains("Anthropic") => "CL".to_owned(),
        name if name.contains("OpenAI") => "OA".to_owned(),
        name if name.contains("Google") || name.contains("Gemini") => "GE".to_owned(),
        name if name.contains("GitHub") => "GH".to_owned(),
        name => name
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(2)
            .collect::<String>()
            .to_uppercase(),
    };
    // The catalog index also distinguishes multiple accounts of one provider.
    let label = format!("{abbreviation}{number}", number = index + 1);
    let details =
        tooltip(value, online, now).section(crate::tr!("Fehler"), error.unwrap_or_default());
    let description = details.plain_text();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::click());
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 5, design::HOVER_FILL);
    }
    ui.painter().text(
        rect.center() - egui::vec2(0.0, 5.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(12.0),
        ui.visuals().text_color(),
    );
    let bar = egui::Rect::from_min_size(
        rect.left_bottom() + egui::vec2(5.0, -9.0),
        egui::vec2(34.0, 3.0),
    );
    paint_quota_bar(ui, bar, remaining, time_remaining, 1);
    if remaining.is_none() {
        // Missing data is an explicitly marked unknown, not a zero-filled meter.
        ui.painter().text(
            bar.center(),
            egui::Align2::CENTER_CENTER,
            "—",
            egui::FontId::proportional(10.0),
            MUTED,
        );
    }
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &description));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if remaining.is_none() {
        response.on_hover_text(crate::tr!("Auslastung nicht verfügbar"))
    } else {
        response
    };
    let response = details.show(response);
    design::rail_popup(&response).show(|ui| {
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 32.0).max(0.0))
            .show(ui, |ui| {
                row(ui, value, online, now, error);
                ui.label(&description);
            });
        #[cfg(test)]
        ui.data_mut(|d| {
            d.insert_temp(
                egui::Id::new(("test-rail-provider-panel", &value.access_id)),
                ui.min_rect(),
            )
        });
    });
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(("test-rail-provider", &value.access_id)),
            (rect, bar, remaining, description),
        )
    });
}

#[cfg(test)]
#[path = "../tests/unit/ai_providers/tests.rs"]
mod tests;
