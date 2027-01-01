package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.onEach
import kotlinx.coroutines.launch

internal class AdministrationValuesState(private val scope: CoroutineScope) {
    var editor by mutableStateOf<ProjectValueEditor?>(null)
    var mutation by mutableStateOf(ValueMutationState())
    var deleting by mutableStateOf<String?>(null)
    var confirmClose by mutableStateOf(false)

    fun submit(
        model: AdministrationViewModel,
        document: SettingsDocument,
        body: ProjectValueSubmission,
    ) {
        if (mutation.busy || mutation.interrupted) return
        val state = editor ?: return
        val path = model.path() + if (state.create) "" else "/${state.oldKey}"
        val api = requireNotNull(model.client)
        val operation = ProjectValueMutation()
        val payload = body.toJson()
        scope.launch {
            operation.state
                .onEach {
                    mutation = it
                    if (it.succeeded) {
                        state.clearValue()
                        editor = null
                        model.refresh(document)
                    }
                }
                .first { it.succeeded || it.interrupted || it.error != null }
        }
        operation.send(payload) {
            api.requestJson(if (state.create) "POST" else "PUT", path, payload)
        }
    }

    fun clear() {
        editor?.clearValue()
        editor = null
        mutation = ValueMutationState()
        deleting = null
        confirmClose = false
    }
}

@Composable
internal fun MainActivity.AdministrationValues(
    model: AdministrationViewModel,
    document: SettingsDocument,
) {
    val state = model.values
    val catalog = document.draft ?: return
    val editor = state.editor
    if (editor != null) {
        ProjectValueEditorScreen(
            editor,
            state.mutation,
            with(LocalDensity.current) {
                LocalWindowInfo.current.containerSize.height.toDp().value
            },
            "Neu laden",
            "Secret ersetzen",
            secureInput = { SecureValueInput(it) },
            cancel = {
                if (state.mutation.interrupted) {
                    state.clear()
                    model.refresh(document)
                } else state.confirmClose = true
            },
            save = { state.submit(model, document, it) },
        )
        state.mutation.error?.let { Text(it) }
        if (state.confirmClose)
            SettingsConfirmation(
                "Eingaben verwerfen?",
                "Ungespeicherte Eingaben werden entfernt.",
                { state.confirmClose = false },
                {
                    editor.clearValue()
                    state.editor = null
                    state.confirmClose = false
                },
            )
        return
    }
    ValueSettingsList(
        document,
        add = { kind ->
            state.mutation = ValueMutationState()
            state.editor =
                ProjectValueEditor(settingsValueGrants(catalog, model.project == null), null, kind)
        },
        edit = { entry ->
            state.mutation = ValueMutationState()
            state.editor =
                ProjectValueEditor(
                    settingsValueGrants(catalog, model.project == null),
                    entry,
                    entry.kind,
                )
        },
        remove = { state.deleting = it },
    )
    state.deleting?.let { key ->
        SettingsConfirmation(
            "Eintrag löschen?",
            settingsMessage(SettingsMessage.ValueDelete, key),
            { state.deleting = null },
            {
                model.editor.open("Eintrag löschen", key, catalog)
                model.editor.submit(
                    { model.exchange("DELETE", "${model.path()}/$key") },
                    {
                        state.deleting = null
                        model.editor.close(force = true)
                        model.refresh(document)
                    },
                )
            },
        )
    }
}
