package dev.yoloforge.mobile

enum class AdministrationSection(val title: String, val group: String, val summary: String) {
    General("Allgemein", "ALLGEMEIN", "Projektinformationen und Repository"),
    Providers("Modell-Anbieter", "MODELLE", "Zugänge und verfügbare Modelle"),
    Models("Default-Modelle", "MODELLE", "Modelle und Reasoning je Agentenrolle"),
    Skills("Skills", "ERWEITERUNGEN", "Verfügbare Skills und Freigaben"),
    Mcps("MCPs", "ERWEITERUNGEN", "Server und Freigaben"),
    Values("Werte und Secrets", "KONFIGURATION", "Variablen, Zugangsdaten und Freigaben"),
    Limits("Limits", "KONFIGURATION", "Sessions und Token-Budget"),
    Supervisor("Supervisor", "KONFIGURATION", "Auswertungen und Intervall"),
    Devices("Geräte und Zugänge", "KONFIGURATION", "Aktive Zugänge verwalten"),
    Language("Sprache", "APP", "Auto, English oder Deutsch · nur auf diesem Gerät");

    companion object {
        val factory = listOf(Providers, Models, Skills, Mcps, Values, Devices, Language)
        val project = listOf(General, Models, Skills, Mcps, Values, Limits, Supervisor)
    }
}
