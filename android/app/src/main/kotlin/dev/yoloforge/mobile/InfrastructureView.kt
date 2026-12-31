package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource

/** Mount the shared topology and resolve Android icons and click targets. */
internal class InfrastructureView(context: Context) : AbstractComposeView(context) {
    private var displayed by mutableStateOf<List<Infrastructure.Node>>(emptyList())
    private var latest: List<Infrastructure.Node> = emptyList()
    private var open: ((Infrastructure.Node) -> Unit)? = null

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun show(nodes: List<Infrastructure.Node>, open: (Infrastructure.Node) -> Unit) {
        latest = nodes.toList()
        this.open = open
        if (
            displayed.size != latest.size ||
                displayed.indices.any { !displayed[it].sameDisplay(latest[it]) }
        )
            displayed = latest
    }

    fun textBlocks(): List<String> = displayed.flatMap { listOf(it.title, it.status) + it.facts }

    @Composable
    override fun Content() {
        YoloTheme {
            InfrastructureScreen(displayed, icon = { painterResource(it.icon) }) { index ->
                latest.getOrNull(index)?.let { open?.invoke(it) }
            }
        }
    }
}
