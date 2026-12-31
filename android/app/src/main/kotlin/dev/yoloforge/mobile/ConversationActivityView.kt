package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive

internal data class ConversationActivityState(
    val label: String = "",
    val color: Int = FactoryStyle.MUTED,
    val details: String = "",
    val statusVisible: Boolean = false,
    val waveVisible: Boolean = false,
    val working: Boolean = false,
    val intentState: IntentState? = null,
    val stateSince: Long = 0,
    val checkoutSync: ChatCheckoutBadge? = null,
    val runner: RunnerPresentation = RunnerPresentation(),
)

/** Native placement boundary only; the complete activity/status content is Compose. */
internal class ConversationActivityView(context: Context) : AbstractComposeView(context) {
    private var state by mutableStateOf(ConversationActivityState())

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun active(): Boolean = state.working

    fun show(state: ConversationActivityState) {
        this.state = state
    }

    fun textBlocks(): List<String> = buildList {
        if (state.waveVisible && state.working) add("OpenCode arbeitet")
        if (state.statusVisible) add(state.label)
        state.checkoutSync?.let { add(it.label) }
        if (state.details.isNotEmpty()) add(state.details)
    }

    @Composable
    override fun Content() {
        YoloTheme { ConversationActivityScreen(state) }
    }
}

@Composable
internal fun ConversationActivityScreen(state: ConversationActivityState) {
    val statusColor =
        state.runner.color(intentWaitColor(state.intentState, state.stateSince, state.color))
    val details = state.runner.details(state.details, state.label)
    Row(
        Modifier.fillMaxWidth()
            .background(Color.Black)
            .testTag("conversation-activity")
            .padding(vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (state.waveVisible) OpenCodeWave(state.working, state.runner.offline())
        if (state.statusVisible) {
            Text(
                state.runner.label(state.label),
                modifier = Modifier.weight(1f, fill = false),
                color = Color(statusColor),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style =
                    TextStyle(
                        fontSize = 13.sp,
                        platformStyle = PlatformTextStyle(includeFontPadding = false),
                    ),
            )
        }
        state.checkoutSync?.let { sync ->
            Icon(
                painterResource(FactoryStyle.statusIcon(sync.color)),
                null,
                Modifier.size(14.dp),
                tint = Color(state.runner.color(sync.color)),
            )
            Text(
                sync.label,
                modifier = Modifier.weight(1f, fill = false),
                color = Color(state.runner.color(sync.color)),
                style =
                    TextStyle(
                        fontSize = 12.sp,
                        platformStyle = PlatformTextStyle(includeFontPadding = false),
                    ),
            )
        }
        if (details.isNotEmpty()) {
            Text(
                details,
                modifier = Modifier.weight(1f),
                color = Color(FactoryStyle.MUTED),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style =
                    TextStyle(
                        fontSize = 10.sp,
                        platformStyle = PlatformTextStyle(includeFontPadding = false),
                    ),
            )
        }
    }
}

@Composable
private fun OpenCodeWave(active: Boolean, offline: Boolean) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var time by remember { mutableLongStateOf(0) }
    LaunchedEffect(active, lifecycle) {
        if (active)
            lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
                while (isActive) {
                    withFrameNanos { time = android.os.SystemClock.uptimeMillis() }
                    delay(50)
                }
            }
    }
    val density = LocalDensity.current.density
    val modifier =
        Modifier.width(64.dp).height(14.dp).let {
            if (active) it.semantics { contentDescription = "OpenCode arbeitet" } else it
        }
    Canvas(modifier) {
        for (dot in OpenCodeWorkingDots.frame(time, active, size.width, size.height, density)) {
            drawRect(
                Color(if (offline) FactoryStyle.MUTED else dot.color),
                Offset(dot.x - dot.radius, dot.y - dot.radius),
                Size(dot.radius * 2, dot.radius * 2),
            )
        }
    }
}
