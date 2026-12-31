package dev.yoloforge.mobile

import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import java.util.Collections

/** Overview consumes already rendered snapshots, never a new composition or remote status read. */
internal object TranscriptPreviewCollector {
    fun lines(view: View): List<OpenCodeTranscript.PreviewLine> {
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        collect(view, result)
        return Collections.unmodifiableList(result.toList())
    }

    private fun collect(view: View, result: ArrayDeque<OpenCodeTranscript.PreviewLine>) {
        if (view.visibility != View.VISIBLE) return
        val projected =
            when (view) {
                is TranscriptPanelView -> view.previewLines()
                is TranscriptActionView -> view.previewLines()
                is TranscriptPromptView -> view.previewLines()
                is TranscriptHandoffView -> view.previewLines()
                is TranscriptDisclosureView -> view.previewLines()
                is TranscriptFooterView -> view.previewLines()
                is TranscriptNoticeView -> view.previewLines()
                is ToolCardView -> view.previewLines()
                is TranscriptRichTextView -> view.previewLines()
                else -> null
            }
        if (projected != null) {
            for (index in projected.indices.reversed()) {
                if (result.size >= 3) break
                result.addFirst(projected[index])
            }
            return
        }
        if (view is ViewGroup) {
            for (index in view.childCount - 1 downTo 0) {
                if (result.size >= 3) break
                collect(view.getChildAt(index), result)
            }
        } else if (view is TextView) {
            val text = view.text
            var end = text.length
            while (end > 0 && result.size < 3) {
                var start = end
                while (start > 0 && text[start - 1] != '\n' && text[start - 1] != '\r') start--
                val line = text.subSequence(start, end)
                if (!TextPolicy.blank(line.toString())) {
                    result.addFirst(
                        OpenCodeTranscript.PreviewLine(
                            line,
                            view.currentTextColor,
                            start == 0 && OpenCodeRowActivity.active(view),
                        )
                    )
                }
                end = start - 1
            }
        }
    }
}
