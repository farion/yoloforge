package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.function.Consumer

/** Immutable composed text/rich block. Plain fallbacks always retain the original complete text. */
internal class TranscriptPanelView(
    context: Context,
    private val parts: List<TranscriptPanelPart>,
    private val fileDialog: Consumer<String>?,
) : AbstractComposeView(context) {
    constructor(context: Context) : this(context, emptyList(), null)

    init { setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool) }

    fun textBlocks(): List<String> = parts.flatMap {
        when (it) {
            is TranscriptPanelPart.Text -> listOf(it.text)
            is TranscriptPanelPart.Rich -> TranscriptRichTextProjection.textBlocks(it.blocks)
        }
    }

    fun previewLines(): List<OpenCodeTranscript.PreviewLine> {
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        for (part in parts.asReversed()) {
            if (result.size >= 3) break
            when (part) {
                is TranscriptPanelPart.Rich -> for (line in TranscriptPreview.lines(part.blocks).asReversed()) {
                    if (result.size >= 3) break
                    result.addFirst(line)
                }
                is TranscriptPanelPart.Text -> {
                    var end = part.text.length
                    while (end > 0 && result.size < 3) {
                        var start = end
                        while (start > 0 && part.text[start - 1] != '\n' && part.text[start - 1] != '\r') start--
                        val line = part.text.substring(start, end)
                        if (!TextPolicy.blank(line)) {
                            result.addFirst(OpenCodeTranscript.PreviewLine(line, if (part.badge) android.graphics.Color.WHITE else part.color, false))
                        }
                        end = start - 1
                    }
                }
            }
        }
        return result.toList()
    }

    @Composable
    override fun Content() { YoloTheme { TranscriptPanelScreen(parts, fileDialog?.let { callback -> { callback.accept(it) } }) } }

    companion object {
        @JvmStatic
        fun plain(context: Context, text: String, color: Int, selectable: Boolean): TranscriptPanelView =
            TranscriptPanelView(context, listOf(TranscriptPanelPart.Text(text, color, selectable)), null)

        @JvmStatic
        fun compaction(context: Context, state: TranscriptCompaction, fileDialog: Consumer<String>?): TranscriptPanelView {
            state.raw?.let { return plain(context, it, FactoryStyle.MUTED, true) }
            val parts = buildList {
                add(TranscriptPanelPart.Text(context.getString(state.title) + " · " + context.getString(state.reason), state.color))
                state.summary?.let { add(TranscriptPanelPart.Rich(TranscriptRichTextProjection.markdown(it))) }
                state.detail?.let { add(TranscriptPanelPart.Text(it, FactoryStyle.TEXT)) }
            }
            return TranscriptPanelView(context, parts, fileDialog)
        }

        @JvmStatic
        fun question(context: Context, body: String, answered: Boolean, fileDialog: Consumer<String>?): TranscriptPanelView {
            val parts = buildList {
                if (answered) add(TranscriptPanelPart.Text("Beantwortet", FactoryStyle.MUTED, false, true))
                add(TranscriptPanelPart.Rich(TranscriptRichTextProjection.markdown(body)))
            }
            return TranscriptPanelView(context, parts, fileDialog)
        }

        @JvmStatic
        fun review(context: Context, title: Int, color: Int, reason: String?, problem: String?, evidence: String?, followup: String?): TranscriptPanelView {
            val parts = buildList {
                add(TranscriptPanelPart.Text(context.getString(title), color))
                for (text in listOf(reason, problem)) if (text != null && !TextPolicy.blank(text)) {
                    add(TranscriptPanelPart.Text(text, FactoryStyle.TEXT))
                }
                if (evidence != null && !TextPolicy.blank(evidence)) {
                    add(TranscriptPanelPart.Text(context.getString(R.string.open_code_review_evidence, evidence), FactoryStyle.TEXT))
                }
                if (followup != null && !TextPolicy.blank(followup)) {
                    add(TranscriptPanelPart.Text(context.getString(R.string.open_code_review_followup, followup), FactoryStyle.TEXT))
                }
            }
            return TranscriptPanelView(context, parts, null)
        }
    }
}

@Composable
internal fun TranscriptPanelScreen(parts: List<TranscriptPanelPart>, fileDialog: ((String) -> Unit)?) {
    Column(Modifier.fillMaxWidth()) {
        for (part in parts) when (part) {
            is TranscriptPanelPart.Rich -> TranscriptRichText(part.blocks, fileDialog)
            is TranscriptPanelPart.Text -> {
                if (part.badge) {
                    Text(
                        part.text, Modifier.align(Alignment.End).padding(bottom = 4.dp)
                            .background(Color(FactoryStyle.pillFill(part.color)), RoundedCornerShape(6.dp))
                            .padding(horizontal = 9.dp, vertical = 4.dp),
                        color = Color.White, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                } else if (part.selectable) SelectionContainer { PanelText(part) }
                else PanelText(part)
            }
        }
    }
}

@Composable
private fun PanelText(part: TranscriptPanelPart.Text) {
    Text(part.text, color = Color(part.color), style = TextStyle(
        fontFamily = FontFamily.Monospace, fontSize = 14.sp,
        platformStyle = PlatformTextStyle(includeFontPadding = false),
    ))
}
