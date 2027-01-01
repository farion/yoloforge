package dev.yoloforge.mobile

import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

@Composable
internal fun DeviceAdministration(
    model: AdministrationViewModel,
    document: SettingsDocument,
    close: () -> Unit,
) {
    val editor = model.editor
    var revoke by remember { mutableStateOf<JsonObject?>(null) }
    DeviceSettings(
        document,
        editor,
        create = {
            editor.open(
                "Zugang hinzufügen",
                null,
                JsonObject(mapOf("role" to JsonPrimitive("operator"))),
            )
        },
        revoke = { revoke = it },
        submit = {
            editor.submit(
                action = { input ->
                    require(input.settingsText("name").isNotBlank()) { "Gerätename fehlt." }
                    model.exchange(
                        "POST",
                        "/v1/devices",
                        buildJsonObject {
                            put("name", input.settingsText("name").trim())
                            put("role", input.settingsText("role"))
                            put("runner_id", JsonNull)
                        },
                    )
                },
                success = { model.refresh(document) },
            )
        },
    )
    revoke?.let { device ->
        SettingsConfirmation(
            "Zugang widerrufen",
            settingsMessage(SettingsMessage.DeviceRevoke, device.settingsText("name")),
            { revoke = null },
            {
                revoke = null
                editor.submit(
                    { model.exchange("POST", "/v1/devices/${device.settingsText("id")}/revoke") },
                    {
                        editor.close(force = true)
                        revoke = null
                        model.refresh(document)
                    },
                )
            },
        )
    }
    if (document.error != null) TextButton(close) { SettingsText("Zurück") }
}

@Composable
internal fun SkillAdministration(
    model: AdministrationViewModel,
    document: SettingsDocument,
    chooseFiles: (Boolean) -> Unit,
) {
    val editor = model.editor
    if (model.project != null) {
        ProjectSkillSettings(document, model.choices)
        return
    }
    FactorySkillSettings(
        document,
        editor,
        create = { skill ->
            val reference = skill?.settingsObject("reference")
            editor.open(
                if (skill == null) "Skill importieren" else "Neue Skill-Version",
                reference?.settingsText("id"),
                buildJsonObject {
                    put("id", reference?.settingsText("id").orEmpty())
                    put("name", skill?.settingsText("name").orEmpty())
                    put("description", skill?.settingsText("description").orEmpty())
                    put("current_version", reference?.get("version") ?: JsonPrimitive(0))
                },
            )
        },
        submit = {
            editor.submit(
                action = { input -> model.saveSkill(editor, input) },
                success = {
                    editor.close(force = true)
                    model.refresh(document)
                },
            )
        },
        chooseFiles = chooseFiles,
    )
}
