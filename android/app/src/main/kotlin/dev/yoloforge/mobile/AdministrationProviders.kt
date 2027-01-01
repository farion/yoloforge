package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalUriHandler
import java.util.UUID
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

@Composable
internal fun ProviderAdministration(model: AdministrationViewModel, document: SettingsDocument) {
    val editor = model.editor
    val uri = LocalUriHandler.current
    var deleting by remember { mutableStateOf<JsonObject?>(null) }
    val result = editor.result as? JsonObject
    if (editor.title == "Verbindung und Nutzung") {
        SettingsColumn {
            result?.let { status ->
                listOf("state", "account", "provider", "message").forEach { key ->
                    status.settingsText(key).takeIf { it.isNotBlank() }?.let { Text(it) }
                }
            }
            editor.error?.let { Text(it) }
            TextButton({ editor.close(force = true) }) { SettingsText("Schließen") }
        }
        return
    }
    if (editor.title == "Cloud-Kontingentanzeige") {
        SettingsEntryLayout(
            editor,
            submit = {
                editor.submit(
                    { input ->
                        model.exchange(
                            "POST",
                            "/v1/model-settings/accesses/${editor.key}/cloud-usage",
                            buildJsonObject {
                                put(
                                    "project_id",
                                    input
                                        .settingsText("project_id")
                                        .takeIf { it.isNotBlank() }
                                        ?.let(::JsonPrimitive) ?: JsonNull,
                                )
                                put(
                                    "service_account_json",
                                    input
                                        .settingsText("service_account_json")
                                        .takeIf { it.isNotBlank() }
                                        ?.let(::JsonPrimitive) ?: JsonNull,
                                )
                            },
                        )
                    },
                    { editor.close(force = true) },
                )
            },
        ) {
            EntryInput(editor, "project_id", "Google-Cloud-Projekt-ID")
            EntryInput(
                editor,
                "service_account_json",
                "Service-Account-Schlüssel (JSON)",
                secret = true,
                help = "Leer lassen, um den gespeicherten Schlüssel zu behalten.",
            )
            SettingsText(
                "Cloud Monitoring API und die Rolle Monitoring Viewer werden benötigt. Monitoring-Abfragen können Kosten verursachen."
            )
        }
        return
    }
    fun connected() {
        editor.close(force = true)
        model.client?.invalidateModelCatalog()
        model.refresh(document)
    }
    fun runners() {
        editor.submit(
            { model.exchange("GET", "/v1/model-settings/claude-agent") },
            { response ->
                model.auxiliary = response
                (response as? JsonObject)?.get("selected")?.let {
                    editor.initialize("runner_id", it)
                }
            },
        )
    }
    fun login() {
        val access = requireNotNull(editor.key)
        val prompt = editor.result as? JsonObject
        val attempt = prompt?.settingsText("id").orEmpty()
        editor.submit(
            { input ->
                if (attempt.isNotBlank()) {
                    model.completeProvider(
                        access,
                        attempt,
                        input.settingsText("code").takeIf { it.isNotBlank() }?.let(::JsonPrimitive)
                            ?: JsonNull,
                    )
                } else model.exchange("POST", providerOAuthPath(access))
            },
            { response ->
                if ((response as? JsonObject)?.settingsBoolean("connected") == true) connected()
                else
                    (response as? JsonObject)
                        ?.settingsText("url")
                        ?.takeIf { it.isNotBlank() }
                        ?.let {
                            uri.openUri(it)
                            if (response.settingsText("mode") == "auto") login()
                        }
            },
        )
    }
    if (editor.title != null && editor.title != "Zugang entfernen") {
        ProviderSettingsEditor(
            editor,
            (model.auxiliary as? JsonObject)?.settingsEntries("runners").orEmpty().map {
                (it["id"] ?: JsonNull) to it.settingsText("name")
            },
            submit = {
                val input = editor.draft
                val provider = SettingsProvider.valueOf(input.settingsText("provider"))
                val creating = editor.key == null
                val id =
                    editor.key ?: provider.id(editor.stableRequestId(UUID.randomUUID().toString()))
                editor.submit(
                    action = { draft ->
                        val payload = providerPayload(draft, creating)
                        val path =
                            if (provider == SettingsProvider.Claude)
                                "/v1/model-settings/claude-agent"
                            else if (!creating) "/v1/model-settings/accesses/$id"
                            else
                                when {
                                    provider.oauth -> "${providerOAuthPath(id)}/start"
                                    provider == SettingsProvider.Free ->
                                        "/v1/model-settings/opencode-free"
                                    provider == SettingsProvider.Claude ->
                                        "/v1/model-settings/claude-agent"
                                    else -> "/v1/model-settings/accesses/$id/key"
                                }
                        model.exchange(
                            if (creating || provider == SettingsProvider.Claude) "POST" else "PUT",
                            path,
                            payload,
                        )
                    },
                    success = { response ->
                        val prompt = response as? JsonObject
                        if (prompt?.get("url") != null) {
                            // Keep the new access ID for completion without restarting the login.
                            editor.retainKey(id)
                            uri.openUri(prompt.settingsText("url"))
                            if (prompt.settingsText("mode") == "auto") login()
                        } else connected()
                    },
                )
            },
            login = ::login,
            restartLogin = {
                editor.clearResult()
                login()
            },
            cancelLogin = {
                val attempt = (editor.result as? JsonObject)?.settingsText("id").orEmpty()
                val access = editor.key
                editor.cancelOperation()
                if (attempt.isNotBlank() && access != null)
                    editor.submit(
                        {
                            model.exchange(
                                "POST",
                                "${providerOAuthPath(access)}/cancel",
                                buildJsonObject { put("attempt_id", attempt) },
                            )
                        },
                        { connected() },
                    )
            },
            openUrl = uri::openUri,
            providerChanged = { if (it == SettingsProvider.Claude) runners() },
        )
    } else
        ProviderSettingsList(
            document,
            editor,
            open = { key, draft ->
                editor.open("Modell-Anbieter", key, draft)
                if (draft.settingsText("provider") == SettingsProvider.Claude.name) runners()
            },
            remove = { deleting = it },
            status = { access ->
                editor.open("Verbindung und Nutzung", access.settingsText("id"), access)
                editor.submit(
                    {
                        model.exchange(
                            "GET",
                            "/v1/model-settings/accesses/${access.settingsText("id")}/status",
                        )
                    },
                    {},
                )
            },
            cloud = { access ->
                editor.open(
                    "Cloud-Kontingentanzeige",
                    access.settingsText("id"),
                    JsonObject(emptyMap()),
                )
                editor.submit(
                    {
                        model.exchange(
                            "GET",
                            "/v1/model-settings/accesses/${access.settingsText("id")}/cloud-usage",
                        )
                    },
                    { response ->
                        (response as? JsonObject)?.get("project_id")?.let {
                            editor.initialize("project_id", it)
                        }
                    },
                )
            },
        )
    deleting?.let { access ->
        SettingsConfirmation(
            "Modellzugang entfernen?",
            settingsMessage(SettingsMessage.ProviderRemove, access.settingsText("name")),
            { deleting = null },
            {
                editor.open("Zugang entfernen", access.settingsText("id"), access)
                editor.submit(
                    {
                        model.exchange(
                            "DELETE",
                            "/v1/model-settings/accesses/${access.settingsText("id")}",
                        )
                    },
                    {
                        deleting = null
                        connected()
                    },
                )
            },
        )
    }
}
