package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import android.view.inputmethod.EditorInfo
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.PlatformTextInputMethodRequest
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import org.json.JSONObject

/**
 * Direct mutation boundary: intentionally does not use write(), Vault or persistent retry queues.
 */
internal abstract class ProjectValueMutationDialog(
    context: Context,
    private val client: Client,
    private val host: Host,
    private val mutation: ProjectValueMutation,
) : OptionPickerDialog(context) {
    fun interface Client {
        fun get(): Api
    }

    interface Host {
        fun refreshed()

        fun error(message: String)

        fun saved() {
            refreshed()
        }
    }

    private var mutationState by mutableStateOf(ValueMutationState())
    protected val busy
        get() = mutationState.busy

    protected val interrupted
        get() = mutationState.interrupted

    private val observation = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    init {
        setCancelable(false)
        setCanceledOnTouchOutside(false)
    }

    override fun show() {
        super.show()
        observation.launch {
            mutation.state.collect { state ->
                mutationState = state
                if (!completion.open()) return@collect
                if (state.succeeded) {
                    dismiss()
                    host.saved()
                } else state.error?.let(host::error)
            }
        }
        window?.let {
            androidx.core.view.WindowCompat.setDecorFitsSystemWindows(it, false)
            it.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING)
            ActivityContainer.applyInsets(it.decorView)
        }
    }

    protected fun send(method: String, path: String, body: JSONObject?) {
        if (busy || interrupted || !completion.open()) return
        val api =
            try {
                client.get()
            } catch (_: Exception) {
                body?.remove("value")
                host.error("Keine Verbindung zur Factory.")
                return
            }
        mutation.send(body) { api.request(method, path, body) }
        mutationState = mutation.state.value
    }

    override fun dismiss() {
        observation.cancel()
        super.dismiss()
    }

    @Composable
    protected fun Buttons(action: String, accept: () -> Unit) {
        Row(Modifier.fillMaxWidth()) {
            TextButton(
                onClick = {
                    dismiss()
                    if (interrupted) host.refreshed()
                },
                enabled = !busy,
            ) {
                Text(if (interrupted) stringResource(R.string.reload_list) else "Abbrechen")
            }
            TextButton(onClick = accept, enabled = !busy && !interrupted) { Text(action) }
        }
    }

    @Composable
    protected fun MutationNotice() {
        if (interrupted)
            Text("Verbindung beim Speichern unterbrochen. Liste neu laden und Eintrag prüfen.")
    }
}

internal class ProjectValueEditorDialog(
    context: Context,
    data: JSONObject,
    entry: JSONObject?,
    kind: String,
    private val path: String,
    client: ProjectValueMutationDialog.Client,
    host: ProjectValueMutationDialog.Host,
    mutation: ProjectValueMutation = ProjectValueMutation(),
) : ProjectValueMutationDialog(context, client, host, mutation) {
    private val editor = ProjectValueEditor(data, entry, kind)
    private var revision by mutableIntStateOf(0)
    private var errors by mutableStateOf<Map<String, String>>(emptyMap())

    init {
        val title =
            (if (editor.secret) "Secret" else "Wert") +
                if (editor.create) " hinzufügen" else " bearbeiten"
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            revision
            PickerFrame(
                title,
                null,
                metrics.heightPixels * .8f / metrics.density,
                {
                    Column(
                        Modifier.weight(1f, fill = false)
                            .verticalScroll(rememberScrollState())
                            .padding(top = 12.dp)
                    ) {
                        MutationNotice()
                        Field("Key", "key", editor.key, false) { editor.key = it }
                        Field("Beschreibung", "description", editor.description, false) {
                            editor.description = it
                        }
                        if (editor.secret && !editor.create)
                            Toggle(stringResource(R.string.secret_replace), editor.replace) {
                                editor.replace = it
                                if (!it) editor.value = ""
                            }
                        if (editor.sendValue)
                            SecureValueInput(editor.secret) {
                                Field(
                                    if (editor.secret) "Secret" else "Wert",
                                    "value",
                                    editor.value,
                                    editor.secret,
                                ) {
                                    editor.value = it
                                }
                            }
                        Grants("Agenten", editor.agents) { editor.agents = it }
                        Grants("Workflows", editor.workflows) { editor.workflows = it }
                    }
                },
                { Buttons("Speichern", ::save) },
            )
        }
    }

    @Composable
    private fun Field(
        label: String,
        field: String,
        value: String,
        secret: Boolean,
        change: (String) -> Unit,
    ) {
        OutlinedTextField(
            value,
            {
                change(it)
                revision++
            },
            Modifier.fillMaxWidth().padding(bottom = 8.dp).semantics { contentDescription = label },
            enabled = !busy && !interrupted,
            label = { Text(label) },
            isError = errors.containsKey(field),
            supportingText = errors[field]?.let { { Text(it) } },
            minLines = if (field == "value") 2 else 1,
            singleLine = field != "value",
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
    private fun Toggle(label: String, checked: Boolean, change: (Boolean) -> Unit) {
        Row(
            Modifier.fillMaxWidth()
                .toggleable(
                    checked,
                    enabled = !busy && !interrupted,
                    role = Role.Checkbox,
                    onValueChange = {
                        change(it)
                        revision++
                    },
                ),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Checkbox(checked, null, enabled = !busy && !interrupted)
            Text(label, Modifier.padding(start = 8.dp))
        }
    }

    @Composable
    private fun Grants(
        title: String,
        choices: List<ValueGrant>,
        change: (List<ValueGrant>) -> Unit,
    ) {
        Text(title, Modifier.padding(top = 8.dp))
        choices.forEachIndexed { index, choice ->
            Toggle(choice.label, choice.selected) { checked ->
                change(
                    choices.mapIndexed { i, old -> if (i == index) old.toggle(checked) else old }
                )
            }
        }
    }

    private fun save() {
        if (busy || interrupted || !completion.open()) return
        errors = editor.validate()
        if (errors.isNotEmpty()) return
        send(
            if (editor.create) "POST" else "PUT",
            path + if (editor.create) "" else "/" + editor.oldKey,
            editor.body(),
        )
    }

    override fun dismiss() {
        editor.value = ""
        super.dismiss()
    }
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
private fun SecureValueInput(secret: Boolean, content: @Composable () -> Unit) {
    if (!secret) {
        content()
        return
    }
    // Disable Android autofill for this window's Compose tree. Values remain volatile dialog state.
    LocalView.current.apply {
        importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
        isSaveEnabled = false
        isSaveFromParentEnabled = false
    }
    InterceptPlatformTextInput(
        interceptor = { request, next ->
            next.startInputMethod(
                object : PlatformTextInputMethodRequest {
                    override fun createInputConnection(outAttributes: EditorInfo) =
                        request.createInputConnection(outAttributes).also {
                            outAttributes.imeOptions =
                                outAttributes.imeOptions or
                                    EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                            outAttributes.inputType =
                                outAttributes.inputType or
                                    android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                        }
                }
            )
        },
        content = content,
    )
}

internal class ProjectValueDeleteDialog(
    context: Context,
    key: String,
    path: String,
    client: ProjectValueMutationDialog.Client,
    host: ProjectValueMutationDialog.Host,
    mutation: ProjectValueMutation = ProjectValueMutation(),
) : ProjectValueMutationDialog(context, client, host, mutation) {
    init {
        val title = "Eintrag wirklich löschen?"
        setTitle(title)
        val metrics = context.resources.displayMetrics
        content {
            PickerFrame(
                title,
                key,
                metrics.heightPixels * .8f / metrics.density,
                { MutationNotice() },
                { Buttons("Löschen") { send("DELETE", "$path/$key", null) } },
            )
        }
    }
}
