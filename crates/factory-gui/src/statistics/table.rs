use super::*;

struct Row {
    section: &'static str,
    metric: &'static str,
    title: &'static str,
    heading: bool,
    help: &'static str,
}

fn rows() -> Vec<Row> {
    let tokens = crate::tr!("Gesamte gemeldete Tokens einschließlich Reasoning und Cache-Schreibvorgängen; nur gelesener Cache wird separat ausgewiesen.");
    let total = crate::tr!("Eine überschneidungsfreie Gesamtzeit ist in den vorhandenen Daten nicht enthalten. Aktiv- und Wartezeiten dürfen nicht einfach addiert werden.");
    let sum = crate::tr!("Summierte beobachtete Dauer einschließlich paralleler Aufrufe; keine Modellrechenzeit. Nicht zur Gesamtzeit addieren.");
    let net = crate::tr!("Nettoänderungen gegenüber dem ersten erfassten Dateiinhalt, nicht kumuliertes Bearbeitungsvolumen.");
    let missing = crate::tr!("– bedeutet: kein Messwert vorhanden. 0 ist ein gemessener Nullwert.");
    vec![
        Row {
            section: "tokens",
            metric: "total",
            title: crate::tr!("Tokens gesamt"),
            heading: true,
            help: tokens,
        },
        Row {
            section: "tokens",
            metric: "input",
            title: crate::tr!("Input"),
            heading: false,
            help: missing,
        },
        Row {
            section: "tokens",
            metric: "output",
            title: crate::tr!("Output"),
            heading: false,
            help: crate::tr!("Sichtbare Output-Tokens ohne Reasoning."),
        },
        Row {
            section: "tokens",
            metric: "cache_read",
            title: crate::tr!("Cache gelesen"),
            heading: false,
            help: missing,
        },
        Row {
            section: "time",
            metric: "",
            title: crate::tr!("Zeit gesamt"),
            heading: true,
            help: total,
        },
        Row {
            section: "time",
            metric: "llm_sum_ms",
            title: crate::tr!("LLM"),
            heading: false,
            help: sum,
        },
        Row {
            section: "time",
            metric: "tool_sum_ms",
            title: crate::tr!("Tools"),
            heading: false,
            help: sum,
        },
        Row {
            section: "time",
            metric: "user_wait_ms",
            title: crate::tr!("Warten auf Nutzer"),
            heading: false,
            help: crate::tr!("Erfasste Wartezeit; parallele Intervalle innerhalb dieser Kategorie zählen einmal."),
        },
        Row {
            section: "time",
            metric: "infrastructure_wait_ms",
            title: crate::tr!("Warten auf Infrastruktur"),
            heading: false,
            help: crate::tr!("Erfasste Start- und Abschlusswartezeit; parallele Intervalle innerhalb dieser Kategorie zählen einmal."),
        },
        Row {
            section: "files",
            metric: "",
            title: crate::tr!("Änderungen"),
            heading: true,
            help: net,
        },
        Row {
            section: "files",
            metric: "net_added",
            title: crate::tr!("Hinzugefügte Zeilen"),
            heading: false,
            help: net,
        },
        Row {
            section: "files",
            metric: "net_removed",
            title: crate::tr!("Entfernte Zeilen"),
            heading: false,
            help: net,
        },
        Row {
            section: "tools",
            metric: "calls",
            title: crate::tr!("Tool-Aufrufe gesamt"),
            heading: true,
            help: crate::tr!("Alle erfassten Tool-Aufrufe, einschließlich abgebrochener Aufrufe."),
        },
        Row {
            section: "tools",
            metric: "succeeded",
            title: crate::tr!("Erfolgreich"),
            heading: false,
            help: missing,
        },
        Row {
            section: "tools",
            metric: "failed",
            title: crate::tr!("Fehlerhaft"),
            heading: false,
            help: missing,
        },
        Row {
            section: "workflow",
            metric: "",
            title: crate::tr!("Ablauf"),
            heading: true,
            help: missing,
        },
        Row {
            section: "workflow",
            metric: "implementation_rounds",
            title: crate::tr!("Implementierungsrunden"),
            heading: false,
            help: crate::tr!("Abgeschlossene Implementierungsrunden; Fortsetzungen zählen nicht zusätzlich."),
        },
        Row {
            section: "workflow",
            metric: "review_steps",
            title: crate::tr!("Reviewrunden"),
            heading: false,
            help: crate::tr!("Erfasste abgeschlossene Reviewschritte, keine Anzahl von Agent-Starts."),
        },
        Row {
            section: "workflow",
            metric: "",
            title: crate::tr!("Prompts"),
            heading: true,
            help: missing,
        },
        Row {
            section: "workflow",
            metric: "user_prompts",
            title: crate::tr!("Nutzerprompts"),
            heading: false,
            help: missing,
        },
        Row {
            section: "workflow",
            metric: "factory_prompts",
            title: crate::tr!("Factory-Prompts"),
            heading: false,
            help: missing,
        },
    ]
}

fn value(statistics: &Statistics, row: &Row) -> String {
    if row.metric.is_empty() {
        return if row.section == "time" { "–" } else { "" }.into();
    }
    let raw = statistics
        .rows
        .iter()
        .find(|r| r.section == row.section && r.metric == row.metric && r.dimension.is_empty())
        .and_then(|r| r.value.as_deref());
    format_value(
        raw,
        row.section == "time",
        match row.metric {
            "net_added" => "+",
            "net_removed" => "−",
            _ => "",
        },
    )
}

fn format_value(raw: Option<&str>, duration: bool, sign: &str) -> String {
    let Some(raw) = raw.filter(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit())) else {
        return "–".into();
    };
    if duration {
        let Ok(ms) = raw.parse::<u128>() else {
            return "–".into();
        };
        let seconds = ms / 1000;
        return format!(
            "{:02}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        );
    }
    let separator = if crate::i18n::is_german() { '.' } else { ',' };
    let mut result = sign.to_owned();
    for (index, ch) in raw.chars().enumerate() {
        if index > 0 && (raw.len() - index).is_multiple_of(3) {
            result.push(separator);
        }
        result.push(ch);
    }
    result
}

pub(super) fn show(ui: &mut egui::Ui, statistics: &Statistics) {
    ui.spacing_mut().item_spacing.y = 3.0;
    for (index, row) in rows().iter().enumerate() {
        if row.heading && index > 0 {
            ui.separator();
        }
        let value = value(statistics, row);
        ui.columns(2, |columns| {
            let title = if row.heading {
                row.title.into()
            } else {
                format!("  {}", row.title)
            };
            let title = egui::RichText::new(title);
            columns[0]
                .add(egui::Label::new(if row.heading { title.strong() } else { title }).wrap())
                .on_hover_text(row.help);
            columns[1].with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                let mut text = egui::RichText::new(value);
                if row.heading {
                    text = text.strong();
                }
                if row.metric == "net_added" {
                    text = text.color(crate::app::GREEN);
                }
                if row.metric == "net_removed" {
                    text = text.color(crate::app::RED);
                }
                ui.add(egui::Label::new(text).wrap())
                    .on_hover_text(row.help);
            });
        });
    }
}

#[cfg(test)]
#[path = "../../tests/unit/statistics/table.rs"]
mod tests;
