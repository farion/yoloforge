package dev.yoloforge.mobile

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.unit.dp

/** Header slot is only a placement boundary; the project logo and tooltip are Compose. */
internal class HeaderProjectIdentityView(context: Context) : AbstractComposeView(context) {
    private data class Identity(
        val bitmap: Bitmap?,
        val name: String?,
        val key: String,
        val tooltip: String,
    )

    private var identity by mutableStateOf<Identity?>(null)

    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    fun show(bitmap: Bitmap?, name: String?, key: String, tooltip: String) {
        identity = Identity(bitmap, name, key, tooltip)
    }

    fun textBlocks(): List<String> =
        identity?.let { listOf("Projektlogo: ${it.name}") } ?: emptyList()

    @Composable
    override fun Content() {
        identity?.let { state ->
            YoloTheme {
                HeaderProjectIdentityScreen(state.bitmap, state.name, state.key, state.tooltip)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HeaderProjectIdentityScreen(
    bitmap: Bitmap?,
    name: String?,
    key: String,
    tooltip: String,
) {
    TooltipBox(
        positionProvider =
            TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Below),
        tooltip = { PlainTooltip { Text(tooltip) } },
        state = rememberTooltipState(),
    ) {
        ProjectLogoScreen(bitmap, name.orEmpty(), 28.dp)
    }
}
