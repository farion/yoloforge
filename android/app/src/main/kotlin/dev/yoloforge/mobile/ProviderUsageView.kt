package dev.yoloforge.mobile

import android.content.Context
import android.view.View
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale
import org.json.JSONObject

internal data class ProviderUsageRow(
    val name: String,
    val caption: String,
    val percent: String,
    val countdown: String?,
    val remaining: Double?,
    val timeRemaining: Double?,
    val info: InfoTooltip,
)

/** Snapshot projection is independent of composition; recomposition never reads status or time. */
internal object ProviderUsageView {
    fun project(data: JSONObject, online: Boolean, error: String?, now: Long): ProviderUsageRow {
        val name = data.optString("name")
        val remaining = ProviderUsage.remaining(data, now, online)
        return ProviderUsageRow(
            name,
            ProviderUsage.rowLabel(data).substring(name.length).trim(),
            if (remaining == null) "—"
            else String.format(Locale.getDefault(), "%.0f %%", remaining),
            ProviderUsage.resetCountdown(data, now, online),
            remaining,
            ProviderUsage.remainingTimeFraction(data, now, online),
            ProviderUsage.tooltip(data, online, now).section("Fehler", error),
        )
    }

    fun row(context: Context, data: JSONObject, online: Boolean, error: String?): View {
        val state = project(data, online, error, System.currentTimeMillis())
        return ComposeView(context).apply {
            setViewCompositionStrategy(
                ViewCompositionStrategy.DisposeOnDetachedFromWindowOrReleasedFromPool
            )
            FactoryStyle.infoTooltip(this, state.info)
            setContent {
                YoloTheme {
                    ProviderUsageScreen(state) {
                        OptionMessageDialog(context, state.name, FactoryStyle.infoText(state.info))
                            .show()
                    }
                }
            }
        }
    }
}

@Composable
internal fun ProviderUsageScreen(state: ProviderUsageRow, open: () -> Unit) {
    Column(Modifier.fillMaxWidth().clickable(onClick = open).padding(top = 4.dp, bottom = 16.dp)) {
        Row(Modifier.fillMaxWidth()) {
            Text(
                state.name,
                Modifier.weight(1f),
                color = Color(FactoryStyle.TEXT),
                fontSize = 13.sp,
            )
            Text(
                state.percent,
                Modifier.padding(start = 12.dp),
                color = Color(FactoryStyle.MUTED),
                fontSize = 12.sp,
            )
        }
        Row(Modifier.fillMaxWidth()) {
            Text(
                state.caption,
                Modifier.weight(1f),
                color = Color(FactoryStyle.MUTED),
                fontSize = 9.sp,
            )
            state.countdown?.let {
                Text(
                    it,
                    Modifier.padding(start = 10.dp),
                    color = Color(FactoryStyle.MUTED).copy(alpha = 0.7f),
                    fontSize = 9.sp,
                    maxLines = 1,
                )
            }
        }
        Canvas(Modifier.fillMaxWidth().padding(top = 3.dp).height(10.dp)) {
            val radius = 2.dp.toPx()
            val top = size.height / 2f - radius
            drawRoundRect(
                Color(if (state.remaining == null) 0xff656b76 else 0xff343b48),
                Offset(0f, top),
                Size(size.width, 2 * radius),
                CornerRadius(radius),
            )
            state.remaining
                ?.takeIf { it > 0 }
                ?.let {
                    drawRoundRect(
                        Color(ProviderUsage.barColor(it, state.timeRemaining)),
                        Offset(0f, top),
                        Size(size.width * it.toFloat() / 100f, 2 * radius),
                        CornerRadius(radius),
                    )
                }
            state.timeRemaining?.let {
                val x = size.width * it.toFloat()
                drawLine(
                    Color(FactoryStyle.TEXT),
                    Offset(x, 0f),
                    Offset(x, size.height),
                    1.dp.toPx(),
                )
            }
        }
    }
}
