package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.net.URI
import java.util.concurrent.Callable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import org.json.JSONException
import org.json.JSONObject

internal fun previewLink(document: String, link: String): String? {
    if (!TranscriptMarkdown.localFileTarget(link)) return null
    val relative = link.replace('\\', '/')
    if (
        relative.startsWith('/') ||
            relative.startsWith("file:", true) ||
            relative.getOrNull(1) == ':'
    )
        return link
    val path = document.replace('\\', '/')
    return runCatching {
            URI.create(path.replace(" ", "%20")).resolve(relative.replace(" ", "%20")).toString()
        }
        .getOrNull()
        ?.takeUnless { it.startsWith("../") || it.contains("/../") }
}

internal data class FilePreviewResult(val text: String?, val label: Int) {
    fun markdown(target: String): List<RichTranscriptBlock>? {
        val extension =
            target.substringBefore('#').substringBefore('?').substringAfterLast('.', "").lowercase()
        if (text == null || extension !in setOf("md", "markdown", "mdown", "mkd", "mkdn"))
            return null
        return TranscriptRichTextProjection.markdown(text).takeIf { it.isNotEmpty() }
    }

    companion object {
        fun project(reply: JSONObject): FilePreviewResult =
            when (reply.getString("status")) {
                "text" ->
                    reply.getString("content").let {
                        if (it.isEmpty()) FilePreviewResult(null, R.string.open_code_file_empty)
                        else FilePreviewResult(it, 0)
                    }
                "runner_unavailable" ->
                    FilePreviewResult(null, R.string.open_code_file_runner_unavailable)
                "workspace_unavailable" ->
                    FilePreviewResult(null, R.string.open_code_file_workspace_unavailable)
                "file_unavailable" -> FilePreviewResult(null, R.string.open_code_file_unavailable)
                "file",
                "image",
                "too_large",
                "not_text" -> FilePreviewResult(null, 0)
                else -> throw JSONException("Unknown file preview status")
            }
    }
}

internal class FilePreviewDialog(
    context: Context,
    private val target: String,
    private val active: () -> Boolean,
    private val failure: () -> Unit,
    private val save: (() -> Unit)? = null,
    private val share: (() -> Unit)? = null,
    private val image: ((JSONObject) -> Unit)? = null,
    private val model: (() -> Unit)? = null,
    links: MediaLinks? = null,
) :
    OutputDialogWindow(
        context,
        context.getString(R.string.open_code_file_preview),
        context.getString(android.R.string.cancel),
        null,
    ) {
    private val reads = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val body = FilePreviewBody(context, target, save, share, links)
    private var requested = false

    init {
        replaceContent(body, false, false)
    }

    fun load(read: Callable<JSONObject>) {
        if (requested || !isShowing || !active()) return
        requested = true
        reads.launch {
            val reply =
                try {
                    runInterruptible(Dispatchers.IO) { read.call() }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    failed()
                    return@launch
                }
            val result =
                try {
                    FilePreviewResult.project(reply)
                } catch (_: Exception) {
                    failed()
                    return@launch
                }
            val markdown = runInterruptible(Dispatchers.Default) { result.markdown(target) }
            if (isShowing && active()) {
                if (GlbPreviewPolicy.select(target, reply.optString("status")) && model != null) {
                    dismiss()
                    model.invoke()
                } else if (reply.optString("status") == "image" && image != null) {
                    dismiss()
                    image.invoke(reply)
                } else {
                    body.show(
                        result.text ?: result.label.takeIf { it != 0 }?.let(context::getString),
                        reply.optString("status") in
                            listOf("text", "file", "too_large", "not_text"),
                        markdown,
                    )
                    if (result.text == null && result.label == 0) {
                        scroll.layoutParams =
                            (scroll.layoutParams as android.widget.LinearLayout.LayoutParams)
                                .apply {
                                    height = android.view.ViewGroup.LayoutParams.WRAP_CONTENT
                                    weight = 0f
                                }
                        window?.setLayout(
                            minOf(
                                context.resources.displayMetrics.widthPixels -
                                    FactoryStyle.dp(context, 32),
                                FactoryStyle.dp(context, 480),
                            ),
                            android.view.ViewGroup.LayoutParams.WRAP_CONTENT,
                        )
                    }
                }
            }
        }
    }

    fun failed() {
        if (!isShowing || !active()) return
        body.show(null)
        failure()
    }

    override fun dismiss() {
        reads.cancel()
        super.dismiss()
    }
}

private class FilePreviewBody
@JvmOverloads
constructor(
    context: Context,
    private val target: String = "",
    private val save: (() -> Unit)? = null,
    private val share: (() -> Unit)? = null,
    private val links: MediaLinks? = null,
) : AbstractComposeView(context) {
    private var markdown by mutableStateOf<List<RichTranscriptBlock>?>(null)
    private var text by mutableStateOf<String?>(null)
    private var loading by mutableStateOf(true)
    private var actions by mutableStateOf(false)

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun show(text: String?, actions: Boolean = false, markdown: List<RichTranscriptBlock>? = null) {
        this.text = text
        this.markdown = markdown
        loading = false
        this.actions = actions
    }

    @Composable
    override fun Content() {
        YoloTheme {
            SelectionContainer {
                Column {
                    Text(target, color = Color(FactoryStyle.MUTED), fontSize = 14.sp)
                    if (loading) {
                        Box(Modifier.fillMaxWidth().height(360.dp)) {
                            SkeletonScreen(ContentSkeleton.Kind.HISTORY)
                        }
                    }
                    val blocks = markdown
                    if (blocks != null) {
                        Box(Modifier.padding(top = 12.dp)) { TranscriptRichText(blocks, links) }
                    } else
                        text?.let {
                            Text(
                                it,
                                Modifier.padding(top = 12.dp),
                                color = Color(FactoryStyle.TEXT),
                                style =
                                    TextStyle(
                                        fontFamily = FontFamily.Monospace,
                                        fontSize = 14.sp,
                                        platformStyle =
                                            PlatformTextStyle(includeFontPadding = false),
                                    ),
                            )
                        }
                    if (actions)
                        Row {
                            if (save != null)
                                TextButton(onClick = save) {
                                    Text(stringResource(R.string.preview_save))
                                }
                            if (share != null)
                                TextButton(onClick = share) {
                                    Text(stringResource(R.string.preview_share))
                                }
                        }
                }
            }
        }
    }
}
