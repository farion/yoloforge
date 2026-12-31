package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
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
