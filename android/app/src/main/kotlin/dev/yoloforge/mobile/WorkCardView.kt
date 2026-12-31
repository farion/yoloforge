package dev.yoloforge.mobile

import android.animation.ValueAnimator
import android.content.Context
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.yoloforge.mobile.OpenCodeTranscript.PreviewLine

internal data class WorkMilestone(
    val icon: Int,
    val description: String,
    val color: Int,
    val working: Boolean,
)

internal data class WorkCard(
    val title: String,
    val reference: String,
    val status: String,
    val color: Int,
    val description: String = status,
    val preview: String = "",
    val metadata: String = "",
    val footer: String = "",
    val error: String? = null,
    val compact: Boolean = false,
    val milestones: List<WorkMilestone> = emptyList(),
    val activityRole: String = "",
    val canAccept: Boolean = false,
    val acceptBlocked: String? = null,
    val tokens: String = "",
    val acceptanceStats: AcceptanceStats? = null,
    val intentState: IntentState? = null,
    val stateSince: Long = 0,
    val wrapFooter: Boolean = false,
    val runner: RunnerPresentation = RunnerPresentation(),
)

/** Mounting/animation boundary for the existing board; all card content and actions are Compose. */
internal class WorkCardView(context: Context) : AbstractComposeView(context) {
    private var card by mutableStateOf<WorkCard?>(null)
    private var lines by mutableStateOf<List<PreviewLine>>(emptyList())
    private var open: () -> Unit = {}
    private var accept: () -> Unit = {}
    private var animationHolds = 0

    init {
        setViewCompositionStrategy(
            object : ViewCompositionStrategy {
                override fun installFor(view: AbstractComposeView): () -> Unit = {}
            }
        )
    }

    fun retainAnimation() {
        animationHolds++
    }

    fun releaseAnimation() {
        check(animationHolds > 0)
        animationHolds--
        if (animationHolds == 0 && !isAttachedToWindow) disposeComposition()
    }

    override fun onDetachedFromWindow() {
        super.onDetachedFromWindow()
        if (animationHolds == 0) disposeComposition()
    }

    fun show(value: WorkCard, open: () -> Unit, accept: () -> Unit = {}) {
        card = value
        this.open = open
        this.accept = accept
    }

    fun preview(value: List<PreviewLine>) {
        lines = value.toList()
    }

    fun textBlocks(): List<String> =
        card?.let {
            listOf(
                it.title,
                it.reference,
                it.status,
                it.description,
                it.preview,
                it.metadata,
                it.footer,
            ) + lines.map { line -> line.text.toString() }
        } ?: emptyList()

    @Composable
    override fun Content() {
        card?.let { value ->
            val color = intentWaitColor(value.intentState, value.stateSince, value.color)
            YoloTheme { WorkCardScreen(value.copy(color = color), lines, { open() }, { accept() }) }
        }
    }
}

@Composable
internal fun WorkCardScreen(
    card: WorkCard,
    lines: List<PreviewLine> = emptyList(),
    open: () -> Unit,
    accept: () -> Unit = {},
) {
    val runner = card.runner
    val inFooter = card.wrapFooter || card.compact && card.metadata.isEmpty()
    val metadata = if (inFooter) card.metadata else runner.details(card.metadata, card.status)
    val footer = if (inFooter) runner.details(card.footer) else card.footer
    Row(
        Modifier.fillMaxWidth().height(IntrinsicSize.Min),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Keep Row parent data on a direct layout child, not TooltipBox's internal anchor.
        Box(Modifier.weight(1f)) {
            ActionHelp(runner.details(card.description), null) {
                Column(
                    Modifier.fillMaxWidth()
                        .workCardSurface(runner.color(card.color))
                        .clickable(onClick = open)
                        .semantics { contentDescription = card.title }
                        .padding(12.dp)
                ) {
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (card.status.isNotEmpty())
                            androidx.compose.foundation.layout.Box(Modifier.weight(1f)) {
                                ComposeStatusPill(
                                    runner.label(
                                        if (card.reference.isEmpty()) card.status
                                        else "${card.reference}: ${card.status}"
                                    ),
                                    card.color,
                                    offline = runner.offline(),
                                    icon =
                                        if (card.color == FactoryStyle.MUTED) 0
                                        else FactoryStyle.labeledStatusIcon(card.status, card.color),
                                )
                            }
                        if (card.tokens.isNotEmpty())
                            ComposeStatusPill(card.tokens, FactoryStyle.MUTED)
                    }
                    card.error?.let { Text(it, color = Color(FactoryStyle.RED), fontSize = 12.sp) }
                    Text(
                        card.title,
                        Modifier.padding(top = 4.dp),
                        color = Color(FactoryStyle.TEXT),
                        fontSize = if (card.compact) 14.sp else 16.sp,
                        lineHeight = 19.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (metadata.isNotEmpty())
                        Text(
                            metadata,
                            color = Color(FactoryStyle.MUTED),
                            fontSize = 12.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    if (card.preview.isNotEmpty())
                        Text(
                            card.preview,
                            color = Color(FactoryStyle.TEXT),
                            fontSize = 14.sp,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                        )
                    card.acceptanceStats?.let { stats ->
                        Text(
                            buildAnnotatedString {
                                if (stats.added.isNotEmpty()) {
                                    withStyle(SpanStyle(color = Color(FactoryStyle.GREEN))) {
                                        append(stats.added)
                                    }
                                    append("  ")
                                    withStyle(SpanStyle(color = Color(FactoryStyle.RED))) {
                                        append(stats.removed)
                                    }
                                    if (stats.tokens.isNotEmpty()) append("  ")
                                }
                                append(stats.tokens)
                            },
                            color = Color(FactoryStyle.MUTED),
                            fontSize = 12.sp,
                        )
                    }
                    if (lines.isNotEmpty()) {
                        Text(card.activityRole, color = Color(FactoryStyle.MUTED), fontSize = 12.sp)
                        Column(
                            Modifier.fillMaxWidth()
                                .padding(top = 6.dp)
                                .background(Color.Black, RoundedCornerShape(5.dp))
                                .padding(6.dp)
                        ) {
                            for (index in 0..2) {
                                val line = lines.getOrNull(index)
                                Text(
                                    previewAnnotatedText(line?.text ?: ""),
                                    Modifier.alpha(workAlpha(line?.active == true)),
                                    color = Color(line?.color ?: FactoryStyle.TEXT),
                                    fontSize = 12.sp,
                                    lineHeight = 15.sp,
                                    fontFamily = FontFamily.Monospace,
                                    maxLines = 1,
                                    softWrap = false,
                                )
                            }
                        }
                    }
                    if (footer.isNotEmpty() || card.milestones.isNotEmpty())
                        Row(
                            Modifier.fillMaxWidth().padding(top = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                footer,
                                Modifier.weight(1f),
                                color = Color(FactoryStyle.MUTED),
                                fontSize = 12.sp,
                                maxLines = if (card.wrapFooter) Int.MAX_VALUE else 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            for (milestone in card.milestones) Icon(
                                painterResource(milestone.icon),
                                milestone.description,
                                Modifier.padding(start = 4.dp)
                                    .size(14.dp)
                                    .alpha(workAlpha(milestone.working)),
                                tint = Color(runner.color(milestone.color)),
                            )
                        }
                }
            }
        }
        // Reserve the action's width at the Row boundary, before measuring the weighted card.
        // TooltipBox must not consume the available width on behalf of its content.
        if (card.canAccept)
            Box(Modifier.padding(start = 8.dp).width(48.dp).fillMaxHeight()) {
                ActionHelp(IntentAction.Accept.label, card.acceptBlocked, Modifier.fillMaxSize()) {
                    IconButton(
                        onClick = accept,
                        enabled = card.acceptBlocked == null,
                        modifier =
                            Modifier.fillMaxSize()
                                .background(Color(FactoryStyle.PURPLE), RoundedCornerShape(10.dp))
                                .alpha(if (card.acceptBlocked == null) 1f else .5f),
                    ) {
                        Icon(
                            painterResource(R.drawable.ic_check),
                            IntentAction.Accept.label,
                            tint = Color.White,
                        )
                    }
                }
            }
    }
}

@Composable
internal fun workAlpha(working: Boolean): Float {
    val enabled = remember { ValueAnimator.areAnimatorsEnabled() }
    if (!working || !enabled) return 1f
    val alpha by
        rememberInfiniteTransition(label = "Work activity")
            .animateFloat(
                1f,
                .44f,
                infiniteRepeatable(tween(700), RepeatMode.Reverse),
                label = "Work pulse",
            )
    return alpha
}

@Composable
internal fun workRotation(working: Boolean): Float {
    val enabled = remember { ValueAnimator.areAnimatorsEnabled() }
    if (!working || !enabled) return 0f
    val rotation by
        rememberInfiniteTransition(label = "Work rotation")
            .animateFloat(
                0f,
                360f,
                infiniteRepeatable(tween(2400, easing = LinearEasing)),
                label = "Work rotation angle",
            )
    return rotation
}
