package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Typeface
import android.text.SpannableString
import android.text.Spanned
import android.text.style.StyleSpan
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.function.BiConsumer

/** Fully composed tool content, including question/answer panels and full-output actions. */
internal class ToolCardView(context: Context) : AbstractComposeView(context) {
    private var activity: OpenCodeTranscript.Activity? = null
    private var state = ToolCardState(emptyList(), false)
    private var open: (() -> Unit)? = null
    private var background = FactoryStyle.CELL

    init {
        setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool)
    }

    @Composable
    override fun Content() {
        YoloTheme { ToolCardScreen(state, activity?.running() == true, background, open) }
    }

    private val preview by lazy(LazyThreadSafetyMode.NONE) {
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        for (line in state.lines.asReversed()) {
            if (result.size >= 3) break
            if (line.code != null) {
                for (entry in TranscriptPreview.lines(listOf(RichTranscriptBlock.Code(line.code, line.color, false))).asReversed()) {
                    if (result.size >= 3) break
                    result.addFirst(entry)
                }
            } else {
                val styled = SpannableString(line.text)
                if (line.bold) styled.setSpan(StyleSpan(Typeface.BOLD), 0, styled.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                var end = styled.length
                while (end > 0 && result.size < 3) {
                    var start = end
                    while (start > 0 && styled[start - 1] != '\n' && styled[start - 1] != '\r') start--
                    val text = styled.subSequence(start, end)
                    if (!TextPolicy.blank(text.toString())) result.addFirst(OpenCodeTranscript.PreviewLine(text, line.color, start == 0 && line.active))
                    end = start - 1
                }
            }
        }
        result.toList()
    }

    fun previewLines(): List<OpenCodeTranscript.PreviewLine> = preview.map {
        OpenCodeTranscript.PreviewLine(it.text(), it.color(), it.active() && activity?.running() == true)
    }

    fun textBlocks(): List<String> = state.lines.flatMap { line -> line.code?.map { it.text } ?: listOf(line.text) }

    companion object {
        @JvmStatic
        fun create(
            context: Context,
            activity: OpenCodeTranscript.Activity,
            background: Int,
            dialog: BiConsumer<OpenCodeTranscript.ToolKey, OpenCodeTranscript.Activity>?,
        ): ToolCardView = ToolCardView(context).apply {
            this.activity = activity
            this.background = background
            val key = activity.toolKey()
            state = ToolCardProjection.from(activity, dialog != null && key != null) { context.getString(it) }
            if (state.cut && dialog != null && key != null) open = { dialog.accept(key, activity) }
        }
    }
}

@Composable
internal fun ToolCardScreen(state: ToolCardState, active: Boolean, background: Int, open: (() -> Unit)?) {
    Column(Modifier.fillMaxWidth()) {
        SelectionContainer {
            Column(Modifier.fillMaxWidth().background(Color(background)).padding(horizontal = 14.dp)) {
                ToolText(ToolCardLine(" "))
                for (line in state.lines) {
                    if (line.code != null) {
                        val modifier = Modifier.fillMaxWidth().let {
                            if (line.fileRead) it.background(Color(FactoryStyle.BLUE)).padding(start = 3.dp)
                            else it
                        }
                        Column(modifier.background(Color(background))) {
                            TranscriptCodeBlock(RichTranscriptBlock.Code(line.code, line.color, false))
                        }
                    } else {
                        Row(Modifier.fillMaxWidth().padding(start = line.indent.dp)) {
                            if (line.active && active) ToolActivityMark()
                            ToolText(line)
                        }
                    }
                }
                ToolText(ToolCardLine(" "))
            }
        }
        if (state.cut && open != null) {
            TextButton(onClick = open, modifier = Modifier.padding(horizontal = 14.dp)) {
                Text(stringResource(R.string.open_code_full_tool))
            }
        }
    }
}

@Composable
private fun ToolText(line: ToolCardLine) {
    Text(
        line.text, color = Color(line.color),
        style = TextStyle(
            fontFamily = FontFamily.Monospace, fontSize = 14.sp,
            fontWeight = if (line.bold) FontWeight.Bold else FontWeight.Normal,
            platformStyle = PlatformTextStyle(includeFontPadding = false),
        ),
    )
}

/** A separate one-cell activity prefix, never part of selected/copied tool text. */
@Composable
private fun ToolActivityMark() {
    Canvas(Modifier.size(12.dp, 17.dp).semantics { contentDescription = "arbeitet" }) {
        val colors = listOf(0xff7597f4, 0xff5672c1, 0xff3e5391, 0xff2c3c6a, 0xff202c4d, 0xff1b243d)
        val positions = listOf(0 to 0, 1 to 0, 1 to 1, 1 to 2, 0 to 2, 0 to 1)
        val step = minOf(size.width / 2, size.height / 3)
        val side = step * 0.72f
        for ((index, point) in positions.withIndex()) {
            drawRect(Color(colors[index]), Offset(point.first * step, (point.second + 0.25f) * step), Size(side, side))
        }
    }
}
