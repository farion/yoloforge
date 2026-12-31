package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Rect
import android.text.SpannableString
import android.text.Spanned
import android.text.style.ForegroundColorSpan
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive

internal class TranscriptDisclosureView(
    context: Context,
    initial: TranscriptDisclosureState,
    private val toggle: () -> Unit,
) : AbstractComposeView(context) {
    var state by mutableStateOf(initial)
        private set

    // XML/tooling construction has no side effects or lazy content to load.
    constructor(
        context: Context
    ) : this(
        context,
        TranscriptDisclosureState(AnnotatedString(""), false, false, false, null, ""),
        {},
    )

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun update(next: TranscriptDisclosureState) {
        state = next
    }

    fun previewLines(): List<OpenCodeTranscript.PreviewLine> {
        val text = SpannableString(state.caption.text)
        for (span in state.caption.spanStyles) {
            if (span.item.color != Color.Unspecified) {
                text.setSpan(
                    ForegroundColorSpan(span.item.color.toArgb()),
                    span.start,
                    span.end,
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                )
            }
        }
        val result = ArrayDeque<OpenCodeTranscript.PreviewLine>()
        var end = text.length
        while (end > 0 && result.size < 3) {
            var start = end
            while (start > 0 && text[start - 1] != '\n' && text[start - 1] != '\r') start--
            val line = text.subSequence(start, end)
            if (!TextPolicy.blank(line.toString())) {
                result.addFirst(
                    OpenCodeTranscript.PreviewLine(line, state.color, start == 0 && state.working)
                )
            }
            end = start - 1
        }
        return result.toList()
    }

    @Composable
    override fun Content() {
        YoloTheme { TranscriptDisclosureScreen(state, toggle) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TranscriptDisclosureScreen(state: TranscriptDisclosureState, toggle: () -> Unit) {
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
                        Box(Modifier.offset(x = (-14).dp)) { TranscriptDisclosureActivity() }
                }
            } else if (state.working) TranscriptDisclosureActivity()
            if (state.activityGroup) {
                Text(
                    if (state.open) "- " else "+ ",
                    color =
                        Color(
                            if (pressed || focused || hovered) FactoryStyle.TEXT else state.color
                        ),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 14.sp,
                )
            } else
                Icon(
                    painterResource(state.icon),
                    null,
                    Modifier.size(16.dp),
                    tint = Color(state.iconColor),
                )
            Text(
                state.caption,
                color =
                    Color(if (pressed || focused || hovered) FactoryStyle.TEXT else state.color),
                maxLines = if (state.factory || state.activityGroup) 1 else Int.MAX_VALUE,
                overflow =
                    if (state.middleEllipsis) TextOverflow.MiddleEllipsis
                    else TextOverflow.Ellipsis,
                style =
                    TextStyle(
                        fontFamily = FontFamily.Monospace,
                        fontSize = 14.sp,
                        platformStyle = PlatformTextStyle(includeFontPadding = false),
                    ),
            )
        }
    }
}

/** Original six-cell CLI activity prefix, separate from selected or copied text. */
@Composable
internal fun TranscriptDisclosureActivity() {
    val lifecycleState by LocalLifecycleOwner.current.lifecycle.currentStateAsState()
    val view = LocalView.current
    val visible = remember { Rect() }
    var time by remember { mutableLongStateOf(android.os.SystemClock.uptimeMillis()) }
    LaunchedEffect(lifecycleState, view) {
        if (lifecycleState.isAtLeast(Lifecycle.State.STARTED)) {
            while (isActive) {
                val now = android.os.SystemClock.uptimeMillis()
                if (view.isShown && view.getLocalVisibleRect(visible)) time = now
                delay(100 - now % 100)
            }
        }
    }
    Canvas(Modifier.size(12.dp, 17.dp)) {
        val colors = listOf(0xff7597f4, 0xff5672c1, 0xff3e5391, 0xff2c3c6a, 0xff202c4d, 0xff1b243d)
        val positions = listOf(0 to 0, 1 to 0, 1 to 1, 1 to 2, 0 to 2, 0 to 1)
        val head = ((time / 100) % colors.size).toInt()
        val step = minOf(size.width / 2, size.height / 3)
        val side = step * .72f
        positions.forEachIndexed { index, point ->
            drawRect(
                Color(colors[(head + colors.size - index) % colors.size]),
                Offset(point.first * step, (point.second + .25f) * step),
                Size(side, side),
            )
        }
    }
}
