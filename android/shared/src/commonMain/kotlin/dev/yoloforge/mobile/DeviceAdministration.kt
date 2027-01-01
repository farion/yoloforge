package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

@Composable
fun DeviceSettings(
    document: SettingsDocument,
    editor: SettingsEntryEditor,
    create: () -> Unit,
    revoke: (JsonObject) -> Unit,
    submit: () -> Unit,
) {
    val operatorLabel = settingsLabel("Bedienung")
    if (editor.title != null && (editor.result as? JsonObject)?.get("token") == null) {
        SettingsEntryLayout(editor, submit) {
            EntryInput(editor, "name", "Gerätename")
            SettingsChoice(
                "Berechtigung",
                editor.draft.string("role").ifEmpty { "operator" },
                listOf("operator", "admin"),
                { if (it == "admin") "Administration" else operatorLabel },
            ) {
                editor.edit("role", JsonPrimitive(it))
            }
            SettingsText(
                "Neue Zugänge erlauben die Verbindung mit dieser Factory. Schlüssel vertraulich behandeln."
            )
        }
        return
    }
    SettingsColumn {
        val credential = editor.result as? JsonObject
        var reveal by remember(credential) { mutableStateOf(false) }
        if (credential?.get("token") != null) {
            SettingsText("Zugang erstellt. Der Schlüssel wird nur jetzt angezeigt.")
            LocalSettingsSecretInput.current {
                SettingsInput("Zugangsschlüssel", credential.string("token"), {}, secret = !reveal)
            }
            TextButton({ reveal = !reveal }) {
                SettingsText(if (reveal) "Schlüssel verbergen" else "Schlüssel anzeigen")
            }
            TextButton({ editor.close(force = true) }) { SettingsText("Schließen") }
            return@SettingsColumn
        }
        SettingsHeading("AKTIVE GERÄTE UND ZUGÄNGE")
        TextButton(create) { SettingsText("Zugang hinzufügen") }
        document.draft
            ?.settingsEntries()
            .orEmpty()
            .filterNot { it.settingsBoolean("revoked") }
            .forEach { device ->
                SettingsLink(
                    device.string("name"),
                    when (device.string("role")) {
                        "admin" -> "Administration"
                        "runner" -> "Runner"
                        else -> operatorLabel
                    },
                ) {
                    revoke(device)
                }
            }
        document.error?.let { Text(it) }
        editor.error?.let { Text(it) }
    }
}
