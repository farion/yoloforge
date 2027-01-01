package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout
import org.json.JSONObject

internal class ToolOutputDialog(
    context: Context,
    private val source: String,
    private val key: OpenCodeTranscript.ToolKey,
    activity: OpenCodeTranscript.Activity,
) :
    OutputDialogWindow(
        context,
        context.getString(R.string.open_code_tool_title),
        context.getString(R.string.open_code_close_tool),
        null,
    ) {
    private var rendered: OpenCodeTranscript.Activity? = null
    private var content: LinearLayout? = null
    private var renderedResult: JSONObject? = null

    init {
        update(activity)
    }

    fun refresh(rows: List<ConversationHistory.Message>) {
        for (row in rows) {
            if (
                source != row.source ||
                    key.message != row.value.optString("id", source + "/" + row.sequence)
            )
                continue
            if (rendered?.value === row.value && key.index < 0) return
            key.resolve(row.value)?.let { activity ->
                update(
                    if (TranscriptBackgroundShells.taskId(activity.value) != null)
                        TranscriptBackgroundShells.resolve(rows, source, key) ?: activity
                    else activity
                )
            }
            return
        }
    }

    private fun update(activity: OpenCodeTranscript.Activity) {
        val result = activity.background?.result?.value
        if (rendered?.value === activity.value && renderedResult === result) return
        renderedResult = result
        val initial = rendered == null
        val follow = !initial && atEnd()
        val anchor =
            if (!initial && !follow) content?.let { TranscriptAnchors.capture(it, scroll) }
            else null
        rendered = activity
        val next = ToolCardView.detail(context, activity)
        content = next
        replaceContent(next, follow, !initial && anchor == null && scroll.isAttachedToWindow)
        if (anchor != null)
            TranscriptAnchors.restore(next, scroll, anchor, { content === next }, {})
    }
}

internal class NativeScriptOutputDialog(context: Context, entry: ProjectAutomation.TimelineEntry) :
    OutputDialogWindow(context, "OpenCode-Skriptlog", "Skriptlog schließen", 1100, false) {
    private val key = entry.key
    private var rendered = ""

    init {
        update(entry.value)
    }

    fun refresh(entries: List<ProjectAutomation.TimelineEntry>) {
        for (entry in entries) if (entry.kind == "native_script" && key == entry.key) {
            update(entry.value)
            return
        }
    }

    private fun update(part: JSONObject) {
        val next = part.toString()
        if (rendered == next) return
        val follow = atEnd() && ProjectAutomation.toolRunning(part)
        rendered = next
        val content = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        val status =
            TranscriptPanelView.plain(
                context,
                ProjectAutomation.nativeScriptStatus(part),
                FactoryStyle.TEXT,
                true,
            )
        content.addView(
            status,
            LinearLayout.LayoutParams(-1, -2).apply { bottomMargin = FactoryStyle.dp(context, 6) },
        )
        OpenCodeTranscript(content)
            .renderActivity(content, toolActivity(part, "", 0), FactoryStyle.CELL)
        replaceContent(content, follow)
    }
}

internal class AutomationLogDialog(context: Context, title: String, details: String) :
    OutputDialogWindow(
        context,
        context.getString(R.string.factory_log_title),
        context.getString(R.string.factory_close_log),
        1100,
    ) {
    init {
        replaceContent(
            TranscriptPanelView(
                context,
                listOf(
                    TranscriptPanelPart.Text(title, FactoryStyle.PURPLE),
                    TranscriptPanelPart.Text(details, FactoryStyle.TEXT),
                ),
                null,
            ),
            false,
            false,
        )
    }
}
