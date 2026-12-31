package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout
import org.json.JSONObject

/** Dismissal owns only this view, never a native process. */
internal class NativeShellDialog(context: Context, initial: JSONObject) :
    OutputDialogWindow(context, "Shell", "Shell schließen", null) {
    val shellId = initial.optString("id")
    private var rendered = ""
    private var shellRevision = 0L
    private var current = initial
    private var failure: String? = null

    init {
        refresh(initial)
    }

    fun refresh(shell: JSONObject) {
        if (shell.optString("id") != shellId || shell.optLong("revision") < shellRevision) return
        current = shell
        failure = null
        render()
    }

    fun failed(message: String) {
        failure = message
        render()
    }

    private fun render() {
        val shell = current
        val version = shell.toString() + failure.orEmpty()
        if (rendered == version) return
        shellRevision = shell.optLong("revision")
        rendered = version
        val content = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        content.addView(
            TranscriptPanelView.plain(context, shell.optString("command"), FactoryStyle.TEXT, true)
        )
        content.addView(
            TranscriptPanelView.plain(
                context,
                "Status: ${shell.optString("status")}",
                FactoryStyle.MUTED,
                true,
            )
        )
        failure?.let {
            content.addView(TranscriptPanelView.plain(context, it, FactoryStyle.RED, true))
        }
        content.addView(
            TranscriptPanelView.plain(context, shell.optString("output"), FactoryStyle.TEXT, true)
        )
        replaceContent(content, atEnd())
    }
}
