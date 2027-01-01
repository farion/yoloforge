package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private val WorkCardFontSize = 12.sp

interface WorkCardResources {
    val acceptLabel: String

    @Composable fun acceptanceIcon(): Painter

    @Composable fun milestoneIcon(icon: WorkMilestone.Icon): Painter

    @Composable fun statusIcon(status: String, color: Int): StatusPillIcon?
}

@Composable
fun WorkCardScreen(
    card: WorkCard,
    lines: List<WorkPreviewLine>,
    resources: WorkCardResources,
    motionEnabled: Boolean,
    open: () -> Unit,
    accept: () -> Unit,
    inspect: (() -> Unit)? = null,
    inspectLabel: String = "",
) {
    val color = intentWaitColor(card.intentState, card.stateSince, card.color)
    val runner = card.runner
    val footer = card.footerText()
    Row(
        Modifier.fillMaxWidth().height(IntrinsicSize.Min),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Keep Row parent data on a direct layout child, not TooltipBox's internal anchor.
        Box(Modifier.weight(1f)) {
            ActionHelp(
                runner.details(card.description),
                null,
                tooltipContent =
                    card.tooltipPrompt?.let { { WorkCardTooltip(card, lines, motionEnabled) } },
            ) {
                Column(
                    Modifier.fillMaxWidth()
                        .workCardSurface(runner.color(color))
                        .onFocusChanged { if (it.isFocused) inspect?.invoke() }
                        .combinedClickable(
                            onClick = open,
                            onLongClick = inspect,
                            onLongClickLabel = inspectLabel,
                        )
                        .semantics { contentDescription = card.title }
                        .padding(12.dp)
                ) {
                    Text(
                        card.titleText(),
                        Modifier.padding(bottom = 4.dp),
                        color = Color(FactoryColors.TEXT),
                        fontSize = WorkCardFontSize,
                        lineHeight = 16.sp,
                        maxLines = if (card.wrapTitle) Int.MAX_VALUE else 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (card.status.isNotEmpty())
                            Box(Modifier.weight(1f)) {
                                StatusPillScreen(
                                    card.statusLabel(),
                                    color,
                                    offline = runner.offline(),
                                    icon =
                                        if (color == FactoryColors.MUTED) null
                                        else resources.statusIcon(card.status, color),
                                    motionEnabled = motionEnabled,
                                )
                            }
                    }
                    card.explanationText()?.let { explanation ->
                        Text(
                            explanation,
                            Modifier.padding(top = 4.dp),
                            color = Color(runner.color(color)),
                            fontSize = WorkCardFontSize,
                            lineHeight = 16.sp,
                        )
                    }
                    card.error?.let {
                        Text(it, color = Color(FactoryColors.RED), fontSize = WorkCardFontSize)
                    }
                    if (card.preview.isNotEmpty())
                        Text(
                            card.preview,
                            color = Color(FactoryColors.TEXT),
                            fontSize = WorkCardFontSize,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                        )
                    Text(
                        card.tokenText(),
                        color = Color(FactoryColors.MUTED),
                        fontSize = WorkCardFontSize,
                    )
                    if (card.showInlineActivity && lines.isNotEmpty())
                        Box(Modifier.padding(top = 8.dp)) {
                            WorkCardPreview(lines.takeLast(3), motionEnabled)
                        }
                    if (footer.isNotEmpty() || card.milestones.isNotEmpty())
                        Row(
                            Modifier.fillMaxWidth().padding(top = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            if (footer.isNotEmpty())
                                Text(
                                    footer,
                                    Modifier.weight(1f),
                                    color = Color(FactoryColors.MUTED),
                                    fontSize = WorkCardFontSize,
                                    maxLines = if (card.wrapFooter) Int.MAX_VALUE else 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            else Spacer(Modifier.weight(1f))
                            for (milestone in card.milestones) Icon(
                                resources.milestoneIcon(milestone.icon),
                                milestone.description,
                                Modifier.padding(start = 4.dp)
                                    .size(14.dp)
                                    .alpha(workAlpha(milestone.working, motionEnabled)),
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
                val label = resources.acceptLabel
                val enabled = card.acceptBlocked == null
                ActionHelp(label, card.acceptBlocked, Modifier.fillMaxSize()) {
                    IconButton(
                        onClick = accept,
                        enabled = enabled,
                        modifier =
                            Modifier.fillMaxSize()
                                .background(Color(FactoryColors.PURPLE), RoundedCornerShape(10.dp))
                                .alpha(if (enabled) 1f else .5f),
                    ) {
                        Icon(resources.acceptanceIcon(), label, tint = Color.White)
                    }
                }
            }
    }
}

@Composable
internal fun WorkCardTooltip(card: WorkCard, lines: List<WorkPreviewLine>, motionEnabled: Boolean) {
    Column(Modifier.width(640.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            card.tooltipPrompt.orEmpty(),
            color = Color(FactoryColors.TEXT),
            fontFamily = FontFamily.Monospace,
            fontSize = WorkCardFontSize,
            maxLines = 5,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            card.tooltipDependencies,
            color = Color(FactoryColors.TEXT),
            fontSize = WorkCardFontSize,
        )
        if (lines.isNotEmpty()) WorkCardPreview(lines.takeLast(10), motionEnabled, 10)
    }
}

@Composable
private fun WorkCardPreview(lines: List<WorkPreviewLine>, motionEnabled: Boolean, rows: Int = 3) {
    Column(
        Modifier.fillMaxWidth()
            .padding(top = 6.dp)
            .background(Color.Black, RoundedCornerShape(5.dp))
            .padding(6.dp)
    ) {
        for (index in 0 until rows) {
            val line = lines.getOrNull(index)
            Text(
                line?.text ?: AnnotatedString(""),
                Modifier.alpha(workAlpha(line?.active == true, motionEnabled)),
                color = Color(line?.color ?: FactoryColors.TEXT),
                fontSize = WorkCardFontSize,
                lineHeight = 15.sp,
                fontFamily = FontFamily.Monospace,
                maxLines = 1,
                softWrap = false,
            )
        }
    }
}
