package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import android.view.inputmethod.EditorInfo
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.PlatformTextInputMethodRequest
import androidx.compose.ui.res.stringResource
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
    private val client: () -> Api,
    private val host: Host,
    private val mutation: ProjectValueMutation,
) : OptionPickerDialog(context) {
    interface Host {
        fun refreshed()

        fun error(message: String)

        fun saved() {
            refreshed()
        }
    }

    protected var mutationState by mutableStateOf(ValueMutationState())
        private set

    protected val maxHeight =
        context.resources.displayMetrics.let { it.heightPixels * .8f / it.density }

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
        if (!mutationState.editable || !completion.open()) {
            body?.remove("value")
            return
        }
        val api =
            try {
                client()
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

    protected fun cancelOrReload() {
        dismiss()
        if (mutationState.interrupted) host.refreshed()
    }
}

internal class ProjectValueEditorDialog(
    context: Context,
    catalog: ProjectValueGrants,
    entry: ProjectValueEntry?,
    kind: ProjectValueKind,
    private val path: String,
    client: () -> Api,
    host: ProjectValueMutationDialog.Host,
    mutation: ProjectValueMutation = ProjectValueMutation(),
) : ProjectValueMutationDialog(context, client, host, mutation) {
    private val editor = ProjectValueEditor(catalog, entry, kind)

    init {
        setTitle(editor.title)
        content {
            ProjectValueEditorScreen(
                editor,
                mutationState,
                maxHeight,
                stringResource(R.string.reload_list),
                stringResource(R.string.secret_replace),
                { SecureValueInput(it) },
                ::cancelOrReload,
                ::save,
            )
        }
    }

    private fun save(submission: ProjectValueSubmission) {
        send(
            if (editor.create) "POST" else "PUT",
            path + if (editor.create) "" else "/" + editor.oldKey,
            submission.toJson(),
        )
    }

    override fun dismiss() {
        editor.clearValue()
        super.dismiss()
    }
}

@OptIn(ExperimentalComposeUiApi::class)
@Composable
internal fun SecureValueInput(content: @Composable () -> Unit) {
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
    client: () -> Api,
    host: ProjectValueMutationDialog.Host,
    mutation: ProjectValueMutation = ProjectValueMutation(),
) : ProjectValueMutationDialog(context, client, host, mutation) {
    init {
        setTitle(PROJECT_VALUE_DELETE_TITLE)
        content {
            ProjectValueDeleteScreen(
                key,
                mutationState,
                maxHeight,
                stringResource(R.string.reload_list),
                ::cancelOrReload,
            ) {
                send("DELETE", "$path/$key", null)
            }
        }
    }
}
