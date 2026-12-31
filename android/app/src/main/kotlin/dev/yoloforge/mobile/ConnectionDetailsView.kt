package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.lifecycle.compose.collectAsStateWithLifecycle

/** Temporary Java/Compose boundary while the surrounding navigation remains View-based. */
internal class ConnectionDetailsView(page: LinearLayout, model: ConnectionViewModel) {
    init {
        val view =
            ComposeView(page.context).apply {
                setViewCompositionStrategy(
                    ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
                )
                setContent {
                    val state by model.state.collectAsStateWithLifecycle()
                    YoloTheme { ConnectionDetailsScreen(state) }
                }
            }
        page.addView(view, LinearLayout.LayoutParams(-1, -2))
    }
}
