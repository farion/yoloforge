package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import dev.yoloforge.mobile.resources.*
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource

/** Only application-owned labels belong here. Never pass user content or server responses. */
@Composable
fun settingsLabel(label: String): String {
    val resource: StringResource =
        when (label) {
            "Factory-Einstellungen" -> Res.string.settings_factory
            "Projekt-Einstellungen" -> Res.string.settings_project
            "Allgemein",
            "ALLGEMEIN" -> Res.string.settings_general
            "Modell-Anbieter",
            "MODELL-ANBIETER" -> Res.string.settings_providers
            "Default-Modelle" -> Res.string.settings_defaults
            "Werte und Secrets" -> Res.string.settings_values
            "Limits" -> Res.string.settings_limits
            "Geräte und Zugänge" -> Res.string.settings_devices
            "Sprache" -> Res.string.settings_language
            "MODELLE" -> Res.string.settings_models
            "ERWEITERUNGEN" -> Res.string.settings_extensions
            "KONFIGURATION" -> Res.string.settings_configuration
            "Projektinformationen und Repository" -> Res.string.settings_general_help
            "Zugänge und verfügbare Modelle" -> Res.string.settings_providers_help
            "Modelle und Reasoning je Agentenrolle" -> Res.string.settings_defaults_help
            "Verfügbare Skills und Freigaben" -> Res.string.settings_skills_help
            "Server und Freigaben" -> Res.string.settings_mcps_help
            "Variablen, Zugangsdaten und Freigaben" -> Res.string.settings_values_help
            "Sessions und Token-Budget" -> Res.string.settings_limits_help
            "Auswertungen und Intervall" -> Res.string.settings_supervisor_help
            "Aktive Zugänge verwalten" -> Res.string.settings_devices_help
            "Auto, English oder Deutsch · nur auf diesem Gerät" -> Res.string.settings_language_help
            "Speichern" -> Res.string.settings_save
            "Wird gespeichert …" -> Res.string.settings_saving
            "Gespeichert." -> Res.string.settings_saved
            "Abbrechen" -> Res.string.settings_cancel
            "Bestätigen" -> Res.string.settings_confirm
            "Zurück" -> Res.string.settings_back
            "Erneut laden" -> Res.string.settings_reload
            "Name" -> Res.string.settings_name
            "Schlüssel" -> Res.string.settings_key
            "Beschreibung" -> Res.string.settings_description
            "API-Schlüssel" -> Res.string.settings_api_key
            "Server-URL" -> Res.string.settings_server_url
            "Modell" -> Res.string.settings_model
            "Standardmodell" -> Res.string.settings_default_model
            "Standard übernehmen" -> Res.string.settings_inherit
            "Modellstandard" -> Res.string.settings_model_default
            "Nicht konfiguriert" -> Res.string.settings_not_configured
            "Gleichzeitige Sessions" -> Res.string.settings_sessions
            "1 bis 16 gleichzeitige Sessions pro Projekt." -> Res.string.settings_sessions_help
            "Token-Budget",
            "TOKEN-BUDGET" -> Res.string.settings_budget
            "Unbegrenzt" -> Res.string.settings_unlimited
            "Arbeit" -> Res.string.settings_work
            "Orchestrierung" -> Res.string.settings_orchestration
            "Projektwissen" -> Res.string.settings_memory
            "Auswertungsbudget" -> Res.string.settings_evaluations
            "0 bis 100 Auswertungen" -> Res.string.settings_evaluations_help
            "Intervall in Sekunden" -> Res.string.settings_interval
            "30 bis 86400 Sekunden" -> Res.string.settings_interval_help
            "Projektüberwachung aktivieren" -> Res.string.settings_supervisor_toggle
            "FACTORY-MCPS FREIGEBEN" -> Res.string.settings_factory_mcps
            "MCPs sind optionale Zusatzwerkzeuge. Nicht erreichbare Server blockieren keine Aufträge." ->
                Res.string.settings_mcp_optional
            "Maximal acht MCPs pro Projekt." -> Res.string.settings_mcp_max
            "FACTORY-SKILLS" -> Res.string.settings_factory_skills
            "Skill importieren" -> Res.string.settings_skill_import
            "Skill-ID" -> Res.string.settings_skill_id
            "Skill-IDs" -> Res.string.settings_skill_ids
            "FACTORY-SKILLS FREIGEBEN" -> Res.string.settings_skill_grants
            "REPOSITORY-SKILLS" -> Res.string.settings_repo_skills
            "Absoluter Programmpfad auf dem Runner" -> Res.string.settings_program
            "Argumente" -> Res.string.settings_arguments
            "Alle Runner" -> Res.string.settings_all_runners
            "Schließt künftig registrierte Runner ein." -> Res.string.settings_all_runners_help
            "ZUGEORDNETE RUNNER" -> Res.string.settings_assigned_runners
            "Remote-MCP hinzufügen" -> Res.string.settings_remote_mcp
            "Lokalen MCP hinzufügen" -> Res.string.settings_local_mcp
            "HTTPS-Endpunkt" -> Res.string.settings_endpoint
            "Authentifizierung" -> Res.string.settings_auth
            "Authentifizierung ermitteln" -> Res.string.settings_auth_discover
            "Header-Name" -> Res.string.settings_header
            "Schlüssel als Bearer-Token senden" -> Res.string.settings_bearer_help
            "Schlüssel entfernen" -> Res.string.settings_key_remove
            "Gespeicherten Schlüssel beim Speichern löschen" -> Res.string.settings_key_remove_help
            "Autorisierungs-URL" -> Res.string.settings_authorization
            "Token-URL" -> Res.string.settings_token_url
            "Callback-URL" -> Res.string.settings_callback_url
            "Mit OAuth anmelden" -> Res.string.settings_sign_in
            "Erneut anmelden" -> Res.string.settings_sign_in_again
            "Anmeldung abbrechen" -> Res.string.settings_sign_in_cancel
            "Anmeldung abschließen" -> Res.string.settings_sign_in_complete
            "Anmeldung im Browser öffnen" -> Res.string.settings_sign_in_browser
            "Verbindung prüfen",
            "Gespeicherte Verbindung testen" -> Res.string.settings_test
            "Löschen" -> Res.string.settings_delete
            "Schließen" -> Res.string.settings_close
            "Leer lassen, um den gespeicherten Schlüssel zu behalten." ->
                Res.string.settings_secret_keep
            "Die Sprache wird nur auf diesem Gerät gespeichert. Auto verwendet Deutsch bei deutscher Systemsprache, sonst English." ->
                Res.string.settings_language_explanation
            "Gerätename" -> Res.string.settings_device_name
            "Berechtigung" -> Res.string.settings_permission
            "Zugang hinzufügen" -> Res.string.settings_new_access
            "AKTIVE GERÄTE UND ZUGÄNGE" -> Res.string.settings_active_devices
            "Modell-Anbieter hinzufügen" -> Res.string.settings_provider_add
            "Zugang entfernen" -> Res.string.settings_access_remove
            "Verbindung und Nutzung" -> Res.string.settings_usage
            "Cloud-Kontingentanzeige" -> Res.string.settings_cloud_usage
            "Bestätigungscode" -> Res.string.settings_confirmation_code
            "Projektname" -> Res.string.settings_project_name
            "Kürzel" -> Res.string.settings_project_key
            "Basisbranch" -> Res.string.settings_base_branch
            "Logs anderer Projekte und der Factory lesen" -> Res.string.settings_project_logs
            "Der Eintrag wurde auf der Factory geändert. Deine Eingaben bleiben erhalten." ->
                Res.string.settings_conflict_entry
            "Die Einstellungen wurden auf der Factory geändert. Deine Eingaben bleiben erhalten." ->
                Res.string.settings_conflict_document
            "Eigene Änderungen auf den neuen Stand anwenden" -> Res.string.settings_reapply
            "Factory-Stand übernehmen" -> Res.string.settings_adopt
            "Änderungen verwerfen?" -> Res.string.settings_discard_title
            "Ungespeicherte Eingaben werden entfernt." -> Res.string.settings_discard_message
            "Name des Projekts" -> Res.string.settings_project_name_hint
            "z. B. PROJ" -> Res.string.settings_project_key_hint
            "Projektname fehlt." -> Res.string.settings_project_name_required
            "1–10 Buchstaben oder Ziffern, beginnend mit einem Buchstaben." ->
                Res.string.settings_project_key_invalid
            "Repository fehlt." -> Res.string.settings_repository_required
            "Basisbranch fehlt." -> Res.string.settings_branch_required
            "Der Supervisor ist für dieses Projekt noch nicht eingerichtet." ->
                Res.string.settings_no_supervisor
            "Ein Argument pro Zeile, maximal 31 Argumente." -> Res.string.settings_arguments_help
            "Die URL muss vom Factory-Server erreichbar sein." -> Res.string.settings_endpoint_help
            "SKILL.md auswählen …" -> Res.string.settings_pick_skill_file
            "Skill-Verzeichnis auswählen …" -> Res.string.settings_pick_skill_directory
            "Neue Versionen behalten bestehende Projektfreigaben unverändert bei." ->
                Res.string.settings_skill_versions_help
            "Eine ID je Zeile aus .opencode/skills im Basisbranch des Projekts." ->
                Res.string.settings_repo_skills_help
            "Ganze Zahl ab 0; 0 erlaubt keine weiteren Tokens." ->
                Res.string.settings_token_number_help
            "Zugang erstellt. Der Schlüssel wird nur jetzt angezeigt." ->
                Res.string.settings_access_created
            "Zugangsschlüssel" -> Res.string.settings_access_key
            "Schlüssel anzeigen" -> Res.string.settings_key_show
            "Schlüssel verbergen" -> Res.string.settings_key_hide
            "Neue Zugänge erlauben die Verbindung mit dieser Factory. Schlüssel vertraulich behandeln." ->
                Res.string.settings_access_help
            "Wert" -> Res.string.settings_value
            "Werte" -> Res.string.settings_values_list
            "Wert hinzufügen" -> Res.string.settings_value_add
            "Secret hinzufügen" -> Res.string.settings_secret_add
            "Wert bearbeiten" -> Res.string.settings_value_edit
            "Secret bearbeiten" -> Res.string.settings_secret_edit
            "Einstellungen verlassen?" -> Res.string.settings_leave_title
            "Ungespeicherte Eingaben bleiben auf diesem Gerät im Arbeitsspeicher erhalten. Beim Trennen der Factory werden sie entfernt." ->
                Res.string.settings_leave_message
            "Ungespeicherte Änderungen" -> Res.string.settings_unsaved_title
            "Änderungen verwerfen? Bei Abbrechen bleiben alle Eingaben erhalten." ->
                Res.string.settings_unsaved_message
            "Eingaben verwerfen?" -> Res.string.settings_input_discard
            "OpenCode (kostenlos)" -> Res.string.settings_free_opencode
            "Claude-Code-Anmeldung verwenden" -> Res.string.settings_claude_login
            "Factory / Standard" -> Res.string.settings_factory_default
            "Keine" -> Res.string.settings_none
            "Bedienung" -> Res.string.settings_operator
            "Projekte" -> Res.string.settings_projects
            "Agenten" -> Res.string.settings_agents
            "Secret ersetzen" -> Res.string.settings_secret_replace
            "Eintrag löschen?",
            "Eintrag wirklich löschen?" -> Res.string.settings_value_delete_title
            "Verbindung beim Speichern unterbrochen. Liste neu laden und Eintrag prüfen." ->
                Res.string.settings_value_interrupted
            "Zugang widerrufen" -> Res.string.settings_device_revoke_title
            "MCP löschen?" -> Res.string.settings_mcp_delete_title
            "Modellzugang entfernen?" -> Res.string.settings_provider_delete_title
            "Google-Cloud-Projekt-ID" -> Res.string.settings_cloud_project
            "Service-Account-Schlüssel (JSON)" -> Res.string.settings_cloud_key
            "Cloud Monitoring API und die Rolle Monitoring Viewer werden benötigt. Monitoring-Abfragen können Kosten verursachen." ->
                Res.string.settings_cloud_help
            "MCPs sind optionale Zusatzwerkzeuge und blockieren keine Aufträge." ->
                Res.string.settings_optional_mcp_help
            "Lokal · Ausführung auf zugeordneten Runnern" -> Res.string.settings_local_mcp_help
            "Neue Skill-Version" -> Res.string.settings_skill_new_version
            "Neu laden" -> Res.string.settings_reload_list
            "Projektkürzel" -> Res.string.settings_new_project_key
            "Leer lassen für ein automatisches Kürzel" -> Res.string.settings_auto_project_key
            "Arbeit: Tokens" -> Res.string.settings_work_tokens
            "Orchestrierung: Tokens" -> Res.string.settings_orchestration_tokens
            "Projektwissen: Tokens" -> Res.string.settings_memory_tokens
            "Mit A–Z beginnen; nur Großbuchstaben, Ziffern und _ (max. 64 Zeichen)." ->
                Res.string.settings_value_key_invalid
            "Beschreibung fehlt." -> Res.string.settings_description_required
            "Secret fehlt." -> Res.string.settings_secret_required
            "API-Schlüssel / Header" -> Res.string.settings_header_auth
            "Lokaler MCP" -> Res.string.settings_local_mcp_title
            "Android-Benachrichtigungen" -> Res.string.settings_android_notifications
            "App-Updates" -> Res.string.settings_app_updates
            "Anmeldung wechseln" -> Res.string.settings_switch_login
            else -> return label
        }
    return stringResource(resource)
}

@Composable
fun SettingsText(label: String) {
    Text(settingsLabel(label))
}

enum class SettingsMessage {
    DeviceRevoke,
    EntryRemove,
    ProviderRemove,
    ValueDelete,
    InstalledVersion,
}

@Composable
fun settingsMessage(message: SettingsMessage, name: String): String =
    stringResource(
        when (message) {
            SettingsMessage.DeviceRevoke -> Res.string.settings_device_revoke_message
            SettingsMessage.EntryRemove -> Res.string.settings_entry_remove_message
            SettingsMessage.ProviderRemove -> Res.string.settings_provider_delete_message
            SettingsMessage.ValueDelete -> Res.string.settings_value_delete_message
            SettingsMessage.InstalledVersion -> Res.string.settings_installed_version
        },
        name,
    )
