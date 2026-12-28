package dev.yoloforge.mobile

import android.content.DialogInterface
import android.graphics.Typeface
import android.util.Log
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.MainActivity.Work
import dev.yoloforge.mobile.ModelLabels.label
import dev.yoloforge.mobile.OpenCodeTranscript
import dev.yoloforge.mobile.OpenCodeTranscript.ToolKey
import dev.yoloforge.mobile.ProjectAutomation.TimelineEntry
import dev.yoloforge.mobile.ProjectUsage.read
import dev.yoloforge.mobile.PromptDelivery.target
import java.util.concurrent.Callable
import java.util.function.BiConsumer
import java.util.function.BooleanSupplier
import java.util.function.Consumer
import org.json.JSONObject
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.launch

internal fun MainActivity.toolLinks(source: String): BiConsumer<ToolKey, OpenCodeTranscript.Activity> {
    return BiConsumer { key, activity ->
        if (toolOutput != null) toolOutput!!.dismiss()
        val opened = ToolOutputDialog(this, source, key, activity)
        toolOutput = opened
        opened.setOnDismissListener(DialogInterface.OnDismissListener { d ->
            if (toolOutput == opened) toolOutput = null
        })
        opened.show()
    }
}

internal fun MainActivity.fileLinks(source: String?): Consumer<String> {
    return Consumer { target ->
        val started = generation
        val name = target.substringBefore('#').substringBefore('?').substringAfterLast('/').substringAfterLast('\\')
        val mime = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(
            name.substringAfterLast('.', "").lowercase(java.util.Locale.ROOT)) ?: "application/octet-stream"
        val export: (Boolean) -> Unit = { share ->
            try {
                val client = api()
                exportPreview(name, mime, share) { output ->
                    downloadWorkspaceFile(client, source, target, output)
                }
            } catch (_: Exception) { toast(getString(R.string.open_code_file_failed)) }
        }
        val dialog = FilePreviewDialog(
            this, target, BooleanSupplier { !isFinishing() && !isDestroyed() && generation == started },
            Runnable { toast(getString(R.string.open_code_file_failed)) },
            { export(false) }, { export(true) }, { reply ->
                val descriptor = JSONObject().put("name", name).put("mime", reply.getString("mime"))
                    .put("data", reply.getString("data"))
                val opened = ImagePreviewDialog(this, name, null, { export(false) }, { export(true) })
                archiveImageDialog?.dismiss()
                archiveImageDialog = opened
                var loading: kotlinx.coroutines.Job? = null
                opened.setOnDismissListener {
                    if (archiveImageDialog === opened) archiveImageDialog = null
                    loading?.cancel()
                }
                opened.show()
                loading = lifecycleScope.launch {
                    try {
                        ImagePreviewRepository {
                            PreviewBitmapSource.Inline(android.util.Base64.decode(
                                descriptor.getString("data"), android.util.Base64.DEFAULT))
                        }.load { bitmap ->
                            if (!opened.isShowing || generation != started) false else { opened.showBitmap(bitmap); true }
                        }
                    } catch (cancelled: kotlinx.coroutines.CancellationException) { throw cancelled }
                    catch (_: Exception) { opened.dismiss(); toast(getString(R.string.open_code_file_failed)) }
                }
            }, model = {
                val opened = GlbPreviewDialog(this, name,
                    BooleanSupplier { !isFinishing && !isDestroyed && generation == started },
                    { export(false) }, { export(true) })
                opened.show()
                opened.load(Callable {
                    val output = java.io.ByteArrayOutputStream()
                    downloadWorkspaceFile(api(), source, target, output, GlbPreviewPolicy.MAX_BYTES)
                    output.toByteArray()
                })
            })
        dialog.show()
        val client: Api
        try {
            client = api()
        } catch (unavailable: Exception) {
            dialog.failed()
            return@Consumer
        }
        dialog.load(
            Callable {
                client.request(
                    "POST",
                    "/v1/commands/" + source + "/file-preview",
                    JSONObject().put("target", target)
                )
            })
    }
}

internal fun MainActivity.openNativeScript(entry: TimelineEntry) {
    if (nativeScriptOutput != null) nativeScriptOutput!!.dismiss()
    val opened = NativeScriptOutputDialog(this, entry)
    nativeScriptOutput = opened
    opened.setOnDismissListener(DialogInterface.OnDismissListener { d ->
        if (nativeScriptOutput == opened) nativeScriptOutput = null
    })
    opened.show()
}

internal fun MainActivity.openValidation(run: JSONObject) {
    loadValidationLog(run.optString("project"), run.optString("id"))
}

internal fun MainActivity.showValidation(run: JSONObject) {
    if (validationOutput != null) validationOutput!!.dismiss()
    val opened = ValidationOutputDialog(
        this, run, BooleanSupplier { online },
        ValidationOutputDialog.Reader { project, id -> api().array("/v1/projects/" + project + "/validations?run=" + id) })
    validationOutput = opened
    opened.setOnDismissListener(DialogInterface.OnDismissListener { d ->
        if (validationOutput == opened) validationOutput = null
    })
    opened.show()
}

internal fun MainActivity.intentLogRow(
    target: LinearLayout,
    row: JSONObject,
    expanded: MutableSet<String>
) {
    val message = row.optString("message")
    val key = "intent-log/" + row.optLong("sequence")
    val title = message
    val details = ProjectAutomation.intentLog(row, message)
    if (details!!.trim { it <= ' ' }
            .isEmpty() || details!!.trim { it <= ' ' } == message.trim { it <= ' ' }) {
        target.addView(IntentHistoryActivityView(this, title).apply { tag = key })
        return
    }
    automationBlock(target, key, title, details!!, FactoryStyle.MUTED, expanded, false, null, true)
}

internal fun MainActivity.automationBlock(
    target: LinearLayout,
    key: String,
    title: String,
    details: String,
    statusColor: Int,
    expanded: MutableSet<String>,
    statusBadge: Boolean = true,
    fetchFull: Runnable? = null,
    deterministic: Boolean = false
): View {
    val content = AutomationPreview.from(title, details, statusBadge)
    val full: (() -> Unit)? = if (content.cut || fetchFull != null)
        { { if (fetchFull != null) fetchFull.run() else showAutomationLog(title, details) } } else null
    return collectionContent(target, listOf(title, content.preview)) {
        AutomationBlockScreen(key, title, content, statusColor, expanded, getString(R.string.factory_full_log), full, deterministic)
    }.apply { tag = key }
}

internal fun MainActivity.loadValidationLog(project: String?, run: String) {
    if (!online) {
        toast(getString(R.string.validation_log_offline))
        return
    }
    val started = generation
    try {
        val client = api()
        background(MainActivity.Work background@{
            try {
                for (result in records(client.array("/v1/projects/" + project + "/validations?run=" + run))) {
                    if (run != result.optString("id")) continue
                    ui(Runnable ui@{ if (generation == started) showValidation(result) })
                    return@background
                }
                ui(Runnable ui@{ if (generation == started) toast(getString(R.string.validation_log_read_failed)) })
            } catch (failure: Exception) {
                Log.w("YoloForge", "Validation log read failed", failure)
                ui(Runnable ui@{ if (generation == started) toast(getString(R.string.validation_log_read_failed)) })
            }
        })
    } catch (failure: Exception) {
        toast(getString(R.string.validation_log_read_failed))
    }
}

internal fun MainActivity.loadGitLog(project: String?, sequence: Long, title: String) {
    if (!online) {
        toast(getString(R.string.validation_log_offline))
        return
    }
    val started = generation
    try {
        val client = api()
        background(MainActivity.Work {
            try {
                val result = client.request(
                    "GET",
                    "/v1/projects/" + project + "/merger/git/" + sequence,
                    null
                )
                val details = ProjectAutomation.gitLog(
                    result,
                    getString(R.string.git_output_not_recorded),
                    getString(R.string.git_output_empty),
                    getString(R.string.git_output_truncated)
                )
                ui(Runnable ui@{ if (generation == started) showAutomationLog(title, details) })
            } catch (failure: Exception) {
                Log.w("YoloForge", "Git log read failed", failure)
                ui(Runnable ui@{ if (generation == started) toast(getString(R.string.git_log_read_failed)) })
            }
        })
    } catch (failure: Exception) {
        toast(getString(R.string.git_log_read_failed))
    }
}

internal fun MainActivity.showAutomationLog(title: String, details: String) {
    AutomationLogDialog(this, title, details).show()
}

internal fun MainActivity.newChatHeader(header: LinearLayout) {
    val project = projectId
    navigationIcon(header, R.drawable.ic_robot, "Neuer Chat",
        if (online) null else "Keine Verbindung zur Factory.") { createDirect(project) }
}
