use egui::Color32;
use factory_protocol::directs::{ChatCheckoutPhase, ChatCheckoutStatus};

pub(crate) fn label(status: &ChatCheckoutStatus) -> (String, Color32) {
    let (text, color, icon) = match status.state {
        ChatCheckoutPhase::Running => (
            crate::tr!("Synchronisierung läuft").to_string(),
            crate::app::BLUE,
            egui_phosphor::regular::ARROWS_CLOCKWISE,
        ),
        ChatCheckoutPhase::Available => (
            crate::tr!("Lokal verfügbar").to_string(),
            crate::app::GREEN,
            egui_phosphor::regular::CHECK_CIRCLE,
        ),
        ChatCheckoutPhase::Failed => (
            crate::tr!(
                "Synchronisierung fehlgeschlagen – {}",
                status.error.as_deref().unwrap_or_default()
            )
            .to_string(),
            crate::app::RED,
            egui_phosphor::regular::WARNING_CIRCLE,
        ),
    };
    (format!("{icon} {text}"), color)
}

#[cfg(test)]
#[path = "../tests/unit/chat_sync_view_tests.rs"]
mod tests;
