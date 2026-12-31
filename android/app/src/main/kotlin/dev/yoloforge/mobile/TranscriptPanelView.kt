package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Immutable composed text/rich block. Plain fallbacks always retain the original complete text. */
internal class TranscriptPanelView(
    context: Context,
    private val parts: List<TranscriptPanelPart>,
    private val fileDialog: ((String) -> Unit)?,
    private val subagent: Boolean = false,
    private val subagentStart: Boolean = false,
    private val open: (() -> Unit)? = null,
) : AbstractComposeView(context) {
    constructor(context: Context) : this(context, emptyList(), null)

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun boxed(): Boolean = subagent

    fun textBlocks(): List<String> =
        parts.flatMap {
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
                is TranscriptPanelPart.Rich ->
                    for (line in TranscriptPreview.lines(part.blocks).asReversed()) {
                        if (result.size >= 3) break
                        result.addFirst(line)
                    }
                is TranscriptPanelPart.Text -> {
                    var end = part.text.length
                    while (end > 0 && result.size < 3) {
                        var start = end
                        while (
                            start > 0 &&
                                part.text[start - 1] != '\n' &&
                                part.text[start - 1] != '\r'
                        ) start--
                        val line = part.text.substring(start, end)
                        if (!TextPolicy.blank(line)) {
                            result.addFirst(
                                OpenCodeTranscript.PreviewLine(
                                    line,
                                    if (part.badge) android.graphics.Color.WHITE else part.color,
                                    false,
                                )
                            )
                        }
                        end = start - 1
                    }
                }
            }
        }
        return result.toList()
    }

    @Composable
    override fun Content() {
        YoloTheme { TranscriptPanelScreen(parts, fileDialog, subagent, subagentStart, open) }
    }

    companion object {
        fun orchestratorTitle(
            context: Context,
            result: TranscriptOrchestratorTitle.Result,
        ): TranscriptPanelView {
            val mcps =
                result.mcps.takeIf { it.isNotEmpty() }?.joinToString(", ")
                    ?: context.getString(R.string.orchestrator_no_mcps)
            return TranscriptPanelView(
                context,
                listOf(
                    TranscriptPanelPart.Text(
                        context.getString(R.string.orchestrator_result_title) + ": " + result.title,
                        FactoryStyle.TEXT,
                    ),
                    TranscriptPanelPart.Text(
                        context.getString(R.string.orchestrator_required_mcps) + ": " + mcps,
                        FactoryStyle.TEXT,
                    ),
                ),
                null,
            )
        }

        fun subagent(
            context: Context,
            result: TranscriptSubagentResult.Result,
            fileDialog: ((String) -> Unit)?,
        ): TranscriptPanelView {
            val color =
                when (result.state) {
                    "failed",
                    "error",
                    "cancelled",
                    "interrupted" -> FactoryStyle.RED
                    else -> FactoryStyle.SUBAGENT_ACCENT
                }
            return TranscriptPanelView(
                context,
                buildList {
                    add(
                        TranscriptPanelPart.Text(
                            result.heading(context.getString(R.string.open_code_subagent_result)),
                            color,
                        )
                    )
                    if (result.extraMetadata.isNotEmpty())
                        add(TranscriptPanelPart.Text(result.extraMetadata, FactoryStyle.MUTED))
                    add(
                        TranscriptPanelPart.Rich(TranscriptRichTextProjection.markdown(result.body))
                    )
                },
                fileDialog,
                subagent = true,
            )
        }

        fun subagentStart(
            context: Context,
            activity: OpenCodeTranscript.Activity,
            open: (() -> Unit)? = null,
        ): TranscriptPanelView {
            val failed = ProjectAutomation.toolStatus(activity.value) in listOf("error", "failed")
            val details =
                ToolCardProjection.from(activity, false) { context.getString(it) }.lines.drop(1)
            val input = TranscriptSubagentResult.startInput(activity.value)
            val state = activity.value.optJSONObject("state")
            val output = state?.optString("output") ?: activity.value.optString("output")
            val session = TranscriptSubagentResult.startSession(activity.value, output)
            val title =
                TranscriptSubagentResult.heading(
                    input?.optString("description").orEmpty(),
                    session,
                    context.getString(R.string.open_code_subagent_start),
                )
            val parts = buildList {
                add(
                    TranscriptPanelPart.Text(
                        title,
                        if (failed) FactoryStyle.RED else FactoryStyle.SUBAGENT_ACCENT,
                    )
                )
                if (failed)
                    add(
                        TranscriptPanelPart.Text(
                            context.getString(R.string.open_code_tool_error),
                            FactoryStyle.RED,
                        )
                    )
                addAll(details.map { TranscriptPanelPart.Text(it.text, it.color) })
            }
            return TranscriptPanelView(
                context,
                parts,
                null,
                subagent = true,
                subagentStart = true,
                open = open,
            )
        }

        fun plain(
            context: Context,
            text: String,
            color: Int,
            selectable: Boolean,
        ): TranscriptPanelView =
            TranscriptPanelView(
                context,
                listOf(TranscriptPanelPart.Text(text, color, selectable)),
                null,
            )

        fun compaction(
            context: Context,
            state: TranscriptCompaction,
            fileDialog: ((String) -> Unit)?,
        ): TranscriptPanelView {
            state.raw?.let {
                return plain(context, it, FactoryStyle.MUTED, true)
            }
            val parts = buildList {
                add(
                    TranscriptPanelPart.Text(
                        context.getString(state.title) + " · " + context.getString(state.reason),
                        state.color,
                    )
                )
                state.summary?.let {
                    add(TranscriptPanelPart.Rich(TranscriptRichTextProjection.markdown(it)))
                }
                state.detail?.let { add(TranscriptPanelPart.Text(it, FactoryStyle.TEXT)) }
            }
            return TranscriptPanelView(context, parts, fileDialog)
        }

        fun question(
            context: Context,
            body: String,
            answered: Boolean,
            fileDialog: ((String) -> Unit)?,
        ): TranscriptPanelView {
            val parts = buildList {
                if (answered)
                    add(TranscriptPanelPart.Text("Beantwortet", FactoryStyle.MUTED, false, true))
                add(TranscriptPanelPart.Rich(TranscriptRichTextProjection.markdown(body)))
            }
            return TranscriptPanelView(context, parts, fileDialog)
        }

        fun review(
            context: Context,
            title: Int,
            color: Int,
            reason: String?,
            problem: String?,
            evidence: String?,
            followup: String?,
        ): TranscriptPanelView {
            val parts = buildList {
                add(TranscriptPanelPart.Text(context.getString(title), color))
                for (text in listOf(reason, problem)) if (text != null && !TextPolicy.blank(text)) {
                    add(TranscriptPanelPart.Text(text, FactoryStyle.TEXT))
                }
                if (evidence != null && !TextPolicy.blank(evidence)) {
                    add(
                        TranscriptPanelPart.Text(
                            context.getString(R.string.open_code_review_evidence, evidence),
                            FactoryStyle.TEXT,
                        )
                    )
                }
                if (followup != null && !TextPolicy.blank(followup)) {
                    add(
                        TranscriptPanelPart.Text(
                            context.getString(R.string.open_code_review_followup, followup),
                            FactoryStyle.TEXT,
                        )
                    )
                }
            }
            return TranscriptPanelView(context, parts, null)
        }
    }
}

@Composable
internal fun TranscriptPanelScreen(
    parts: List<TranscriptPanelPart>,
    fileDialog: ((String) -> Unit)?,
    subagent: Boolean = false,
    subagentStart: Boolean = false,
    open: (() -> Unit)? = null,
) {
    if (subagent) {
        TranscriptBox(
            if (subagentStart) "subagent-start-box" else "subagent-result-box",
            Modifier.background(Color(FactoryStyle.SUBAGENT_BACKGROUND)).drawBehind {
                drawRect(Color(FactoryStyle.SUBAGENT_ACCENT), size = Size(6.dp.toPx(), size.height))
            },
            16.dp,
        ) {
            val headerSize = 1
            Column(
                Modifier.then(if (open == null) Modifier else Modifier.clickable(onClick = open))
            ) {
                TranscriptPanelScreen(parts.take(headerSize), fileDialog)
            }
            var expanded by rememberSaveable { mutableStateOf(false) }
            val caption =
                stringResource(
                    if (subagentStart) R.string.open_code_subagent_prompt
                    else R.string.open_code_subagent_answer
                )
            TranscriptDisclosureScreen(
                TranscriptDisclosureState(
                    AnnotatedString(caption),
                    expanded,
                    false,
                    false,
                    null,
                    caption,
                )
            ) {
                expanded = !expanded
            }
            if (expanded) {
                Spacer(Modifier.height(transcriptLineHeight()))
                TranscriptPanelScreen(parts.drop(headerSize), fileDialog)
            }
        }
        return
    }
    Column(Modifier.fillMaxWidth()) {
        for (part in parts) when (part) {
            is TranscriptPanelPart.Rich -> TranscriptRichText(part.blocks, fileDialog)
            is TranscriptPanelPart.Text -> {
                if (part.badge) {
                    Text(
                        part.text,
                        Modifier.align(Alignment.End)
                            .padding(bottom = 4.dp)
                            .background(
                                Color(FactoryStyle.pillFill(part.color)),
                                RoundedCornerShape(6.dp),
                            )
                            .padding(horizontal = 9.dp, vertical = 4.dp),
                        color = Color.White,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                } else if (part.selectable) SelectionContainer { PanelText(part) }
                else PanelText(part)
            }
        }
    }
}

@Composable
private fun PanelText(part: TranscriptPanelPart.Text) {
    Text(
        part.text,
        color = Color(part.color),
        style =
            TextStyle(
                fontFamily = FontFamily.Monospace,
                fontSize = 14.sp,
                platformStyle = PlatformTextStyle(includeFontPadding = false),
            ),
    )
}
