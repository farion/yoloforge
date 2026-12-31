package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp

/** Header placement host; the title, tooltip and accessibility heading are Compose. */
internal class HeaderTitleView(context: Context) : AbstractComposeView(context) {
    private var title by mutableStateOf("")
    private var tooltip by mutableStateOf<String?>(null)

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun show(title: String, tooltip: String? = title) {
        this.title = title
        this.tooltip = tooltip
    }

    fun textBlocks() = listOf(title)

    @Composable
    override fun Content() {
        YoloTheme { HeaderTitleScreen(title, tooltip) }
    }
}

@Composable
internal fun HeaderTitleScreen(title: String, tooltip: String? = title) {
    val text: @Composable () -> Unit = {
        Text(
            title,
            Modifier.semantics { heading() },
            color = Color(FactoryStyle.TEXT),
            fontSize = 19.sp,
            lineHeight = 23.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
    if (tooltip == null) text() else ActionHelp(tooltip, null, content = text)
}
