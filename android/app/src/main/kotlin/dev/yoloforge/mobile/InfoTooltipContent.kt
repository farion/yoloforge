package dev.yoloforge.mobile

import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** PopupWindow remains the native anchoring boundary; every visible tooltip field is Compose. */
internal class InfoTooltipContent
@JvmOverloads
constructor(
    context: Context,
    private val info: InfoTooltip? = null,
    private val detail: String? = null,
    private val color: Int = FactoryStyle.TEXT,
) : AbstractComposeView(context) {
    init {
        setViewCompositionStrategy(
            ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
        )
    }

    @Composable
    override fun Content() {
        YoloTheme {
            BoxWithConstraints {
                Box(Modifier.widthIn(max = minOf(360.dp, (maxWidth - 32.dp).coerceAtLeast(0.dp)))) {
                    if (info != null) InfoTooltipScreen(info)
                    else
                        Text(
                            detail.orEmpty(),
                            Modifier.background(Color(FactoryStyle.INPUT), RoundedCornerShape(4.dp))
                                .padding(horizontal = 12.dp, vertical = 8.dp),
                            color = Color(color),
                            fontSize = 14.sp,
                            lineHeight = 17.sp,
                        )
                }
            }
        }
    }
}

@Composable
internal fun InfoTooltipScreen(info: InfoTooltip) {
    val icon =
        info.component?.let { statusPillIcon(FactoryStyle.labeledStatusIcon(it.status, it.color)) }
    InfoTooltipScreen(info, icon, workMotionEnabled())
}

@Composable
internal fun ComposeStatusPill(
    text: String,
    color: Int,
    modifier: Modifier = Modifier,
    icon: Int = FactoryStyle.labeledStatusIcon(text, color),
    offline: Boolean = false,
) {
    StatusPillScreen(text, color, modifier, statusPillIcon(icon), offline, workMotionEnabled())
}

@Composable
internal fun statusPillIcon(icon: Int): StatusPillIcon? =
    if (icon == 0) null else StatusPillIcon(painterResource(icon), icon == R.drawable.ic_gear_six)
