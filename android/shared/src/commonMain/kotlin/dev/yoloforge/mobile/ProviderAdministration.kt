package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.text.input.KeyboardType
import dev.yoloforge.mobile.resources.*
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.jetbrains.compose.resources.stringResource

enum class SettingsProvider(val label: String, val prefix: String) {
    ChatGpt("OpenAI (ChatGPT)", "factory-openai-"),
    Copilot("GitHub Copilot", "factory-github-copilot-"),
    Free("OpenCode (kostenlos)", "opencode"),
    Claude("Claude Agent (OpenCode)", "claude-agent"),
    Gemini("Google Gemini", "factory-google-"),
    OpenRouter("OpenRouter", "factory-openrouter-"),
    Anthropic("Anthropic (Claude)", "factory-anthropic-"),
    LiteLlm("LiteLLM", "factory-litellm-"),
    Ollama("Ollama", "factory-ollama-"),
    Console("OpenCode Console", "factory-opencode-console-");

    val oauth
        get() = this == ChatGpt || this == Copilot

    val apiKey
        get() = ordinal >= Gemini.ordinal

    val endpoint
        get() = this == LiteLlm || this == Ollama

    fun id(uuid: String) = if (this == Free || this == Claude) prefix else prefix + uuid

    companion object {
        fun of(id: String) = entries.find { id == it.prefix || id.startsWith(it.prefix) }
    }
}

fun providerOAuthPath(id: String): String {
    val integration =
        if (SettingsProvider.of(id) == SettingsProvider.Copilot) "github-copilot" else "openai"
    return "/v1/model-settings/accesses/$id/$integration/oauth"
}

fun providerPayload(input: JsonObject, creating: Boolean): JsonObject = buildJsonObject {
    val provider = SettingsProvider.valueOf(input.string("provider"))
    require(input.string("name").isNotBlank()) { "Name fehlt." }
    put("name", input.string("name").trim())
    if (provider.apiKey) {
        val key = input.string("key").trim()
        require(!creating || key.isNotEmpty() || provider == SettingsProvider.Ollama) {
            "API-Schlüssel fehlt."
        }
        if (creating || key.isNotEmpty()) put("key", key)
        if (provider.endpoint && input.string("url").isNotBlank())
            put("url", input.string("url").trim())
    }
    if (provider == SettingsProvider.Claude) put("runner_id", input["runner_id"] ?: JsonNull)
}

@Composable
fun ProviderSettingsList(
    document: SettingsDocument,
    editor: SettingsEntryEditor,
    open: (String?, JsonObject) -> Unit,
    remove: (JsonObject) -> Unit,
    status: (JsonObject) -> Unit,
    cloud: (JsonObject) -> Unit,
) {
    SettingsColumn {
        SettingsHeading("MODELL-ANBIETER")
        TextButton({
            open(
                null,
                JsonObject(mapOf("provider" to JsonPrimitive(SettingsProvider.ChatGpt.name))),
            )
        }) {
            SettingsText("Modell-Anbieter hinzufügen")
        }
        document.draft?.settingsEntries("accesses").orEmpty().forEach { access ->
            val provider = SettingsProvider.of(access.string("id"))
            SettingsLink(
                access.string("name"),
                stringResource(
                    Res.string.settings_models_count,
                    (access["models"] as? kotlinx.serialization.json.JsonArray)?.size ?: 0,
                ),
            ) {
                open(
                    access.string("id"),
                    JsonObject(
                        mapOf(
                            "name" to (access["name"] ?: JsonPrimitive("")),
                            "provider" to JsonPrimitive((provider ?: SettingsProvider.ChatGpt).name),
                        )
                    ),
                )
            }
            TextButton({ status(access) }) { SettingsText("Verbindung und Nutzung") }
            if (provider == SettingsProvider.Gemini)
                TextButton({ cloud(access) }) { SettingsText("Cloud-Kontingentanzeige") }
            TextButton({ remove(access) }) { SettingsText("Zugang entfernen") }
        }
        editor.error?.let { Text(it) }
    }
}

@Composable
fun ProviderSettingsEditor(
    editor: SettingsEntryEditor,
    runners: List<Pair<JsonElement, String>>,
    submit: () -> Unit,
    login: () -> Unit,
    restartLogin: () -> Unit,
    cancelLogin: () -> Unit,
    openUrl: (String) -> Unit,
    providerChanged: (SettingsProvider) -> Unit,
) {
    val provider = SettingsProvider.valueOf(editor.draft.string("provider"))
    val freeLabel = settingsLabel(SettingsProvider.Free.label)
    val defaultLabel = settingsLabel("Factory / Standard")
    SettingsEntryLayout(editor, submit) {
        SettingsText(editor.title.orEmpty())
        if (editor.key == null) {
            SettingsChoice(
                "Provider",
                provider,
                SettingsProvider.entries,
                { if (it == SettingsProvider.Free) freeLabel else it.label },
            ) {
                editor.edit("provider", JsonPrimitive(it.name))
                editor.edit("key", JsonPrimitive(""))
                editor.edit("url", JsonPrimitive(""))
                providerChanged(it)
            }
        }
        EntryInput(editor, "name", "Name")
        if (provider.apiKey)
            EntryInput(
                editor,
                "key",
                "API-Schlüssel",
                secret = true,
                help =
                    if (editor.key != null)
                        "Leer lassen, um den gespeicherten Schlüssel zu behalten."
                    else null,
            )
        if (provider.endpoint)
            EntryInput(
                editor,
                "url",
                "Server-URL",
                keyboard = KeyboardType.Uri,
                help = "Die URL muss vom Factory-Server erreichbar sein.",
            )
        if (provider == SettingsProvider.Claude) {
            SettingsChoice(
                "Claude-Code-Anmeldung verwenden",
                editor.draft["runner_id"] ?: JsonNull,
                listOf<JsonElement>(JsonNull) + runners.map { it.first },
                { id -> runners.find { it.first == id }?.second ?: defaultLabel },
            ) {
                editor.edit("runner_id", it)
            }
        }
        if (provider.oauth && editor.key != null)
            TextButton(restartLogin, enabled = !editor.busy) { SettingsText("Erneut anmelden") }
        val prompt = editor.result as? JsonObject
        if (prompt?.get("url") != null) {
            Text(prompt.string("instructions"))
            TextButton({ openUrl(prompt.string("url")) }) {
                SettingsText("Anmeldung im Browser öffnen")
            }
            if (prompt.string("mode") == "code")
                EntryInput(editor, "code", "Bestätigungscode", secret = true)
            TextButton(login) { SettingsText("Anmeldung abschließen") }
            TextButton(cancelLogin) { SettingsText("Anmeldung abbrechen") }
        }
    }
}
