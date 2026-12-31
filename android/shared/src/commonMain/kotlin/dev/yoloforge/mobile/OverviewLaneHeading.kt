package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun OverviewLaneHeading(caption: String, icon: Painter, before: Boolean, after: Boolean) {
    Box(
        Modifier.fillMaxSize()
            .drawWithContent {
                val gap = OverviewLaneLayout.SIDE_INSET.dp.toPx()
                val color = Color(0xff687484)
                if (before)
                    drawLine(
                        color,
                        Offset(0f, size.height / 2),
                        Offset(gap, size.height / 2),
                        2.dp.toPx(),
                    )
                if (after)
                    drawLine(
                        color,
                        Offset(size.width - gap, size.height / 2),
                        Offset(size.width, size.height / 2),
                        2.dp.toPx(),
                    )
                drawContent()
                if (before) drawCircle(color, 3.dp.toPx(), Offset(gap, size.height / 2))
            }
            .padding(horizontal = OverviewLaneLayout.SIDE_INSET.dp)
    ) {
        Row(
            Modifier.fillMaxSize()
                .background(Color(FactoryColors.FLOW_HEADER), RoundedCornerShape(10.dp))
                .border(1.dp, Color(FactoryColors.LINE), RoundedCornerShape(10.dp))
                .padding(horizontal = 12.dp)
                .semantics { heading() },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                icon,
                null,
                Modifier.padding(end = 8.dp).size(20.dp),
                tint = Color(FactoryColors.TEXT),
            )
            Text(
                caption,
                color = Color(FactoryColors.TEXT),
                fontSize = 15.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
fun OverviewValidationNotice(message: String, action: String, open: () -> Unit) {
    Column(
        Modifier.background(
                Color(FactoryColors.AMBER).copy(alpha = .125f),
                RoundedCornerShape(8.dp),
            )
            .padding(horizontal = 12.dp, vertical = 10.dp)
    ) {
        Text(message, color = Color(FactoryColors.AMBER), fontSize = 14.sp)
        TextButton(onClick = open) { Text(action, color = Color(FactoryColors.BLUE)) }
    }
}
