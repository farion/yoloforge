package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull

fun JsonObject.settingsText(key: String) = string(key)

fun JsonObject.settingsObject(key: String) = objectAt(key)

fun JsonObject.settingsEntries(key: String = "entries") =
    (get(key) as? JsonArray).orEmpty().mapNotNull { it as? JsonObject }

fun JsonObject.settingsBoolean(key: String) = (get(key) as? JsonPrimitive)?.booleanOrNull == true

@Composable
fun EntryInput(
    editor: SettingsEntryEditor,
    key: String,
    title: String,
    secret: Boolean = false,
    keyboard: KeyboardType = KeyboardType.Text,
    help: String? = null,
) {
    SettingsInput(
        title,
        editor.draft.string(key),
        { editor.edit(key, JsonPrimitive(it)) },
        secret,
        keyboard,
        help,
    )
}

@Composable
fun EntryFooter(editor: SettingsEntryEditor, submit: () -> Unit) {
    if (editor.incoming != null) {
        SettingsText("Der Eintrag wurde auf der Factory geändert. Deine Eingaben bleiben erhalten.")
        TextButton({ editor.resolveConflict(true) }, enabled = !editor.busy) {
            SettingsText("Eigene Änderungen auf den neuen Stand anwenden")
        }
        TextButton({ editor.resolveConflict(false) }, enabled = !editor.busy) {
            SettingsText("Factory-Stand übernehmen")
        }
    }
    SettingsSaveFooter(
        (editor.key == null || editor.changed) && editor.incoming == null,
        editor.busy,
        editor.error,
        submit,
    )
    TextButton({ editor.close() }, enabled = !editor.busy) { SettingsText("Abbrechen") }
    if (editor.confirmDiscard) {
        SettingsConfirmation(
            "Änderungen verwerfen?",
            "Ungespeicherte Eingaben werden entfernt.",
            { editor.confirmDiscard = false },
            { editor.close(force = true) },
        )
    }
}

@Composable
fun SettingsEntryLayout(
    editor: SettingsEntryEditor,
    submit: () -> Unit,
    content: @Composable () -> Unit,
) {
    Column(Modifier.fillMaxSize()) {
        Box(Modifier.weight(1f)) { SettingsColumn(content) }
        EntryFooter(editor, submit)
    }
}

@Composable
fun EntryGrants(
    editor: SettingsEntryEditor,
    key: String,
    title: String,
    choices: List<Pair<JsonElement, String>>,
) {
    SettingsHeading(title)
    val selected = (editor.draft[key] as? JsonArray).orEmpty()
    choices.forEach { (id, name) ->
        SettingsCheck(name, id in selected) {
            editor.edit(
                key,
                JsonArray(
                    if (it) (selected + id).distinct() else selected.filter { item -> item != id }
                ),
            )
        }
    }
}
