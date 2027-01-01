package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import org.json.JSONObject

/** Android owns lifecycle and transport only; drafts and settings rules live in shared. */
internal class AdministrationViewModel : ViewModel() {
    val documents = SettingsDocumentStore(viewModelScope)
    private val entryEditors = mutableMapOf<String, SettingsEntryEditor>()
    private val valueEditors = mutableMapOf<String, AdministrationValuesState>()

    private fun scopeKey() = "${client?.base}\n${project?.optString("id")}"

    val editor: SettingsEntryEditor
        get() =
            entryEditors.getOrPut("${scopeKey()}\n$section") { SettingsEntryEditor(viewModelScope) }

    val values: AdministrationValuesState
        get() = valueEditors.getOrPut(scopeKey()) { AdministrationValuesState(viewModelScope) }

    var leaving by mutableStateOf(false)
    private var navigation: (() -> Unit)? = null
    var active by mutableStateOf(false)
    var project by mutableStateOf<JSONObject?>(null)
    var section by mutableStateOf<AdministrationSection?>(null)
    var discard by mutableStateOf(false)
    var factory by mutableStateOf<JsonObject?>(null)
    var choices by mutableStateOf(JsonArray(emptyList()))
    private val choiceCatalogs = mutableMapOf<String, JsonArray>()
    var auxiliary by mutableStateOf<JsonElement?>(null)
    var remoteMcps by mutableStateOf(JsonArray(emptyList()))
    var runners: List<Pair<String, String>> = emptyList()
    var mcpAttempt: String? = null
    var mcpVerifiedDraft: JsonObject? = null
    var pendingSkillImport: SettingsEntryEditor? = null
    var tokenBudget by mutableStateOf(false)
    var languageDraft by mutableStateOf<AppLanguage?>(null)
    private var languageSaved: AppLanguage? = null
    val languageChanged
        get() = languageDraft != null && languageDraft != languageSaved

    fun editLanguage(saved: AppLanguage, value: AppLanguage) {
        languageSaved = saved
        languageDraft = value
    }

    var client: Api? = null
        private set

    var current by mutableStateOf<SettingsDocument?>(null)

    fun enter(target: JSONObject?) {
        if (project?.optString("id") != target?.optString("id")) {
            section = null
            current = null
            tokenBudget = false
        }
        project = target
        active = true
    }

    fun bind(api: Api) {
        if (client?.sameConnection(api) == false) clear()
        client = api
    }

    fun clear() {
        viewModelScope.coroutineContext.cancelChildren()
        entryEditors.values.forEach {
            it.cancelOperation()
            it.close(force = true)
        }
        entryEditors.clear()
        valueEditors.values.forEach(AdministrationValuesState::clear)
        valueEditors.clear()
        documents.clear()
        current = null
        factory = null
        choices = JsonArray(emptyList())
        choiceCatalogs.clear()
        auxiliary = null
        remoteMcps = JsonArray(emptyList())
        mcpAttempt = null
        mcpVerifiedDraft = null
        pendingSkillImport = null
        navigation = null
        leaving = false
        discard = false
        runners = emptyList()
        section = null
        project = null
        active = false
        client = null
    }

    fun back(exit: () -> Unit) {
        when {
            section == AdministrationSection.Values && values.editor != null ->
                values.confirmClose = true
            editor.title != null -> editor.close()
            section == AdministrationSection.Language && languageChanged -> discard = true
            current?.changed == true -> discard = true
            section == AdministrationSection.Limits && tokenBudget -> {
                tokenBudget = false
                load()
            }
            section != null -> {
                section = null
                current = null
            }
            else -> exit()
        }
    }

    fun navigate(action: () -> Unit) {
        if (
            active &&
                (current?.changed == true ||
                    section == AdministrationSection.Language && languageChanged ||
                    editor.title != null ||
                    section == AdministrationSection.Values && values.editor != null)
        ) {
            navigation = action
            leaving = true
        } else action()
    }

    fun confirmNavigation() {
        val action = navigation
        navigation = null
        leaving = false
        action?.invoke()
    }

    fun discardAndBack() {
        current?.discard()
        if (section == AdministrationSection.Language) languageDraft = null
        discard = false
        back {}
    }

    suspend fun exchange(method: String, path: String, body: JsonElement? = null): JsonElement {
        val api = requireNotNull(client)
        return withContext(Dispatchers.IO) {
            val result = api.requestJson(method, path, body?.let { JSONObject(it.toString()) })
            Json.parseToJsonElement(result.toString())
        }
    }

    fun path(): String {
        val base = project?.let { "/v1/projects/${it.getString("id")}" }
        return when (section) {
            AdministrationSection.General -> requireNotNull(base)
            AdministrationSection.Models -> base?.plus("/models") ?: "/v1/model-settings"
            AdministrationSection.Providers -> "/v1/model-settings"
            AdministrationSection.Skills -> base?.plus("/skills") ?: "/v1/skills"
            AdministrationSection.Mcps -> base?.plus("/mcp/local") ?: "/v1/mcp/local"
            AdministrationSection.Values -> base?.plus("/values") ?: "/v1/factory/values"
            AdministrationSection.Limits ->
                if (tokenBudget) "$base/token-budget" else requireNotNull(base)
            AdministrationSection.Supervisor -> "$base/supervisor"
            AdministrationSection.Devices -> "/v1/devices"
            AdministrationSection.Language -> error("Die Sprache ist eine lokale App-Einstellung.")
            null -> error("Keine Einstellungsseite ausgewählt.")
        }
    }

    fun open(value: AdministrationSection) {
        section = value
        tokenBudget = false
        if (value != AdministrationSection.Language) load() else current = null
    }

    fun load(force: Boolean = false) {
        val api = client ?: return
        val route = path()
        val selected = section
        val projectScope = project != null
        val document = documents.document(api.base, route)
        current = document
        choices = choiceCatalogs[route] ?: JsonArray(emptyList())
        if (selected == AdministrationSection.Models)
            documents.document(api.base, "/v1/model-settings").saved?.let { factory = it }
        document.load(
            read = {
                if (
                    selected == AdministrationSection.Models &&
                        (!projectScope || factory == null || force)
                ) {
                    factory = exchange("GET", "/v1/model-settings") as JsonObject
                }
                if (selected == AdministrationSection.Mcps && projectScope) {
                    val catalog = exchange("GET", "/v1/mcp/local/choices") as JsonArray
                    choiceCatalogs[route] = catalog
                    if (current === document) choices = catalog
                }
                if (selected == AdministrationSection.Skills && projectScope) {
                    val catalog = exchange("GET", "/v1/skills") as JsonArray
                    choiceCatalogs[route] = catalog
                    if (current === document) choices = catalog
                }
                if (selected == AdministrationSection.Mcps && !projectScope)
                    remoteMcps = exchange("GET", "/v1/mcp/remote") as JsonArray
                val value =
                    if (route == "/v1/model-settings" && selected == AdministrationSection.Models)
                        requireNotNull(factory)
                    else exchange("GET", route)
                if (route == "/v1/model-settings") factory = value as JsonObject
                when {
                    value == JsonNull -> JsonObject(emptyMap())
                    value is JsonArray -> JsonObject(mapOf("entries" to value))
                    selected == AdministrationSection.Supervisor ->
                        SettingsRequests.supervisorDocument(value as JsonObject)
                    else -> value as JsonObject
                }
            },
            force = force,
        )
    }

    fun refresh(document: SettingsDocument) {
        document.invalidate()
        if (active && current === document) load()
    }

    fun save() {
        val route = path()
        val selected = section
        val projectScope = project != null
        val isBudget = tokenBudget
        val document = current ?: return
        document.save(UUID.randomUUID().toString()) { baseline, draft, id ->
            val body =
                when (selected) {
                    AdministrationSection.General -> SettingsRequests.project(id, baseline, draft)
                    AdministrationSection.Models -> SettingsRequests.models(id, draft)
                    AdministrationSection.Skills -> SettingsRequests.projectSkills(id, draft)
                    AdministrationSection.Mcps ->
                        if (!projectScope) SettingsRequests.localMcps(id, draft)
                        else SettingsRequests.projectMcps(id, draft)
                    AdministrationSection.Limits ->
                        if (isBudget) SettingsRequests.budget(id, draft)
                        else SettingsRequests.sessions(id, draft)
                    AdministrationSection.Supervisor -> SettingsRequests.supervisor(id, draft)
                    else -> error("Diese Einstellung wird direkt am Eintrag gespeichert.")
                }
            val method =
                if (selected == AdministrationSection.General) "PATCH"
                else if (selected == AdministrationSection.Limits && !isBudget) "POST" else "PUT"
            val writePath =
                if (selected == AdministrationSection.Limits && !isBudget) "$route/session-limit"
                else route
            val value =
                try {
                    exchange(method, writePath, body) as JsonObject
                } catch (failure: Api.HttpFailure) {
                    if (failure.status == 409) {
                        val latest = exchange("GET", route) as JsonObject
                        document.receiveConflict(
                            if (selected == AdministrationSection.Supervisor)
                                SettingsRequests.supervisorDocument(latest)
                            else latest
                        )
                    }
                    throw failure
                }
            if (selected == AdministrationSection.Supervisor)
                SettingsRequests.supervisorDocument(value)
            else {
                if (route == "/v1/model-settings") factory = value
                value
            }
        }
    }
}
