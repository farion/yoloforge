package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.text.input.KeyboardType
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

fun remoteMcpPayload(input: JsonObject): JsonObject = buildJsonObject {
    put("expected_revision", input["revision"] ?: JsonPrimitive(0))
    put("name", input.string("name"))
    put("url", input.string("url"))
    val type = input.string("auth_type").ifEmpty { "none" }
    put(
        "auth",
        buildJsonObject {
            put("type", type)
            if (type == "header") {
                put("name", input.string("header_name").ifEmpty { "Authorization" })
                put("bearer", input.settingsBoolean("bearer"))
            }
            if (type == "o_auth") {
                listOf("client_id", "authorization_url", "token_url", "redirect_uri", "scope")
                    .forEach { put(it, input.string(it)) }
            }
        },
    )
    if (input.string("key").isNotEmpty()) put("key", input.string("key"))
    if (input.settingsBoolean("remove_key")) put("remove_key", true)
}

fun remoteMcpEditor(entry: JsonObject): JsonObject {
    val auth = entry.objectAt("auth")
    return JsonObject(
        entry +
            auth.filterKeys { it != "type" && it != "name" } +
            mapOf(
                "auth_type" to (auth["type"] ?: JsonPrimitive("none")),
                "header_name" to (auth["name"] ?: JsonPrimitive("Authorization")),
            )
    )
}

fun localMcpEditor(entry: JsonObject): JsonObject {
    val command = (entry["command"] as? JsonArray).orEmpty().map { (it as JsonPrimitive).content }
    return JsonObject(
        entry +
            mapOf(
                "program" to JsonPrimitive(command.firstOrNull().orEmpty()),
                "arguments" to JsonPrimitive(command.drop(1).joinToString("\n")),
                "local" to JsonPrimitive(true),
            )
    )
}

@Composable
fun McpSettingsList(
    document: SettingsDocument,
    remote: JsonArray,
    create: (Boolean) -> Unit,
    editLocal: (JsonObject) -> Unit,
    editRemote: (JsonObject) -> Unit,
    delete: (JsonObject, Boolean) -> Unit,
) {
    SettingsColumn {
        SettingsHeading("MCPS")
        SettingsText("MCPs sind optionale Zusatzwerkzeuge und blockieren keine Aufträge.")
        TextButton({ create(false) }) { SettingsText("Lokalen MCP hinzufügen") }
        TextButton({ create(true) }) { SettingsText("Remote-MCP hinzufügen") }
        document.draft?.settingsEntries().orEmpty().forEach { entry ->
            SettingsLink(
                entry.string("name"),
                settingsLabel("Lokal · Ausführung auf zugeordneten Runnern"),
            ) {
                editLocal(entry)
            }
            TextButton({ delete(entry, false) }) { SettingsText("Löschen") }
        }
        remote
            .mapNotNull { it as? JsonObject }
            .forEach { entry ->
                SettingsLink(entry.string("name"), "Remote · ${entry.string("url")}") {
                    editRemote(entry)
                }
                TextButton({ delete(entry, true) }) { SettingsText("Löschen") }
            }
    }
}

@Composable
fun LocalMcpSettingsEditor(
    editor: SettingsEntryEditor,
    runners: List<Pair<String, String>>,
    submit: () -> Unit,
    test: () -> Unit,
) {
    SettingsEntryLayout(editor, submit) {
        EntryInput(editor, "name", "Name")
        EntryInput(editor, "program", "Absoluter Programmpfad auf dem Runner")
        EntryInput(
            editor,
            "arguments",
            "Argumente",
            help = "Ein Argument pro Zeile, maximal 31 Argumente.",
        )
        SettingsToggle(
            "Alle Runner",
            "Schließt künftig registrierte Runner ein.",
            editor.draft.settingsBoolean("all_runners"),
        ) {
            editor.edit("all_runners", JsonPrimitive(it))
        }
        val all = editor.draft.settingsBoolean("all_runners")
        val chosen =
            (editor.draft[if (all) "excluded_runners" else "runners"] as? JsonArray).orEmpty()
        SettingsHeading("ZUGEORDNETE RUNNER")
        runners.forEach { (id, name) ->
            val item = JsonPrimitive(id)
            SettingsCheck(name, (item in chosen) != all) { checked ->
                val key = if (all) "excluded_runners" else "runners"
                editor.edit(
                    key,
                    JsonArray(
                        if (checked != all) (chosen + item).distinct()
                        else chosen.filter { it != item }
                    ),
                )
            }
        }
        TextButton(test) { SettingsText("Gespeicherte Verbindung testen") }
        (editor.result as? JsonObject)?.settingsText("status")?.let { Text(it) }
    }
}

@Composable
fun RemoteMcpSettingsEditor(
    editor: SettingsEntryEditor,
    discover: () -> Unit,
    oauth: () -> Unit,
    test: () -> Unit,
    submit: () -> Unit,
) {
    val type = editor.draft.string("auth_type").ifEmpty { "none" }
    val noAuth = settingsLabel("Keine")
    val headerAuth = settingsLabel("API-Schlüssel / Header")
    SettingsEntryLayout(editor, submit) {
        EntryInput(editor, "name", "Name")
        EntryInput(editor, "url", "HTTPS-Endpunkt", keyboard = KeyboardType.Uri)
        TextButton(discover) { SettingsText("Authentifizierung ermitteln") }
        SettingsChoice(
            "Authentifizierung",
            type,
            listOf("none", "header", "o_auth"),
            {
                when (it) {
                    "none" -> noAuth
                    "header" -> headerAuth
                    else -> "OAuth"
                }
            },
        ) {
            editor.edit("auth_type", JsonPrimitive(it))
        }
        if (type == "header") {
            EntryInput(editor, "header_name", "Header-Name")
            SettingsToggle(
                "Bearer",
                "Schlüssel als Bearer-Token senden",
                editor.draft.settingsBoolean("bearer"),
            ) {
                editor.edit("bearer", JsonPrimitive(it))
            }
            EntryInput(
                editor,
                "key",
                "Schlüssel",
                secret = true,
                help = "Leer lassen, um den gespeicherten Schlüssel zu behalten.",
            )
            SettingsToggle(
                "Schlüssel entfernen",
                "Gespeicherten Schlüssel beim Speichern löschen",
                editor.draft.settingsBoolean("remove_key"),
            ) {
                editor.edit("remove_key", JsonPrimitive(it))
            }
        }
        if (type == "o_auth") {
            EntryInput(editor, "client_id", "Client-ID")
            EntryInput(
                editor,
                "authorization_url",
                "Autorisierungs-URL",
                keyboard = KeyboardType.Uri,
            )
            EntryInput(editor, "token_url", "Token-URL", keyboard = KeyboardType.Uri)
            EntryInput(editor, "redirect_uri", "Callback-URL", keyboard = KeyboardType.Uri)
            EntryInput(editor, "scope", "Scopes")
            TextButton(oauth) { SettingsText("Mit OAuth anmelden") }
            if (editor.busy)
                TextButton(editor::cancelOperation) { SettingsText("Anmeldung abbrechen") }
        }
        TextButton(test) { SettingsText("Verbindung prüfen") }
        (editor.result as? JsonObject)?.settingsText("status")?.let { Text(it) }
    }
}
