package dev.yoloforge.mobile

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
internal fun ReleaseCard(
    title: String,
    status: String,
    color: Int,
    metadata: String,
    canFix: Boolean,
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
        if (canFix)
            Box(Modifier.size(48.dp)) {
                ActionHelp("Release im Chat reparieren", fixBlocked) {
                    IconButton(
                        onClick = fix,
                        enabled = fixBlocked == null,
                        modifier = Modifier.size(48.dp),
                    ) {
                        Icon(
                            painterResource(R.drawable.ic_robot),
                            "Release im Chat reparieren",
                            tint = Color(FactoryStyle.TEXT),
                        )
                    }
                }
            }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(
                Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    title,
                    Modifier.weight(1f),
                    color = Color(FactoryStyle.TEXT),
                    fontSize = 16.sp,
                    lineHeight = 19.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                ComposeStatusPill(status, color)
            }
            if (metadata.isNotEmpty())
                Text(
                    metadata,
                    color = Color(FactoryStyle.MUTED),
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
        }
    }
}
