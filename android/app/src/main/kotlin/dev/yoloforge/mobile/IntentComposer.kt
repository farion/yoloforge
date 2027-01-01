package dev.yoloforge.mobile

import android.content.Context
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import org.json.JSONObject

internal data class IntentComposerOptions(
    val grillMe: Boolean,
    val projectKnowledge: Boolean,
    val runnerSelectable: Boolean,
    val runnerLabel: String,
    val dependencies: Map<String, String> = emptyMap(),
    val preparingAttachments: Boolean = false,
)

internal interface IntentComposerEvents {
    fun chooseDependencies()

    fun removeDependency(id: String)

    fun chooseModel()

    fun chooseMcps()

    fun chooseRunner()

    fun toggleGrillMe()

    fun toggleProjectKnowledge()

    fun pickAttachment()

    fun pasteImage(uri: Uri)

    fun deleteDraft()

    fun submit(mode: IntentSubmitMode)

    fun modeChanged(mode: IntentSubmitMode)

    fun draftChanged()
}

/** Separate Intent editor with a canonical in-memory field; no networking or storage ownership. */
internal class IntentComposer(
    context: Context,
    initialText: String,
    private val pictures: MutableList<JSONObject>,
    private val files: MutableList<JSONObject>,
    private val queued: Boolean,
    initialMode: IntentSubmitMode,
    private val deleteVisible: Boolean,
    private val deleteBlocked: String?,
    private val events: IntentComposerEvents,
    private val preview: (JSONObject, (() -> Unit)?) -> Unit,
) {
    private val textState = ComposerTextState(initialText)
    private val focus = FocusRequester()
    private var focusRequests by mutableIntStateOf(0)
    private var ui by mutableStateOf(ComposerUiState())
    private var error by mutableStateOf<String?>(null)
    private var mode by mutableStateOf(initialMode)
    private var options by mutableStateOf(IntentComposerOptions(false, true, false, "Auto Runner"))
    private var preparingClipboard by mutableIntStateOf(0)

    val body =
        ComposeView(context).apply {
            setViewCompositionStrategy(
                ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
            )
            setContent {
                YoloTheme {
                    ComposerBody(
                        AndroidComposerPlatform,
                        textState.field,
                        ui,
                        focus,
                        focusRequests,
                        edit = { if (textState.observe(it)) error = null },
                        send = {},
                        paste = events::pasteImage,
                        preview = ::openImage,
                        removeFile = ::removeFile,
                        selectOriginal = ::selectOriginal,
                        description = "Was soll bearbeitet werden?",
                        hint = "Was soll bearbeitet werden?",
                        minLines = 5,
                        maxLines = Int.MAX_VALUE,
                        submitOnEnter = false,
                        error = error,
                    )
                }
            }
        }

    val actions =
        ComposeView(context).apply {
            setViewCompositionStrategy(
                ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
            )
            setContent {
                YoloTheme {
                    androidx.compose.foundation.layout.Column {
                        DependencyChips(options.dependencies, events)
                        IntentComposerActions(
                            options.copy(preparingAttachments = preparingClipboard > 0),
                            mode,
                            queued,
                            deleteVisible,
                            deleteBlocked,
                            events,
                        ) { selected ->
                            mode = selected
                            events.modeChanged(selected)
                        }
                    }
                }
            }
        }

    init {
        refreshAttachments()
    }

    fun text(): String = textState.text()

    fun requestFocus() {
        focusRequests++
    }

    fun preparingClipboard(active: Boolean) {
        preparingClipboard += if (active) 1 else -1
    }

    fun showError(message: String) {
        error = message
    }

    fun configure(options: IntentComposerOptions) {
        this.options = options
    }

    fun refreshAttachments() {
        ui =
            ui.copy(
                images =
                    pictures.map {
                        ComposerAttachment(
                            System.identityHashCode(it),
                            it.optString("name", "Bild"),
                            it.optString("data"),
                            ClipboardImages.originalSelected(it),
                        )
                    },
                files =
                    files.map {
                        ComposerAttachment(
                            System.identityHashCode(it),
                            it.optString("name", "Datei"),
                        )
                    },
            )
    }

    private fun openImage(id: Int) {
        val image = pictures.firstOrNull { System.identityHashCode(it) == id } ?: return
        preview(
            image,
            {
                pictures.remove(image)
                refreshAttachments()
                events.draftChanged()
            },
        )
    }

    private fun selectOriginal(id: Int, original: Boolean) {
        val image = pictures.firstOrNull { System.identityHashCode(it) == id } ?: return
        ClipboardImages.select(image, original)
        refreshAttachments()
        events.draftChanged()
    }

    private fun removeFile(id: Int) {
        val file = files.firstOrNull { System.identityHashCode(it) == id } ?: return
        files.remove(file)
        refreshAttachments()
        events.draftChanged()
    }
}
