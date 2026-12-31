package dev.yoloforge.mobile

import android.content.Context
import android.widget.LinearLayout

/** Dismissal owns only this view, never a native process. */
internal class NativeShellDialog(context: Context, initial: NativeShell) :
    OutputDialogWindow(context, "Shell", "Shell schließen", null) {
    val shellId = initial.id
    private var rendered: Pair<NativeShell, String?>? = null
    private var current = initial
    private var failure: String? = null

    init {
        refresh(initial)
    }

    fun refresh(shell: NativeShell) {
        if (!current.acceptsUpdate(shell)) return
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
        val version = shell to failure
        if (rendered == version) return
        rendered = version
        val content = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
        content.addView(TranscriptPanelView.plain(context, shell.command, FactoryStyle.TEXT, true))
        content.addView(
            TranscriptPanelView.plain(context, "Status: ${shell.status}", FactoryStyle.MUTED, true)
        )
        failure?.let {
            content.addView(TranscriptPanelView.plain(context, it, FactoryStyle.RED, true))
        }
        content.addView(TranscriptPanelView.plain(context, shell.output, FactoryStyle.TEXT, true))
        replaceContent(content, atEnd())
    }
}
