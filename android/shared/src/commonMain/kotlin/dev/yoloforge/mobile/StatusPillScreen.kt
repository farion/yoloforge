package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

data class StatusPillIcon(val painter: Painter, val rotating: Boolean = false)

@Composable
fun StatusPillScreen(
    text: String,
    color: Int,
    modifier: Modifier = Modifier,
    icon: StatusPillIcon? = null,
    offline: Boolean = false,
    motionEnabled: Boolean = true,
) {
    val ink = if (offline) Color(0xffdcdcdc) else Color.White
    val angle = workRotation(icon?.rotating == true && color == FactoryColors.BLUE, motionEnabled)
    Row(
        modifier
            .background(
                Color(FactoryColors.pillFill(if (offline) FactoryColors.MUTED else color)),
                RoundedCornerShape(6.dp),
            )
            .semantics { stateDescription = text }
            .padding(horizontal = 9.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null)
            Icon(
                icon.painter,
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
