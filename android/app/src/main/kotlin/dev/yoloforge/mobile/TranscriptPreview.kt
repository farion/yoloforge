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
    fun lines(blocks: List<RichTranscriptBlock>): List<OpenCodeTranscript.PreviewLine> {
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        for (block in blocks.asReversed()) {
            if (result.size >= 3) break
            when (block) {
                is RichTranscriptBlock.Prose ->
                    prepend(result, prose(block.runs), FactoryStyle.TEXT)
                is RichTranscriptBlock.Code ->
                    for (line in block.lines.asReversed()) {
                        if (result.size >= 3) break
                        val styled = SpannableString(line.text)
                        for (token in line.tokens) styled.setSpan(
                            ForegroundColorSpan(codeColor(token.tone, block.base)),
                            token.start,
                            token.end,
                            Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                        )
                        prepend(result, styled, codeColor(line.tone, block.base))
                    }
                is RichTranscriptBlock.TableRow ->
                    for ((label, value) in block.cells.asReversed()) {
                        if (result.size >= 3) break
                        val styled =
                            SpannableStringBuilder(prose(label.map { it.copy(strong = true) }))
                                .append(": ")
                                .append(prose(value))
                        prepend(result, styled, FactoryStyle.TEXT)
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

    private fun prepend(
        result: ArrayDeque<OpenCodeTranscript.PreviewLine>,
        text: CharSequence,
        color: Int,
    ) {
        var end = text.length
        while (end > 0 && result.size < 3) {
            var start = end
            while (start > 0 && text[start - 1] != '\n' && text[start - 1] != '\r') start--
            val line = text.subSequence(start, end)
            if (!TextPolicy.blank(line.toString()))
                result.addFirst(OpenCodeTranscript.PreviewLine(line, color, false))
            end = start - 1
        }
    }
}
