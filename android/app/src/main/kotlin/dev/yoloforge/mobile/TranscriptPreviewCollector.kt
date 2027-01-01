package dev.yoloforge.mobile

import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import java.util.Collections

/** Overview consumes already rendered snapshots, never a new composition or remote status read. */
internal object TranscriptPreviewCollector {
    fun lines(view: View, limit: Int = 3): List<OpenCodeTranscript.PreviewLine> {
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        collect(view, result, limit)
        return Collections.unmodifiableList(result.toList())
    }

    private fun collect(
        view: View,
        result: ArrayDeque<OpenCodeTranscript.PreviewLine>,
        limit: Int,
    ) {
        if (view.visibility != View.VISIBLE) return
        val projected =
            when (view) {
                is TranscriptPanelView -> view.previewLines(limit)
                is TranscriptActionView -> view.previewLines()
                is TranscriptPromptView -> view.previewLines(limit)
                is TranscriptHandoffView -> view.previewLines(limit)
                is TranscriptDisclosureView -> view.previewLines(limit)
                is TranscriptFooterView -> view.previewLines(limit)
                is TranscriptNoticeView -> view.previewLines(limit)
                is ToolCardView -> view.previewLines(limit)
                is TranscriptRichTextView -> view.previewLines(limit)
                else -> null
            }
        if (projected != null) {
            for (index in projected.indices.reversed()) {
                if (result.size >= limit) break
                result.addFirst(projected[index])
            }
            return
        }
        if (view is ViewGroup) {
            for (index in view.childCount - 1 downTo 0) {
                if (result.size >= limit) break
                collect(view.getChildAt(index), result, limit)
            }
        } else if (view is TextView) {
            result.prependTranscriptLines(view.text, limit) { line, first ->
                OpenCodeTranscript.PreviewLine(
                    line,
                    view.currentTextColor,
                    first && OpenCodeRowActivity.active(view),
                )
            }
        }
    }
}
