package dev.yoloforge.mobile

import android.animation.ValueAnimator
import android.content.Context
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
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

@Composable
internal fun InfoTooltipScreen(info: InfoTooltip) {
    Column(
        Modifier.background(Color(FactoryStyle.INPUT), RoundedCornerShape(4.dp))
            .padding(horizontal = 12.dp, vertical = 8.dp)
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                info.title,
                Modifier.weight(1f),
                color = Color(FactoryStyle.TEXT),
                fontSize = 14.sp,
                lineHeight = 17.sp,
                fontWeight = FontWeight.Bold,
            )
            info.component?.let { component ->
                ComposeStatusPill(component.status, component.color, Modifier.padding(start = 8.dp))
            }
        }
        if (info.description.isNotEmpty())
            Text(
                info.description,
                color = Color(FactoryStyle.MUTED),
                fontSize = 11.sp,
                lineHeight = 13.sp,
            )
        for (section in info.componentSections() + info.sections) {
            Text(
                section.title,
                Modifier.padding(top = 8.dp),
                color = Color(FactoryStyle.TEXT),
                fontSize = 13.sp,
                lineHeight = 16.sp,
                fontWeight = FontWeight.Bold,
            )
            Text(
                section.body,
                color = Color(FactoryStyle.TEXT),
                fontSize = 13.sp,
                lineHeight = 16.sp,
            )
        }
    }
}

@Composable
internal fun ComposeStatusPill(
    text: String,
    color: Int,
    modifier: Modifier = Modifier,
    icon: Int = FactoryStyle.labeledStatusIcon(text, color),
    offline: Boolean = false,
) {
    val ink = if (offline) Color(0xffdcdcdc) else Color.White
    val motion = remember { ValueAnimator.areAnimatorsEnabled() }
    val angle =
        if (icon == R.drawable.ic_gear_six && color == FactoryStyle.BLUE && motion) {
            val angle by
                rememberInfiniteTransition(label = "Status activity")
                    .animateFloat(
                        0f,
                        360f,
                        infiniteRepeatable(tween(2400, easing = LinearEasing)),
                        label = "Status icon rotation",
                    )
            angle
        } else 0f
    Row(
        modifier
            .background(
                Color(FactoryStyle.pillFill(if (offline) FactoryStyle.MUTED else color)),
                RoundedCornerShape(6.dp),
            )
            .semantics { stateDescription = text }
            .padding(horizontal = 9.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != 0)
            Icon(
                painterResource(icon),
                null,
                Modifier.padding(end = 4.dp).size(12.dp).rotate(angle),
                tint = ink,
            )
        Text(
            text,
            color = ink,
            fontSize = 12.sp,
            lineHeight = 14.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
