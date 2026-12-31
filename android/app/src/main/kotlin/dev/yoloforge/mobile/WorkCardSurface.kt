package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp

internal fun Modifier.workCardSurface(color: Int, fill: Int = FactoryStyle.FLOW_CARD): Modifier =
    background(Color(FactoryStyle.tileFill(fill)), RoundedCornerShape(10.dp))
        .border(1.dp, Color(color), RoundedCornerShape(10.dp))
        .drawWithContent {
            drawContent()
            val stripe = 3.dp.toPx()
            val inset = 12.dp.toPx()
            if (size.height > inset * 2)
                drawRoundRect(
                    Color(color),
                    Offset(
                        if (layoutDirection == LayoutDirection.Rtl) size.width - stripe else 0f,
                        inset,
                    ),
                    Size(stripe, size.height - inset * 2),
                    CornerRadius(2.dp.toPx()),
                )
        }
