package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Typeface
import android.text.SpannableString
import android.text.Spanned
import android.text.style.StyleSpan
import android.widget.LinearLayout
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource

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
                    AndroidTranscriptPlatform,
                    activity?.let {
                        CompactToolCall.from(it, context.getString(R.string.open_code_tool_unnamed))
                    } ?: call,
                    activity?.running() == true,
                    open,
                    activity?.isBackground() == true,
                )
            else
                ToolCardScreen(
                    stringResource(R.string.open_code_full_tool),
                    state,
                    activity?.running() == true,
                    background,
                    open,
                    section,
                )
        }
    }

    private val preview by
        lazy(LazyThreadSafetyMode.NONE) {
            val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
            for (line in state.lines.asReversed()) {
                if (result.size >= 10) break
                val code = line.code
                if (code != null) {
                    for (entry in
                        TranscriptPreview.lines(
                                listOf(RichTranscriptBlock.Code(code, line.color, false)),
                                10,
                            )
                            .asReversed()) {
                        if (result.size >= 10) break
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
                    result.prependPreview(styled, line.color, line.active, 10)
                }
            }
            result.toList()
        }

    fun previewLines(limit: Int = 3): List<OpenCodeTranscript.PreviewLine> =
        compact?.let {
            listOf(
                OpenCodeTranscript.PreviewLine(
                    it.text,
                    FactoryStyle.MUTED,
                    activity?.running() == true,
                )
            )
        }
            ?: preview.takeLast(limit).map {
                OpenCodeTranscript.PreviewLine(
                    it.text,
                    it.color,
                    it.active && activity?.running() == true,
                )
            }

    fun textBlocks(): List<String> = compact?.let { listOf(it.text) } ?: state.textBlocks()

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
