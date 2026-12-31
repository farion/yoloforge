package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Typeface
import android.text.SpannableString
import android.text.Spanned
import android.text.style.StyleSpan
import android.widget.LinearLayout
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Fully composed tool content, including question/answer panels and full-output actions. */
internal class ToolCardView(context: Context) : AbstractComposeView(context) {
    private var activity: OpenCodeTranscript.Activity? = null
    private var state = ToolCardState(emptyList(), false)
    private var open: (() -> Unit)? = null
    private var background = FactoryStyle.CELL
    private var compact: CompactToolCall? = null
    private var section = false

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        YoloTheme {
            val call = compact
            if (call != null)
                CompactToolCallScreen(
                    activity?.let {
                        CompactToolCall.from(it, context.getString(R.string.open_code_tool_unnamed))
                    } ?: call,
                    activity?.running() == true,
                    open,
                    activity?.isBackground() == true,
                )
            else ToolCardScreen(state, activity?.running() == true, background, open, section)
        }
    }

    private val preview by
        lazy(LazyThreadSafetyMode.NONE) {
            val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
            for (line in state.lines.asReversed()) {
                if (result.size >= 3) break
                if (line.code != null) {
                    for (entry in
                        TranscriptPreview.lines(
                                listOf(RichTranscriptBlock.Code(line.code, line.color, false))
                            )
                            .asReversed()) {
                        if (result.size >= 3) break
                        result.addFirst(entry)
                    }
                } else {
                    val styled = SpannableString(line.text)
                    if (line.bold)
                        styled.setSpan(
                            StyleSpan(Typeface.BOLD),
                            0,
                            styled.length,
                            Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                        )
                    var end = styled.length
                    while (end > 0 && result.size < 3) {
                        var start = end
                        while (
                            start > 0 && styled[start - 1] != '\n' && styled[start - 1] != '\r'
                        ) start--
                        val text = styled.subSequence(start, end)
                        if (!TextPolicy.blank(text.toString()))
                            result.addFirst(
                                OpenCodeTranscript.PreviewLine(
                                    text,
                                    line.color,
                                    start == 0 && line.active,
                                )
                            )
                        end = start - 1
                    }
                }
            }
            result.toList()
        }

    fun previewLines(): List<OpenCodeTranscript.PreviewLine> =
        compact?.let {
            listOf(
                OpenCodeTranscript.PreviewLine(
                    it.text,
                    FactoryStyle.MUTED,
                    activity?.running() == true,
                )
            )
        }
            ?: preview.map {
                OpenCodeTranscript.PreviewLine(
                    it.text,
                    it.color,
                    it.active && activity?.running() == true,
                )
            }

    fun textBlocks(): List<String> =
        compact?.let { listOf(it.text) }
            ?: state.lines.flatMap { line -> line.code?.map { it.text } ?: listOf(line.text) }

    fun boxed(): Boolean = compact == null && !section

    companion object {
        fun detail(context: Context, activity: OpenCodeTranscript.Activity): LinearLayout {
            val full = ToolCardProjection.from(activity, false) { context.getString(it) }
            return LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                full.lines.forEachIndexed { index, line ->
                    addView(
                        ToolCardView(context).apply {
                            this.activity = activity
                            state = ToolCardState(listOf(line), false)
                            background = android.graphics.Color.TRANSPARENT
                            section = true
                            tag = line.key.ifEmpty { "input/$index" }
                        },
                        LinearLayout.LayoutParams(-1, -2),
                    )
                }
            }
        }

        fun create(
            context: Context,
            activity: OpenCodeTranscript.Activity,
            background: Int,
            dialog: ((OpenCodeTranscript.ToolKey, OpenCodeTranscript.Activity) -> Unit)?,
        ): ToolCardView =
            ToolCardView(context).apply {
                this.activity = activity
                this.background = background
                tag = "call/${activity.key}"
                val key = activity.toolKey
                if (
                    dialog != null &&
                        key != null &&
                        TranscriptToolHeading.name(activity.value) !in
                            listOf("question", "form", "permission")
                ) {
                    compact =
                        CompactToolCall.from(
                            activity,
                            context.getString(R.string.open_code_tool_unnamed),
                        )
                    open = { dialog(key, activity) }
                } else {
                    state =
                        ToolCardProjection.from(activity, dialog != null && key != null) {
                            context.getString(it)
                        }
                    if (state.cut && dialog != null && key != null) open = { dialog(key, activity) }
                }
            }
    }
}

@Composable
internal fun CompactToolCallScreen(
    call: CompactToolCall,
    active: Boolean,
    open: (() -> Unit)?,
    background: Boolean = false,
) {
    val interaction = remember { MutableInteractionSource() }
    val hovered by interaction.collectIsHoveredAsState()
    val focused by interaction.collectIsFocusedAsState()
    val color = Color(if (hovered || focused) FactoryStyle.TEXT else FactoryStyle.MUTED)
    // Measure with the same inherited typography as Text, including its letter spacing.
    val textStyle = LocalTextStyle.current.copy(fontFamily = FontFamily.Monospace, fontSize = 14.sp)
    val spaces = rememberTextMeasurer().measure("  ", textStyle)
    val indent = with(LocalDensity.current) { spaces.size.width.toDp() }
    Row(
        Modifier.fillMaxWidth()
            .clickable(enabled = open != null, interactionSource = interaction, indication = null) {
                open?.invoke()
            }
            .padding(start = 14.dp + indent, end = 14.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(0.dp, 17.dp).wrapContentWidth(Alignment.Start, unbounded = true)) {
            Box(Modifier.offset(x = (-24).dp).size(16.dp, 17.dp)) {
                if (active) TranscriptDisclosureActivity()
                else {
                    val (icon, color) =
                        when (call.status) {
                            "error",
                            "failed" -> R.drawable.ic_x to FactoryStyle.RED
                            "completed",
                            "success" -> R.drawable.ic_check_circle to FactoryStyle.GREEN
                            else -> R.drawable.ic_clock to FactoryStyle.AMBER
                        }
                    Icon(
                        painterResource(icon),
                        call.status,
                        Modifier.size(16.dp),
                        tint = Color(color),
                    )
                }
            }
        }
        if (background) {
            val label = androidx.compose.ui.res.stringResource(R.string.open_code_background_task)
            ActionHelp(label, null) {
                Icon(
                    painterResource(R.drawable.ic_stack),
                    label,
                    Modifier.padding(end = 8.dp).size(16.dp),
                    tint = Color(FactoryStyle.MUTED),
                )
            }
        }
        Text(
            call.name,
            color = color,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = textStyle,
        )
        Text(
            call.input,
            Modifier.weight(1f).padding(start = 8.dp),
            color = color,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
            style = textStyle,
        )
    }
}

@Composable
internal fun ToolCardScreen(
    state: ToolCardState,
    active: Boolean,
    background: Int,
    open: (() -> Unit)?,
    section: Boolean = false,
) {
    Column(Modifier.fillMaxWidth()) {
        SelectionContainer {
            val content: @Composable androidx.compose.foundation.layout.ColumnScope.() -> Unit = {
                for (line in state.lines) {
                    if (line.code != null) {
                        val modifier =
                            Modifier.fillMaxWidth().let {
                                if (line.fileRead)
                                    it.background(Color(FactoryStyle.BLUE)).padding(start = 3.dp)
                                else it
                            }
                        Column(modifier.background(Color(background))) {
                            TranscriptCodeBlock(
                                RichTranscriptBlock.Code(line.code, line.color, false)
                            )
                        }
                    } else {
                        Row(Modifier.fillMaxWidth().padding(start = line.indent.dp)) {
                            if (line.active && active) ToolActivityMark()
                            ToolText(line)
                        }
                    }
                }
            }
            if (section)
                Column(Modifier.fillMaxWidth().padding(horizontal = 14.dp), content = content)
            else
                TranscriptBox(
                    "transcript-tool",
                    Modifier.background(Color(background)),
                    14.dp,
                    content,
                )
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
        line.text,
        color = Color(line.color),
        style =
            TextStyle(
                fontFamily = FontFamily.Monospace,
                fontSize = 14.sp,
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
            drawRect(
                Color(colors[index]),
                Offset(point.first * step, (point.second + 0.25f) * step),
                Size(side, side),
            )
        }
    }
}
