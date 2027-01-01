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
            ActionHelp(runner.details(card.description), null) {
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
                        card.title,
                        Modifier.padding(bottom = 4.dp),
                        color = Color(FactoryColors.TEXT),
                        fontSize = if (card.compact) 14.sp else 16.sp,
                        lineHeight = 19.sp,
                        maxLines = 1,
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
                        if (card.tokens.isNotEmpty())
                            StatusPillScreen(
                                card.tokens,
                                FactoryColors.MUTED,
                                icon = resources.statusIcon(card.tokens, FactoryColors.MUTED),
                                motionEnabled = motionEnabled,
                            )
                    }
                    if (card.explanation.isNotBlank())
                        Text(
                            card.explanation,
                            Modifier.padding(top = 4.dp),
                            color = Color(runner.color(color)),
                            fontSize = 12.sp,
                            lineHeight = 16.sp,
                        )
                    card.error?.let { Text(it, color = Color(FactoryColors.RED), fontSize = 12.sp) }
                    if (card.preview.isNotEmpty())
                        Text(
                            card.preview,
                            color = Color(FactoryColors.TEXT),
                            fontSize = 14.sp,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                        )
                    card.acceptanceStats?.let { stats ->
                        Text(
                            stats.annotatedText(),
                            color = Color(FactoryColors.MUTED),
                            fontSize = 12.sp,
                        )
                    }
                    if (lines.isNotEmpty()) WorkCardPreview(lines, motionEnabled)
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
                                    fontSize = 12.sp,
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
private fun WorkCardPreview(lines: List<WorkPreviewLine>, motionEnabled: Boolean) {
    Column(
        Modifier.fillMaxWidth()
            .padding(top = 6.dp)
            .background(Color.Black, RoundedCornerShape(5.dp))
            .padding(6.dp)
    ) {
        for (index in 0..2) {
            val line = lines.getOrNull(index)
            Text(
                line?.text ?: AnnotatedString(""),
                Modifier.alpha(workAlpha(line?.active == true, motionEnabled)),
                color = Color(line?.color ?: FactoryColors.TEXT),
                fontSize = 12.sp,
                lineHeight = 15.sp,
                fontFamily = FontFamily.Monospace,
                maxLines = 1,
                softWrap = false,
            )
        }
    }
}
