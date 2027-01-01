package dev.yoloforge.mobile

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Existing Factory contracts, shared by mobile hosts. No separate mobile configuration. */
object SettingsRequests {
    fun models(requestId: String, document: JsonObject): JsonObject =
        envelope(requestId, "settings", document)

    fun localMcps(requestId: String, catalog: JsonObject): JsonObject =
        envelope(requestId, "catalog", catalog)

    fun projectMcps(requestId: String, settings: JsonObject): JsonObject =
        envelope(requestId, "settings", settings)

    fun projectSkills(requestId: String, document: JsonObject) = buildJsonObject {
        put("request_id", requestId)
        put("expected_revision", document.getValue("revision"))
        put("repo_skills", document["repo_skills"] ?: JsonArray(emptyList()))
        put("factory_skills", document["factory_skills"] ?: JsonArray(emptyList()))
    }

    fun project(requestId: String, baseline: JsonObject, document: JsonObject): JsonObject {
        val editor =
            ProjectEditorState(
                ProjectConfigurationSnapshot(
                    ProjectEditorValues(
                        ProjectIdentityValues(document.string("name"), document.string("key")),
                        document.string("repository"),
                        document.string("base_branch"),
                        document.settingsBoolean("cross_project_logs"),
                    ),
                    baseline.string("revision").toLongOrNull(),
                )
            )
        val update = editor.submit(requestId)
        requireNotNull(update) {
            ProjectConfigurationField.entries.firstNotNullOfOrNull {
                editor.identity.error(it) ?: editor.error(it)
            } ?: "Projektfelder prüfen."
        }
        val normalized =
            JsonObject(
                document +
                    mapOf(
                        "name" to JsonPrimitive(update.values.identity.name),
                        "key" to JsonPrimitive(update.values.identity.key),
                        "repository" to JsonPrimitive(update.values.repository),
                        "base_branch" to JsonPrimitive(update.values.branch),
                    )
            )
        return buildJsonObject {
            put("request_id", requestId)
            put("expected_revision", baseline.getValue("revision"))
            listOf("name", "key", "repository", "base_branch", "cross_project_logs", "logo")
                .forEach {
                    if (normalized[it] != baseline[it])
                        normalized[it]?.let { value -> put(it, value) }
                }
        }
    }

    fun sessions(requestId: String, document: JsonObject) = buildJsonObject {
        put("request_id", requestId)
        put("expected_revision", document.getValue("revision"))
        put("max_sessions", unsigned(document, "max_sessions", 1UL..16UL))
    }

    fun budget(requestId: String, document: JsonObject) = buildJsonObject {
        put("request_id", requestId)
        put("expected_revision", document.getValue("revision"))
        put(
            "limits",
            buildJsonObject {
                val limits = document.objectAt("limits")
                listOf("work", "orchestration", "memory").forEach {
                    put(
                        it,
                        if (limits[it] == JsonNull || limits[it] == null) JsonNull
                        else unsigned(limits, it),
                    )
                }
            },
        )
    }

    fun supervisor(requestId: String, document: JsonObject) = buildJsonObject {
        put("request_id", requestId)
        put("expected_revision", document.getValue("revision"))
        put("stream_id", document.getValue("stream_id"))
        put("enabled", document.getValue("enabled"))
        put("evaluation_budget", unsigned(document, "evaluation_budget", 0UL..100UL))
        put("interval_seconds", unsigned(document, "interval_seconds", 30UL..86400UL))
    }

    fun supervisorDocument(value: JsonObject) =
        JsonObject(value + ("evaluation_budget" to value.getValue("remaining_evaluations")))

    private fun envelope(requestId: String, key: String, document: JsonObject) = buildJsonObject {
        put("request_id", requestId)
        put(key, document)
    }

    private fun unsigned(
        document: JsonObject,
        key: String,
        range: ULongRange = 0UL..ULong.MAX_VALUE,
    ): JsonElement {
        val text = document.string(key)
        val number =
            text.takeIf { it.isNotEmpty() && it.all { c -> c in '0'..'9' } }?.toULongOrNull()
        require(number != null && number in range) {
            "$key: ganze Zahl im Bereich ${range.first}–${range.last} eingeben."
        }
        return Json.parseToJsonElement(number.toString())
    }
}
