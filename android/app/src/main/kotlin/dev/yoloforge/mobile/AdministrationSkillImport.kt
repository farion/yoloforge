package dev.yoloforge.mobile

import android.content.Context
import android.net.Uri
import java.util.UUID
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

internal fun MainActivity.pickSkillImport(folder: Boolean) {
    administration.pendingSkillImport = administration.editor
    documents.pickSkill(folder)
}

internal fun AdministrationViewModel.importSkill(context: Context, uri: Uri, folder: Boolean) {
    val target = pendingSkillImport ?: return
    pendingSkillImport = null
    target.submit(
        action = {
            val bundle =
                withContext(Dispatchers.IO) { SkillImportRepository(context).read(uri, folder) }
            buildJsonObject {
                put("id", target.key ?: bundle.name)
                put("name", bundle.name)
                put("description", bundle.description)
                put("files", JsonObject(bundle.files.mapValues { JsonPrimitive(it.value) }))
            }
        },
        success = { response ->
            (response as JsonObject).forEach { (key, value) -> target.edit(key, value) }
        },
    )
}

internal suspend fun AdministrationViewModel.saveSkill(
    editor: SettingsEntryEditor,
    input: JsonObject,
): JsonElement {
    val body = SkillImport.request(editor.stableRequestId(UUID.randomUUID().toString()), input)
    try {
        return exchange("POST", "/v1/skills", body)
    } catch (failure: Api.HttpFailure) {
        if (failure.status != 409) throw failure
        val catalog = exchange("GET", "/v1/skills") as JsonArray
        val latest =
            catalog
                .map { it as JsonObject }
                .filter {
                    it.settingsObject("reference").settingsText("id") == input.settingsText("id")
                }
                .maxByOrNull { it.settingsObject("reference").settingsText("version").toLong() }
        if (latest != null)
            editor.receiveConflict(
                buildJsonObject {
                    put("id", input.getValue("id"))
                    put("current_version", latest.settingsObject("reference").getValue("version"))
                    put("name", latest.getValue("name"))
                    put("description", latest.getValue("description"))
                }
            )
        throw failure
    }
}
