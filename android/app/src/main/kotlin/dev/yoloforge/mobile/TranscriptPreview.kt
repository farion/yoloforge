package dev.yoloforge.mobile

import android.graphics.Typeface
import android.text.SpannableString
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.AbsoluteSizeSpan
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan

/** Bridges the same rich-text projection into the still native overview, without losing spans. */
internal object TranscriptPreview {
    fun lines(
        blocks: List<RichTranscriptBlock>,
        limit: Int = 3,
    ): List<OpenCodeTranscript.PreviewLine> {
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        for (block in blocks.asReversed()) {
            if (result.size >= limit) break
            when (block) {
                is RichTranscriptBlock.Prose ->
                    result.prependPreview(prose(block.runs), FactoryStyle.TEXT, limit = limit)
                is RichTranscriptBlock.Code ->
                    for (line in block.lines.asReversed()) {
                        if (result.size >= limit) break
                        val styled = SpannableString(line.text)
                        for (token in line.tokens) styled.setSpan(
                            ForegroundColorSpan(codeColor(token.tone, block.base)),
                            token.start,
                            token.end,
                            Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                        )
                        result.prependPreview(
                            styled,
                            codeColor(line.tone, block.base),
                            limit = limit,
                        )
                    }
                is RichTranscriptBlock.TableRow ->
                    for ((label, value) in block.cells.asReversed()) {
                        if (result.size >= limit) break
                        val styled =
                            SpannableStringBuilder(prose(label.map { it.copy(strong = true) }))
                                .append(": ")
                                .append(prose(value))
                        result.prependPreview(styled, FactoryStyle.TEXT, limit = limit)
                    }
            }
        }
        return result.toList()
    }

    private fun prose(runs: List<TranscriptDocument.Inline>): CharSequence {
        val result = SpannableStringBuilder()
        for (run in runs) {
            val start = result.length
            result.append(run.text)
            if (result.length == start) continue
            result.setSpan(
                ForegroundColorSpan(TranscriptTypography.color(run)),
                start,
                result.length,
                Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
            )
            if (run.headingLevel > 0)
                result.setSpan(
                    AbsoluteSizeSpan(TranscriptTypography.size(run).toInt(), true),
                    start,
                    result.length,
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                )
            if (TranscriptTypography.strong(run))
                result.setSpan(
                    StyleSpan(Typeface.BOLD),
                    start,
                    result.length,
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                )
            if (run.style == TranscriptDocument.Style.ITALIC)
                result.setSpan(
                    StyleSpan(Typeface.ITALIC),
                    start,
                    result.length,
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                )
            if (run.style == TranscriptDocument.Style.CODE)
                result.setSpan(
                    TypefaceSpan("monospace"),
                    start,
                    result.length,
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                )
            if (run.style == TranscriptDocument.Style.CODE)
                result.setSpan(
                    BackgroundColorSpan(TranscriptTypography.CODE_BACKGROUND),
                    start,
                    result.length,
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                )
        }
        return result
    }
}

internal fun ArrayDeque<OpenCodeTranscript.PreviewLine>.prependPreview(
    text: CharSequence,
    color: Int,
    active: Boolean = false,
    limit: Int = 3,
) {
    prependTranscriptLines(text, limit) { line, first ->
        OpenCodeTranscript.PreviewLine(line, color, first && active)
    }
}
