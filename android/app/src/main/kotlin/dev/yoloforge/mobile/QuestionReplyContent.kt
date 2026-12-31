package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle

/**
 * Transitional host for Compose question controls; the prompt/attachment editor stays independent.
 */
internal class QuestionReplyContent(
    page: LinearLayout,
    model: ConversationViewModel,
    events: QuestionReplyEvents,
) {
    init {
        page.addView(
            ComposeView(page.context).apply {
                setViewCompositionStrategy(
                    ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
                )
                setContent {
                    val state by model.state.collectAsStateWithLifecycle()
                    YoloTheme { QuestionReplyScreen(state.reply, events) }
                }
            },
            LinearLayout.LayoutParams(-1, -2),
        )
    }
}

@Composable
internal fun QuestionReplyScreen(state: QuestionReplyUiState?, events: QuestionReplyEvents) {
    QuestionReplyScreen(state, events) { tab ->
        val readiness =
            when (tab.state) {
                QuestionReplyUiState.Readiness.READY -> R.string.question_reply_ready
                QuestionReplyUiState.Readiness.OPEN -> R.string.question_reply_open
                QuestionReplyUiState.Readiness.OPTIONAL -> R.string.question_reply_optional
            }
        stringResource(R.string.question_reply_title, stringResource(readiness), tab.title)
    }
}
