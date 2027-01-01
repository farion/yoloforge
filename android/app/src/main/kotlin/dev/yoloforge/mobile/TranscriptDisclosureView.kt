package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Rect
import android.text.SpannableString
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.AnnotatedString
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

    fun previewLines(limit: Int = 3): List<OpenCodeTranscript.PreviewLine> {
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
        result.prependPreview(text, state.color, state.working, limit)
        return result.toList()
    }

    @Composable
    override fun Content() {
        YoloTheme { TranscriptDisclosureScreen(AndroidTranscriptPlatform, state, toggle) }
    }
}

@Composable
internal fun TranscriptDisclosureActivity() {
    TranscriptActivityMark(AndroidTranscriptPlatform)
}

internal object AndroidTranscriptPlatform : TranscriptPlatform {
    @Composable override fun painter(icon: TranscriptIcon) = painterResource(drawable(icon))

    fun drawable(icon: TranscriptIcon): Int =
        when (icon) {
            TranscriptIcon.Error -> R.drawable.ic_x
            TranscriptIcon.Success -> R.drawable.ic_check_circle
            TranscriptIcon.Clock -> R.drawable.ic_clock
            TranscriptIcon.Plus -> R.drawable.ic_plus
            TranscriptIcon.Minus -> R.drawable.ic_minus
            TranscriptIcon.Stack -> R.drawable.ic_stack
        }

    @Composable
    override fun backgroundTaskLabel() =
        androidx.compose.ui.res.stringResource(R.string.open_code_background_task)

    @Composable
    override fun subagentLabel(start: Boolean) =
        androidx.compose.ui.res.stringResource(
            if (start) R.string.open_code_subagent_prompt else R.string.open_code_subagent_answer
        )

    @Composable
    override fun activityTimeMillis(): Long {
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
        return time
    }
}
