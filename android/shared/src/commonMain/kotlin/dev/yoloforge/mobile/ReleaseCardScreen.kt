package dev.yoloforge.mobile

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun ReleaseCardScreen(
    title: String,
    status: String,
    color: Int,
    metadata: String,
    repairIcon: Painter?,
    statusIcon: StatusPillIcon?,
    motionEnabled: Boolean,
    fixBlocked: String?,
    open: () -> Unit,
    fix: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .workCardSurface(color)
            .clickable(onClick = open)
            .semantics { contentDescription = title }
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                StatusPillScreen(
                    status,
                    color,
                    Modifier.weight(1f, fill = false),
                    statusIcon,
                    motionEnabled = motionEnabled,
                )
                Text(
                    title,
                    Modifier.weight(1f),
                    color = Color(FactoryColors.TEXT),
                    fontSize = 16.sp,
                    lineHeight = 19.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (metadata.isNotEmpty())
                Text(
                    metadata,
                    color = Color(FactoryColors.MUTED),
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
        }
        if (repairIcon != null) {
            val label = "Release im Chat reparieren"
            ActionHelp(label, fixBlocked, Modifier.size(48.dp)) {
                IconButton(
                    onClick = fix,
                    enabled = fixBlocked == null,
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(repairIcon, label, tint = Color(FactoryColors.TEXT))
                }
            }
        }
    }
}
