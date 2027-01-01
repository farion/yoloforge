package dev.yoloforge.mobile

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp

data class ValueMutationState(
    val busy: Boolean = false,
    val interrupted: Boolean = false,
    val error: String? = null,
    val succeeded: Boolean = false,
) {
    val editable: Boolean
        get() = !busy && !interrupted
}

@Composable
fun ProjectValueEditorScreen(
    editor: ProjectValueEditor,
    mutation: ValueMutationState,
    maxHeight: Float,
    reloadLabel: String,
    replaceLabel: String,
    secureInput: @Composable (@Composable () -> Unit) -> Unit,
    cancel: () -> Unit,
    save: (ProjectValueSubmission) -> Unit,
) {
    var errors by remember(editor) { mutableStateOf(emptyMap<ProjectValueField, String>()) }
    PickerFrame(
        settingsLabel(editor.title),
        null,
        maxHeight,
        {
            Column(
                Modifier.weight(1f, fill = false)
                    .verticalScroll(rememberScrollState())
                    .padding(top = 12.dp)
            ) {
                MutationNotice(mutation)
                ValueField("Key", ProjectValueField.KEY, editor.key, mutation, errors) {
                    editor.key = it
                }
                ValueField(
                    "Beschreibung",
                    ProjectValueField.DESCRIPTION,
                    editor.description,
                    mutation,
                    errors,
                ) {
                    editor.description = it
                }
                if (editor.secret && !editor.create)
                    ValueToggle(
                        settingsLabel(replaceLabel),
                        editor.replace,
                        mutation,
                        editor::replaceSecret,
                    )
                if (editor.sendValue) {
                    val content: @Composable () -> Unit = {
                        ValueField(
                            editor.kind.label,
                            ProjectValueField.VALUE,
                            editor.value,
                            mutation,
                            errors,
                            editor.secret,
                        ) {
                            editor.value = it
                        }
                    }
                    if (editor.secret) secureInput(content) else content()
                }
                if (editor.projects.isNotEmpty())
                    Grants("Projekte", editor.projects, mutation) { editor.projects = it }
                Grants("Agenten", editor.agents, mutation) { editor.agents = it }
                Grants("Workflows", editor.workflows, mutation) { editor.workflows = it }
            }
        },
        {
            MutationButtons("Speichern", mutation, reloadLabel, cancel) {
                if (mutation.editable) {
                    errors = editor.validate()
                    if (errors.isEmpty()) save(editor.submission())
                }
            }
        },
    )
}

const val PROJECT_VALUE_DELETE_TITLE = "Eintrag wirklich löschen?"

@Composable
fun ProjectValueDeleteScreen(
    key: String,
    mutation: ValueMutationState,
    maxHeight: Float,
    reloadLabel: String,
    cancel: () -> Unit,
    delete: () -> Unit,
) {
    PickerFrame(
        settingsLabel(PROJECT_VALUE_DELETE_TITLE),
        key,
        maxHeight,
        { MutationNotice(mutation) },
        { MutationButtons("Löschen", mutation, reloadLabel, cancel, delete) },
    )
}

@Composable
private fun MutationButtons(
    action: String,
    mutation: ValueMutationState,
    reloadLabel: String,
    cancel: () -> Unit,
    accept: () -> Unit,
) {
    Row(Modifier.fillMaxWidth()) {
        TextButton(onClick = cancel, enabled = !mutation.busy) {
            SettingsText(if (mutation.interrupted) reloadLabel else "Abbrechen")
        }
        TextButton(onClick = accept, enabled = mutation.editable) { SettingsText(action) }
    }
}

@Composable
private fun MutationNotice(mutation: ValueMutationState) {
    if (mutation.interrupted)
        SettingsText("Verbindung beim Speichern unterbrochen. Liste neu laden und Eintrag prüfen.")
}

@Composable
private fun ValueField(
    label: String,
    field: ProjectValueField,
    value: String,
    mutation: ValueMutationState,
    errors: Map<ProjectValueField, String>,
    secret: Boolean = false,
    change: (String) -> Unit,
) {
    FormTextInput(
        value,
        change,
        settingsLabel(label),
        Modifier.padding(bottom = 8.dp),
        label = settingsLabel(label),
        enabled = mutation.editable,
        error = errors[field]?.let { settingsLabel(it) },
        minLines = if (field == ProjectValueField.VALUE) 2 else 1,
        singleLine = field != ProjectValueField.VALUE,
        visualTransformation =
            if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions =
            KeyboardOptions(
                autoCorrectEnabled = false,
                keyboardType = if (secret) KeyboardType.Password else KeyboardType.Text,
            ),
    )
}

@Composable
private fun ValueToggle(
    label: String,
    checked: Boolean,
    mutation: ValueMutationState,
    change: (Boolean) -> Unit,
) {
    FormCheck(
        checked,
        label = label,
        enabled = mutation.editable,
        minHeight = 0.dp,
        labelPadding = 8.dp,
        change = change,
    )
}

@Composable
private fun Grants(
    title: String,
    choices: List<ValueGrant>,
    mutation: ValueMutationState,
    change: (List<ValueGrant>) -> Unit,
) {
    Text(settingsLabel(title), Modifier.padding(top = 8.dp))
    choices.forEachIndexed { index, choice ->
        ValueToggle(choice.label, choice.selected, mutation) { checked ->
            change(choices.toMutableList().apply { this[index] = choice.toggle(checked) })
        }
    }
}
