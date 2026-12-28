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
import java.util.concurrent.Callable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import java.util.function.BooleanSupplier
import org.json.JSONException
import org.json.JSONObject

internal data class FilePreviewResult(val text: String?, val label: Int) {
    companion object {
        fun project(reply: JSONObject): FilePreviewResult = when (reply.getString("status")) {
            "text" -> reply.getString("content").let {
                if (it.isEmpty()) FilePreviewResult(null, R.string.open_code_file_empty) else FilePreviewResult(it, 0)
            }
            "runner_unavailable" -> FilePreviewResult(null, R.string.open_code_file_runner_unavailable)
            "workspace_unavailable" -> FilePreviewResult(null, R.string.open_code_file_workspace_unavailable)
            "file_unavailable" -> FilePreviewResult(null, R.string.open_code_file_unavailable)
            "file", "image", "too_large", "not_text" -> FilePreviewResult(null, 0)
            else -> throw JSONException("Unknown file preview status")
        }
    }
}

internal class FilePreviewDialog(
    context: Context,
    private val target: String,
    private val active: BooleanSupplier,
    private val failure: Runnable,
    private val save: (() -> Unit)? = null,
    private val share: (() -> Unit)? = null,
    private val image: ((JSONObject) -> Unit)? = null,
    private val model: (() -> Unit)? = null,
) : OutputDialogWindow(context, context.getString(R.string.open_code_file_preview),
    context.getString(android.R.string.cancel), null) {
    private val reads = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val body = FilePreviewBody(context, target, save, share)
    private var requested = false

    init { replaceContent(body, false, false) }

    fun load(read: Callable<JSONObject>) {
        if (requested || !isShowing || !active.asBoolean) return
        requested = true
        reads.launch {
            val reply = try { runInterruptible(Dispatchers.IO) { read.call() } }
            catch (cancelled: CancellationException) { throw cancelled }
            catch (_: Exception) { failed(); return@launch }
            val result = try { FilePreviewResult.project(reply) } catch (_: Exception) { failed(); return@launch }
            if (isShowing && active.asBoolean) {
                if (GlbPreviewPolicy.select(target, reply.optString("status")) && model != null) {
                    dismiss()
                    model.invoke()
                } else if (reply.optString("status") == "image" && image != null) {
                    dismiss()
                    image.invoke(reply)
                } else {
                    body.show(result.text ?: result.label.takeIf { it != 0 }?.let(context::getString),
                        reply.optString("status") in listOf("text", "file", "too_large", "not_text"))
                    if (result.text == null && result.label == 0) {
                        scroll.layoutParams = (scroll.layoutParams as android.widget.LinearLayout.LayoutParams).apply {
                            height = android.view.ViewGroup.LayoutParams.WRAP_CONTENT
                            weight = 0f
                        }
                        window?.setLayout(
                            minOf(context.resources.displayMetrics.widthPixels - FactoryStyle.dp(context, 32),
                                FactoryStyle.dp(context, 480)), android.view.ViewGroup.LayoutParams.WRAP_CONTENT)
                    }
                }
            }
        }
    }

    fun failed() {
        if (!isShowing || !active.asBoolean) return
        body.show(null)
        failure.run()
    }

    override fun dismiss() {
        reads.cancel()
        super.dismiss()
    }
}

private class FilePreviewBody @JvmOverloads constructor(
    context: Context, private val target: String = "",
    private val save: (() -> Unit)? = null, private val share: (() -> Unit)? = null,
) : AbstractComposeView(context) {
    private var text by mutableStateOf<String?>(null)
    private var loading by mutableStateOf(true)
    private var actions by mutableStateOf(false)

    init { setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool) }
    fun show(text: String?, actions: Boolean = false) { this.text = text; loading = false; this.actions = actions }

    @Composable
    override fun Content() {
        YoloTheme {
            SelectionContainer {
                Column {
                    Text(target, color = Color(FactoryStyle.MUTED), fontSize = 14.sp)
                    if (loading) {
                        Box(Modifier.fillMaxWidth().height(360.dp)) { SkeletonScreen(ContentSkeleton.Kind.HISTORY) }
                    }
                    text?.let {
                        Text(it, Modifier.padding(top = 12.dp), color = Color(FactoryStyle.TEXT),
                            style = TextStyle(fontFamily = FontFamily.Monospace, fontSize = 14.sp,
                                platformStyle = PlatformTextStyle(includeFontPadding = false)))
                    }
                    if (actions) Row {
                        if (save != null) TextButton(onClick = save) { Text(stringResource(R.string.preview_save)) }
                        if (share != null) TextButton(onClick = share) { Text(stringResource(R.string.preview_share)) }
                    }
                }
            }
        }
    }
}
