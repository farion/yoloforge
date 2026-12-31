package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun InfoTooltipScreen(info: InfoTooltip, icon: StatusPillIcon?, motionEnabled: Boolean) {
    Column(
        Modifier.background(Color(FactoryColors.INPUT), RoundedCornerShape(4.dp))
            .padding(horizontal = 12.dp, vertical = 8.dp)
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                info.title,
                Modifier.weight(1f),
                color = Color(FactoryColors.TEXT),
                fontSize = 14.sp,
                lineHeight = 17.sp,
                fontWeight = FontWeight.Bold,
            )
            info.component?.let { component ->
                StatusPillScreen(
                    component.status,
                    component.color,
                    Modifier.padding(start = 8.dp),
                    icon,
                    motionEnabled = motionEnabled,
                )
            }
        }
        if (info.description.isNotEmpty())
            Text(
                info.description,
                color = Color(FactoryColors.MUTED),
                fontSize = 11.sp,
                lineHeight = 13.sp,
            )
        for (section in info.componentSections() + info.sections) {
            Text(
                section.title,
                Modifier.padding(top = 8.dp),
                color = Color(FactoryColors.TEXT),
                fontSize = 13.sp,
                lineHeight = 16.sp,
                fontWeight = FontWeight.Bold,
            )
            Text(
                section.body,
                color = Color(FactoryColors.TEXT),
                fontSize = 13.sp,
                lineHeight = 16.sp,
            )
        }
    }
}
