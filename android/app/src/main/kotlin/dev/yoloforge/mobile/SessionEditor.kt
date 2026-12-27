package dev.yoloforge.mobile

import android.content.Context
import android.net.Uri
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.core.view.isVisible
import java.util.function.BiConsumer
import java.util.function.BooleanSupplier
import java.util.function.Consumer
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

internal fun interface PromptSelection {
    @Throws(JSONException::class)
    fun get(): JSONObject?
}

/** Composer controller. Native containers only anchor the existing conversation/status host. */
internal class SessionEditor(
    context: Context,
    initialText: String,
    @JvmField val key: String,
    @JvmField val draftPath: String,
    @JvmField var path: String?,
    @JvmField val images: MutableList<JSONObject>,
    @JvmField val files: MutableList<JSONObject>,
    private val save: DraftWriter,
    private val attachAction: Consumer<SessionEditor>,
    private val normalPaste: BiConsumer<SessionEditor, Uri>,
    private val preview: BiConsumer<JSONObject, Runnable?>,
    private val deliverySupported: BooleanSupplier,
) {
    fun interface DraftWriter {
        fun save(key: String, text: String, images: List<@JvmSuppressWildcards JSONObject>, files: List<@JvmSuppressWildcards JSONObject>)
    }

    @JvmField val container = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        setBackgroundColor(android.graphics.Color.BLACK)
        setPadding(FactoryStyle.dp(context, 10), FactoryStyle.dp(context, 8), FactoryStyle.dp(context, 10), FactoryStyle.dp(context, 8))
    }
    @JvmField val footer = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.END or Gravity.CENTER_VERTICAL
    }
    private val textState = ComposerTextState(initialText)
    private val focus = FocusRequester()
    private var focused = false
    private var focusRequests by mutableIntStateOf(0)
    private var ui by mutableStateOf(ComposerUiState())
    private var attach: Runnable = Runnable { attachAction.accept(this) }
    private var questionImages: MutableList<JSONObject> = ArrayList()
    private var questionImagesLocked = false
    private var saveQuestionImages: Runnable? = null
    private var navigation by mutableStateOf<SessionFamilyNavigation?>(null)
    private var selectSession: (String?) -> Unit = {}
    private var openShell: (String) -> Unit = {}
    private var moreSessions: () -> Unit = {}

    @JvmField val persist = Runnable { save.save(key, normalText(), images, files) }
    @JvmField val update = Runnable { refreshAttachments() }
    @JvmField var selection: PromptSelection? = null
    @JvmField var answerAction: Runnable? = null
    @JvmField var sendDelivery: Consumer<String>? = null
    @JvmField var intentImplementation: Boolean = false
    @JvmField var intentSession: Boolean = false
    @JvmField var intentInput: Boolean = false
    @JvmField var intentLabel: String? = null
    @JvmField var intentMode: IntentHistoryPolicy.Mode? = null
    @JvmField var editAnswer: Consumer<String>? = null
    @JvmField var pasteAnswerImage: Consumer<Uri>? = null

    init {
        container.addView(compose(context) {
            ComposerBody(
                textState.field, ui, focus, focusRequests, ::publishEdit, ::send, ::paste,
                ::openImage, ::removeFile,
                focusChanged = { focused = it },
            )
        }, LinearLayout.LayoutParams(-1, -2))
        footer.addView(compose(context) {
            ComposerActions(ui, ::send, attach = { if (ui.attachBlocked == null) attach.run() }, navigation = {
                navigation?.let { SessionNavigationContent(it, selectSession, openShell, moreSessions) }
            })
        }, LinearLayout.LayoutParams(-1, -2))
        container.addView(footer, LinearLayout.LayoutParams(-1, -2))
        refreshAttachments()
    }

    private fun compose(context: Context, content: @androidx.compose.runtime.Composable () -> Unit): ComposeView =
        ComposeView(context).apply {
            setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
            setContent { YoloTheme { content() } }
        }

    fun isShown(): Boolean = container.isShown
    fun isFocused(): Boolean = focused && container.hasWindowFocus()
    fun requestFocus() { focusRequests++ }
    fun canAttach(): Boolean = answerAction == null && ComposerPolicy.normalAttachmentTarget(path, ui, container.isVisible)
    fun text(): String = textState.text()
    fun normalText(): String = textState.normalText()
    fun sendEnabled(): Boolean = ui.blocked == null
    fun navigation(state: SessionFamilyNavigation, select: (String?) -> Unit, shell: (String) -> Unit, more: () -> Unit) {
        navigation = state
        selectSession = select; openShell = shell; moreSessions = more
        if (!ui.answering) ui = ui.copy(editable = state.selected == null,
            blocked = if (state.selected != null) "Subsessions können nur auf native Rückfragen antworten." else ui.blocked)
    }

    private fun publishEdit(text: String) {
        if (textState.observe(text)) editAnswer?.accept(text)
    }

    private fun send(delivery: String) {
        flushEdit()
        if (sendEnabled()) sendDelivery?.accept(PromptDelivery.effective(delivery,
            answerAction == null && (intentInput || intentImplementation && path?.endsWith("/queued-prompt") == true)))
    }

    /** Read the canonical field before a semantic command; do not wait for a composition observer. */
    fun flushEdit() {
        textState.publish { editAnswer?.accept(it) }
    }

    private fun paste(uri: Uri) {
        if (!ui.editable) return
        if (answerAction != null) pasteAnswerImage?.accept(uri)
        else if (canAttach()) normalPaste.accept(this, uri)
    }

    fun answerMode(text: String, editable: Boolean, action: Runnable, change: Consumer<String>?) {
        textState.answer(text, answerAction == null)
        answerAction = action
        editAnswer = null
        editAnswer = if (editable) change else null
        ui = ui.copy(answering = true, editable = editable)
        container.visibility = View.VISIBLE
    }

    fun leaveAnswerMode() {
        if (answerAction == null) return
        answerAction = null
        editAnswer = null
        pasteAnswerImage = null
        textState.resume()
        ui = ui.copy(answering = false, editable = true)
        refreshAttachments()
    }

    fun action(label: String, blocked: String?, answering: Boolean) {
        if (!answering) attach = Runnable { attachAction.accept(this) }
        ui = ui.copy(
            answering = answering,
            editable = if (answering) ui.editable else navigation?.selected == null,
            blocked = if (!answering && navigation?.selected != null) "Subsessions können nur auf native Rückfragen antworten." else blocked,
            sendLabel = if (answering) label else intentLabel ?: if (path?.endsWith("/implementation-prompt") == true) "Nacharbeit anfordern"
                else if (intentImplementation) "Reinrufen" else "Senden",
            actionDescription = label,
            attachVisible = !answering,
            attachLabel = "Bilder und Dateien hinzufügen",
            attachBlocked = if (!answering && navigation?.selected != null) "Subsessions können nur auf native Rückfragen antworten." else blocked,
            deliveryMenu = !answering && navigation?.selected == null && (!intentSession || intentImplementation && (intentInput || path?.endsWith("/queued-prompt") == true) && blocked == null)
                && PromptDelivery.target(path, "steer") != null && deliverySupported.asBoolean,
            intentImplementation = intentImplementation,
        )
        if (!answering) intentMode?.let { ui = IntentHistoryPolicy.composer(ui, it, blocked, container.context.intentHistoryPromptLabel(it)) }
        refreshAttachments()
    }

    fun answerAttachmentAction(blocked: String?, action: Runnable) {
        attach = action
        ui = ui.copy(attachVisible = true, attachLabel = "Bilder hinzufügen", attachBlocked = blocked)
    }

    fun answerImages(images: MutableList<JSONObject>, locked: Boolean, save: Runnable) {
        questionImages = images
        questionImagesLocked = locked
        saveQuestionImages = save
        refreshAttachments()
    }

    private fun refreshAttachments() {
        val visible = if (ui.answering) questionImages else images
        ui = ui.copy(
            images = visible.map { ComposerAttachment(System.identityHashCode(it), it.optString("name", "Bild"), it.optString("data")) },
            files = if (ui.answering) emptyList() else files.map { ComposerAttachment(System.identityHashCode(it), it.optString("name", "Datei")) },
            attachmentsEditable = !ui.answering || !questionImagesLocked,
        )
    }

    private fun openImage(id: Int) {
        val source = if (ui.answering) questionImages else images
        val image = source.firstOrNull { System.identityHashCode(it) == id } ?: return
        val answering = ui.answering
        val changed = if (answering && questionImagesLocked) null else Runnable {
            // The preview may outlive a choice/session switch. Remove only from its original collection.
            if (answering) {
                if (questionImages === source) {
                    source.remove(image)
                    saveQuestionImages?.run()
                }
            } else {
                images.remove(image)
                persist.run()
            }
            refreshAttachments()
        }
        preview.accept(image, changed)
    }

    private fun removeFile(id: Int) {
        if (ui.answering) return
        val file = files.firstOrNull { System.identityHashCode(it) == id } ?: return
        files.remove(file)
        refreshAttachments()
        persist.run()
    }

    fun delivered(draftKey: String, sent: JSONObject) {
        if (key != draftKey) return
        val sameImages = JSONArray(images).toString() == (sent.optJSONArray("images")?.toString() ?: "null")
        val sameFiles = JSONArray(files).toString() == (sent.optJSONArray("files")?.toString() ?: "null")
        if (sameImages && sameFiles && textState.acknowledge(sent.optString("prompt"))) {
            images.clear()
            files.clear()
            refreshAttachments()
        }
        persist.run()
    }

}
