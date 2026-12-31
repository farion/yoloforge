package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource

/** The host only attaches to the Activity; columns, scrolling, tooltips and actions are Compose. */
internal class ConnectionHeaderView(context: Context) : AbstractComposeView(context) {
    private var displayed by mutableStateOf<List<ConnectionItem>>(emptyList())
    private var openAction: ((String) -> Unit)? = null

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun render(items: List<ConnectionItem>, open: (String) -> Unit) {
        openAction = open
        if (displayed != items) displayed = items.toList()
    }

    // Native integration tests use host coordinates, never Compose's private implementation Views.
    fun textBlocks(): List<String> = displayed.flatMap { listOf(it.name, it.detail) }

    @Composable
    override fun Content() {
        YoloTheme { ConnectionHeaderScreen(displayed) { openAction?.invoke(it) } }
    }
}

@Composable
internal fun ConnectionHeaderScreen(items: List<ConnectionItem>, open: (String) -> Unit) {
    ConnectionStrip(items, { painterResource(it) }, open)
}
