package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Typeface
import android.text.SpannableString
import android.text.Spanned
import android.text.style.StyleSpan
import androidx.compose.foundation.background
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Factory-origin receipt; it is not a request for user approval. */
internal class TranscriptHandoffView(
    context: Context,
    private val receipt: String,
    private val note: String,
) : AbstractComposeView(context) {
    constructor(context: Context) : this(context, "", "")

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun textBlocks(): List<String> =
        listOf(receipt) + if (note.isEmpty()) emptyList() else listOf(note)

    @Composable
    override fun Content() {
        YoloTheme { TranscriptHandoffScreen(receipt, note) }
    }

    fun previewLines(): List<OpenCodeTranscript.PreviewLine> {
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        val blocks = textBlocks()
        for (index in blocks.indices.reversed()) {
            val text = blocks[index]
            var end = text.length
            while (end > 0 && result.size < 3) {
                var start = end
                while (start > 0 && text[start - 1] != '\n' && text[start - 1] != '\r') start--
                val line = SpannableString(text.substring(start, end))
                if (!TextPolicy.blank(line.toString())) {
                    if (index == 0)
                        line.setSpan(
                            StyleSpan(Typeface.BOLD),
                            0,
                            line.length,
                            Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                        )
                    result.addFirst(
                        OpenCodeTranscript.PreviewLine(
                            line,
                            if (index == 0) FactoryStyle.PETROL else FactoryStyle.MUTED,
                            false,
                        )
                    )
                }
                end = start - 1
            }
        }
        return result.toList()
    }
}

@Composable
internal fun TranscriptHandoffScreen(receipt: String, note: String) {
    val style =
        TextStyle(
            fontFamily = FontFamily.Monospace,
            fontSize = 14.sp,
            platformStyle = PlatformTextStyle(includeFontPadding = false),
        )
    SelectionContainer {
        TranscriptBox(
            "factory-handoff",
            Modifier.background(Color(FactoryStyle.FACTORY_BACKGROUND)).drawBehind {
                val width = 6.dp.toPx()
                drawRect(
                    Color(FactoryStyle.PETROL),
                    Offset(size.width - width, 0f),
                    Size(width, size.height),
                )
            },
            14.dp,
        ) {
            Text(
                receipt,
                color = Color(FactoryStyle.PETROL),
                style = style.copy(fontWeight = FontWeight.Bold),
            )
            if (note.isNotEmpty()) Text(note, color = Color(FactoryStyle.MUTED), style = style)
        }
    }
}
