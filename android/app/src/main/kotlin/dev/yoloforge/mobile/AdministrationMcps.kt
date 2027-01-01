package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalUriHandler
import java.util.UUID
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

@Composable
internal fun McpAdministration(model: AdministrationViewModel, document: SettingsDocument) {
    val editor = model.editor
    val uri = LocalUriHandler.current
    var deletion by remember { mutableStateOf<Pair<JsonObject, Boolean>?>(null) }
    val local = editor.draft.settingsBoolean("local")
    fun completed() {
        editor.close(force = true)
        model.refresh(document)
    }
    fun open(entry: JsonObject?, remote: Boolean) {
        model.mcpAttempt = null
        model.mcpVerifiedDraft = null
        val id = entry?.settingsText("id") ?: "mobile-${UUID.randomUUID()}"
        val initial =
            if (remote) remoteMcpEditor(entry ?: JsonObject(emptyMap()))
            else localMcpEditor(entry ?: JsonObject(emptyMap()))
        editor.open(if (remote) "Remote-MCP" else "Lokaler MCP", id, initial)
    }
    if (editor.title == "Lokaler MCP") {
        LocalMcpSettingsEditor(
            editor,
            model.runners,
            submit = {
                editor.submit(
                    { input ->
                        val program = input.settingsText("program").trim()
                        val arguments =
                            input
                                .settingsText("arguments")
                                .takeIf { it.isNotEmpty() }
                                ?.lines()
                                .orEmpty()
                        require(program.isNotEmpty() && arguments.size <= 31) {
                            "Programmpfad und höchstens 31 Argumente angeben."
                        }
                        val entry = buildJsonObject {
                            put("id", requireNotNull(editor.key))
                            put("name", input.settingsText("name"))
                            put(
                                "command",
                                JsonArray((listOf(program) + arguments).map(::JsonPrimitive)),
                            )
                            put("runners", input["runners"] ?: JsonArray(emptyList()))
                            put("all_runners", input.settingsBoolean("all_runners"))
                            put(
                                "excluded_runners",
                                input["excluded_runners"] ?: JsonArray(emptyList()),
                            )
                        }
                        val catalog = requireNotNull(document.draft)
                        val entries =
                            catalog.settingsEntries().filterNot { it["id"] == entry["id"] } + entry
                        model.writeMcp(
                            editor,
                            document,
                            false,
                            "/v1/mcp/local",
                            SettingsRequests.localMcps(
                                editor.stableRequestId(UUID.randomUUID().toString()),
                                JsonObject(catalog + ("entries" to JsonArray(entries))),
                            ),
                        )
                    },
                    { completed() },
                )
            },
            test = {
                editor.submit(
                    {
                        val savedEntry =
                            requireNotNull(document.saved).settingsEntries().find {
                                it.settingsText("id") == editor.key
                            } ?: error("Bitte zuerst den MCP speichern.")
                        val assigned =
                            (savedEntry["runners"] as? JsonArray).orEmpty().map {
                                (it as JsonPrimitive).content
                            }
                        val excluded =
                            (savedEntry["excluded_runners"] as? JsonArray).orEmpty().map {
                                (it as JsonPrimitive).content
                            }
                        val runner =
                            model.runners
                                .firstOrNull {
                                    if (savedEntry.settingsBoolean("all_runners"))
                                        it.first !in excluded
                                    else it.first in assigned
                                }
                                ?.first ?: error("Kein Runner zugeordnet.")
                        val probe =
                            model.exchange(
                                "POST",
                                "/v1/mcp/local/${editor.key}/test",
                                buildJsonObject {
                                    put("runner", runner)
                                    put(
                                        "expected_revision",
                                        requireNotNull(document.saved).getValue("revision"),
                                    )
                                },
                            ) as JsonObject
                        model.awaitLocalProbe(probe)
                    },
                    {},
                )
            },
        )
    } else if (editor.title == "Remote-MCP") {
        RemoteMcpSettingsEditor(
            editor,
            discover = {
                editor.submit(
                    { input ->
                        model.exchange(
                            "POST",
                            "/v1/mcp/remote/discover",
                            buildJsonObject { put("url", input.settingsText("url")) },
                        )
                    },
                    { result ->
                        if ((result as? JsonObject)?.settingsText("status") == "open")
                            editor.edit("auth_type", JsonPrimitive("none"))
                        val auth = (result as? JsonObject)?.get("auth") as? JsonObject
                        if (auth != null) {
                            remoteMcpEditor(JsonObject(editor.draft + ("auth" to auth))).forEach {
                                (key, value) ->
                                editor.edit(key, value)
                            }
                        }
                    },
                )
            },
            oauth = { model.beginMcpOAuth(uri::openUri) },
            test = {
                editor.submit(
                    { input ->
                        model.exchange(
                            "POST",
                            "/v1/mcp/remote/${editor.key}/verify",
                            remoteMcpPayload(input),
                        )
                    },
                    {},
                )
            },
            submit = {
                editor.submit(
                    { input ->
                        val attempt = model.mcpAttempt
                        if (input.settingsText("auth_type") == "o_auth") {
                            if (
                                input.settingsBoolean("has_key") &&
                                    editor.unchangedExcept("name") &&
                                    attempt == null
                            ) {
                                model.writeMcp(
                                    editor,
                                    document,
                                    true,
                                    "/v1/mcp/remote/${editor.key}",
                                    remoteMcpPayload(input),
                                )
                            } else {
                                require(
                                    !attempt.isNullOrBlank() &&
                                        model.mcpVerifiedDraft ==
                                            JsonObject(
                                                remoteMcpPayload(input).filterKeys { it != "name" }
                                            )
                                ) {
                                    "Bitte die OAuth-Anmeldung für diese Einstellungen abschließen."
                                }
                                model.exchange(
                                    "POST",
                                    "/v1/mcp/remote/${editor.key}/oauth/commit",
                                    buildJsonObject {
                                        put("attempt", attempt)
                                        put("name", input.settingsText("name"))
                                    },
                                )
                            }
                        } else
                            model.writeMcp(
                                editor,
                                document,
                                true,
                                "/v1/mcp/remote/${editor.key}",
                                remoteMcpPayload(input),
                            )
                    },
                    { completed() },
                )
            },
        )
    } else {
        McpSettingsList(
            document,
            model.remoteMcps,
            create = { open(null, it) },
            editLocal = { open(it, false) },
            editRemote = { open(it, true) },
            delete = { entry, remote -> deletion = entry to remote },
        )
    }
    deletion?.let { (entry, remote) ->
        SettingsConfirmation(
            "MCP löschen?",
            settingsMessage(SettingsMessage.EntryRemove, entry.settingsText("name")),
            { deletion = null },
            {
                editor.open("MCP löschen", entry.settingsText("id"), entry)
                editor.submit(
                    {
                        if (remote)
                            model.exchange(
                                "DELETE",
                                "/v1/mcp/remote/${entry.settingsText("id")}",
                                buildJsonObject {
                                    put(
                                        "request_id",
                                        editor.stableRequestId(UUID.randomUUID().toString()),
                                    )
                                    put("expected_revision", entry.getValue("revision"))
                                },
                            )
                        else {
                            val catalog = requireNotNull(document.draft)
                            val entries =
                                catalog.settingsEntries().filterNot { it["id"] == entry["id"] }
                            model.exchange(
                                "PUT",
                                "/v1/mcp/local",
                                SettingsRequests.localMcps(
                                    editor.stableRequestId(UUID.randomUUID().toString()),
                                    JsonObject(catalog + ("entries" to JsonArray(entries))),
                                ),
                            )
                        }
                    },
                    {
                        deletion = null
                        completed()
                    },
                )
            },
        )
    }
    editor.error?.let { Text(it) }
}
