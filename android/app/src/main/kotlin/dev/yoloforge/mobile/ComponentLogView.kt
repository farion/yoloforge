package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.referentialEqualityPolicy
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import java.time.ZoneId

/** Mounts the shared log console in the Android view hierarchy. */
internal class ComponentLogView(context: Context, private val log: ComponentLog) {
    private var state by mutableStateOf(project(log, false, false), referentialEqualityPolicy())
    val root =
        ComposeView(context).apply {
            setViewCompositionStrategy(
                ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
            )
            setContent {
                YoloTheme {
                    ComponentLogScreen(
                        state,
                        ComponentLog.timeFormatter(ZoneId.systemDefault()),
                        skeleton = { SkeletonScreen(it) },
                    ) { selected ->
                        if (selected != log.selected) {
                            log.selected = selected
                            show(log, state.online, state.loading)
                        }
                    }
                }
            }
        }

    fun show(log: ComponentLog, online: Boolean, loading: Boolean) {
        state = project(log, online, loading)
    }

    fun availability(log: ComponentLog, online: Boolean, loading: Boolean) =
        show(log, online, loading)

    private fun project(log: ComponentLog, online: Boolean, loading: Boolean) =
        ComponentLogUiState(log.sources(), log.selected, log.entries(), online, loading)
}
