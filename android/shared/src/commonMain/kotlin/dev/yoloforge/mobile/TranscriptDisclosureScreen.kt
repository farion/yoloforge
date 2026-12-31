package dev.yoloforge.mobile

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

enum class TranscriptIcon {
    Error,
    Success,
    Clock,
    Plus,
    Minus,
    Stack,
}

interface TranscriptPlatform {
    @Composable fun painter(icon: TranscriptIcon): Painter

    @Composable fun backgroundTaskLabel(): String

    @Composable fun subagentLabel(start: Boolean): String

    @Composable fun activityTimeMillis(): Long
}

/** Expansion policy is independent of widgets and uses the existing per-activity stable keys. */
class TranscriptDisclosureExpansion(
    private val saved: MutableSet<String>,
    private val keys: List<String>,
) {
    var open: Boolean = keys.any { it in saved }
        private set

    init {
        if (open) saved.addAll(keys)
    }

    fun toggle(): Boolean {
        open = !open
        if (open) saved.addAll(keys) else saved.removeAll(keys.toSet())
        return open
    }
}

data class TranscriptDisclosureState(
    val caption: AnnotatedString,
    val open: Boolean,
    val factory: Boolean,
    val active: Boolean,
    val result: Int?,
    val tooltip: String,
    val middleEllipsis: Boolean = false,
    val activityGroup: Boolean = false,
) {
    val color: Int
        get() = if (factory) FactoryColors.PETROL else FactoryColors.MUTED

    val working: Boolean
        get() = if (activityGroup) active else result?.let { it == 0 } ?: active

    val icon: TranscriptIcon
        get() =
            when {
                activityGroup -> if (open) TranscriptIcon.Minus else TranscriptIcon.Plus
                result == 2 -> TranscriptIcon.Clock
                result != null && result > 0 -> TranscriptIcon.Success
                result != null && result < 0 -> TranscriptIcon.Error
                open -> TranscriptIcon.Minus
                else -> TranscriptIcon.Plus
            }

    val iconColor: Int
        get() =
            when {
                activityGroup -> color
                result == 2 -> FactoryColors.AMBER
                result != null && result > 0 -> FactoryColors.GREEN
                result != null && result < 0 -> FactoryColors.RED
                else -> color
            }

    val statusDescription: String
        get() =
            when {
                working -> "arbeitet"
                activityGroup -> if (open) "ausgeklappt" else "eingeklappt"
                result == 2 -> "wartet"
                result != null && result > 0 -> "abgeschlossen"
                result != null && result < 0 -> "fehlgeschlagen"
                open -> "ausgeklappt"
                else -> "eingeklappt"
            }

    fun description(): String = caption.text + if (open) " · einklappen" else " · ausklappen"
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TranscriptDisclosureScreen(
    platform: TranscriptPlatform,
    state: TranscriptDisclosureState,
    toggle: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val focused by interaction.collectIsFocusedAsState()
    val hovered by interaction.collectIsHoveredAsState()
    TooltipBox(
        positionProvider =
            TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
        tooltip = { PlainTooltip { Text(state.tooltip) } },
        state = rememberTooltipState(),
    ) {
        Row(
            Modifier.fillMaxWidth()
                .padding(horizontal = if (state.activityGroup) 14.dp else 0.dp)
                .semantics {
                    contentDescription = state.description()
                    stateDescription = state.statusDescription
                }
                .clickable(
                    interactionSource = interaction,
                    indication = null,
                    role = Role.Button,
                    onClick = toggle,
                ),
            horizontalArrangement = Arrangement.spacedBy(if (state.activityGroup) 0.dp else 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (state.activityGroup) {
                Box(
                    Modifier.size(0.dp, 17.dp).wrapContentWidth(Alignment.Start, unbounded = true)
                ) {
                    if (state.working)
                        Box(Modifier.offset(x = (-14).dp)) { TranscriptActivityMark(platform) }
                }
            } else if (state.working) TranscriptActivityMark(platform)
            if (state.activityGroup) {
                Text(
                    if (state.open) "- " else "+ ",
                    color =
                        Color(
                            if (pressed || focused || hovered) FactoryColors.TEXT else state.color
                        ),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 14.sp,
                )
            } else
                Icon(
                    platform.painter(state.icon),
                    null,
                    Modifier.size(16.dp),
                    tint = Color(state.iconColor),
                )
            Text(
                state.caption,
                color =
                    Color(if (pressed || focused || hovered) FactoryColors.TEXT else state.color),
                maxLines = if (state.factory || state.activityGroup) 1 else Int.MAX_VALUE,
                overflow =
                    if (state.middleEllipsis) TextOverflow.MiddleEllipsis
                    else TextOverflow.Ellipsis,
                style = TranscriptTypography.body,
            )
        }
    }
}

/** Static for a tool line, animated for running disclosures and compact rows. */
@Composable
fun TranscriptActivityMark(platform: TranscriptPlatform? = null) {
    val time = platform?.activityTimeMillis()
    val modifier = Modifier.size(12.dp, 17.dp)
    Canvas(if (time == null) modifier.semantics { contentDescription = "arbeitet" } else modifier) {
        val colors = listOf(0xff7597f4, 0xff5672c1, 0xff3e5391, 0xff2c3c6a, 0xff202c4d, 0xff1b243d)
        val positions = listOf(0 to 0, 1 to 0, 1 to 1, 1 to 2, 0 to 2, 0 to 1)
        val head = (((time ?: 0L) / 100) % colors.size).toInt()
        val step = minOf(size.width / 2, size.height / 3)
        val side = step * .72f
        positions.forEachIndexed { index, point ->
            drawRect(
                Color(
                    colors[if (time == null) index else (head + colors.size - index) % colors.size]
                ),
                Offset(point.first * step, (point.second + .25f) * step),
                Size(side, side),
            )
        }
    }
}
