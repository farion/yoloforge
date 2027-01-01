package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource

internal class ProjectFactoryMenuView(context: Context) : AbstractComposeView(context) {
    var state by mutableStateOf(ProjectFactoryMenuState())
    var beforeOpen: () -> Boolean = { true }
    var pause: () -> Unit = {}
    var usage: () -> Unit = {}
    var settings: () -> Unit = {}

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        YoloTheme {
            ProjectFactoryMenuScreen(
                state,
                { beforeOpen() },
                { if (state.blocked == null) pause() },
                { if (state.blocked == null) usage() },
                { if (state.hasProject) settings() },
            )
        }
    }
}

@Composable
internal fun ProjectFactoryMenuScreen(
    state: ProjectFactoryMenuState,
    beforeOpen: () -> Boolean,
    pause: () -> Unit,
    usage: () -> Unit,
    settings: () -> Unit = {},
) {
    ProjectFactoryMenuScreen(
        state,
        beforeOpen,
        pause,
        usage,
        menu = painterResource(R.drawable.ic_dots_three),
        playback = {
            painterResource(if (state.paused) R.drawable.ic_play else R.drawable.ic_pause)
        },
        chart = { painterResource(R.drawable.ic_chart_line) },
        settings = settings,
    )
}
