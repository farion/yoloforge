package dev.yoloforge.mobile

import android.widget.LinearLayout
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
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
                    YoloTheme { AndroidConnectionDetails(state) }
                }
            }
        page.addView(view, LinearLayout.LayoutParams(-1, -2))
    }
}

@Composable
internal fun AndroidConnectionDetails(state: ConnectionUiState) {
    ConnectionDetailsScreen(
        state = state,
        deviceIcon = painterResource(R.drawable.ic_device_mobile),
        serverIcon = painterResource(R.drawable.ic_hard_drives),
        internetIcon = { painterResource(R.drawable.ic_globe) },
        unknown = stringResource(R.string.value_unknown),
        formatCount = { stringResource(R.string.count_value, it) },
    )
}
