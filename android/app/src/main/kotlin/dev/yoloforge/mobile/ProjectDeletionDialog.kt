package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

internal class ProjectDeletionConfirmation(private val name: String) {
    fun matches(value: String): Boolean = name.isNotEmpty() && value == name
}

internal class ProjectDeletionDialog(
    context: Context,
    name: String,
    private val commit: (String) -> Boolean,
) : OptionPickerDialog(context) {
    override val maxWidthDp = 488
    private val confirmation = ProjectDeletionConfirmation(name)
    private var typed by mutableStateOf("")
    private var submitting by mutableStateOf(false)

    init {
        setTitle("Projekt löschen")
        val metrics = context.resources.displayMetrics
        val reason = "Gib zur Bestätigung den vollständigen Projektnamen ein."
        content {
            val enabled = confirmation.matches(typed) && !submitting
            ConfirmationScreen(
                "Projekt löschen",
                "„$name“ aus der Factory entfernen? Repository-Dateien und Historie bleiben erhalten. Laufende oder eingereihte Aufträge verhindern das Löschen.",
                "Löschen",
                enabled,
                if (submitting) "Projektlöschung wird übermittelt."
                else if (enabled) null else reason,
                metrics.heightPixels * .8f / metrics.density,
                ::dismiss,
                ::accept,
            ) {
                OutlinedTextField(
                    typed,
                    { typed = it },
                    Modifier.fillMaxWidth().padding(top = 12.dp).semantics {
                        contentDescription = "Vollständiger Projektname"
                    },
                    label = { Text("Vollständiger Projektname") },
                    singleLine = true,
                    enabled = !submitting,
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
                )
            }
        }
    }

    private fun accept() {
        if (submitting || !completion.open() || !confirmation.matches(typed)) return
        submitting = true
        if (commit(typed)) {
            completion.claim()
            dismiss()
        } else submitting = false
    }
}
