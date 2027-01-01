package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import android.widget.LinearLayout
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy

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

    fun textBlocks(): List<String> = parts.panelTextBlocks()

    fun previewLines(limit: Int = 3): List<OpenCodeTranscript.PreviewLine> {
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        for (part in parts.asReversed()) {
            if (result.size >= limit) break
            when (part) {
                is TranscriptPanelPart.Rich ->
                    for (line in TranscriptPreview.lines(part.blocks, limit).asReversed()) {
                        if (result.size >= limit) break
                        result.addFirst(line)
                    }
                is TranscriptPanelPart.Text -> {
                    result.prependPreview(
                        part.text,
                        if (part.badge) android.graphics.Color.WHITE else part.color,
                        limit = limit,
                    )
                }
            }
        }
        return result.toList()
    }

    @Composable
    override fun Content() {
        YoloTheme {
            TranscriptPanelScreen(AndroidTranscriptPlatform, parts, subagent, subagentStart, open) {
                TranscriptRichText(it, fileDialog)
            }
        }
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

        fun reviewResponse(
            context: Context,
            decision: TranscriptReviewDecision,
            key: String,
            expanded: MutableSet<String>,
        ): View {
            val panel =
                review(
                    context,
                    decision.status,
                    decision.color,
                    decision.reason,
                    decision.problem,
                    decision.evidence,
                    decision.followup,
                )
            if (decision.status != R.string.open_code_review_rework) return panel
            return LinearLayout(context).apply {
                orientation = LinearLayout.VERTICAL
                addView(panel)
                addView(
                    TranscriptDisclosure(
                        context,
                        context.getString(R.string.review_original_answer),
                        true,
                        "$key/original",
                        null,
                        expanded,
                        null,
                        false,
                    ) {
                        it.addView(plain(context, decision.original, FactoryStyle.TEXT, true))
                    }
                )
            }
        }
    }
}
