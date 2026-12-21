package dev.yoloforge.mobile

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

internal data class SyncAction(val title: String, val run: () -> Unit)
internal data class SyncTile(
    val title: String, val subtitle: String, val status: ProjectSync.Status, val commit: String,
    val distance: String, val runnerStatus: String? = null, val messages: List<String> = emptyList(),
    val open: (() -> Unit)? = null, val action: SyncAction? = null,
    val messageColor: Int = FactoryStyle.MUTED,
)

@Composable
internal fun SyncHeading(title: String) {
    Text(title, Modifier.fillMaxWidth().padding(top = 16.dp, bottom = 8.dp).semantics { heading() },
        color = Color(FactoryStyle.TEXT), fontSize = 14.sp, fontWeight = FontWeight.Bold)
}

@Composable
internal fun SyncTileScreen(tile: SyncTile) {
    val color = tile.status.color()
    Column(Modifier.fillMaxWidth().padding(bottom = 8.dp)
        .workCardSurface(color, if (tile.status == ProjectSync.Status.RUNNING) 0xff295381.toInt() else FactoryStyle.FLOW_CARD)
        .then(if (tile.open == null) Modifier else Modifier.clickable(onClick = tile.open))
        .padding(horizontal = 12.dp, vertical = 10.dp)) {
        Row(verticalAlignment = Alignment.Top) {
            Icon(painterResource(tile.status.icon()), tile.runnerStatus ?: tile.status.label,
                Modifier.padding(end = 6.dp).size(18.dp).rotate(workRotation(tile.status == ProjectSync.Status.RUNNING)),
                tint = Color(color))
            Column(Modifier.weight(1f)) {
                ActionHelp(tile.title, null) {
                    Text(tile.title, color = Color(FactoryStyle.TEXT), fontSize = 16.sp, fontWeight = FontWeight.Bold,
                        maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                tile.runnerStatus?.let { Text(it, color = Color(color), fontSize = 14.sp) }
                if (tile.subtitle.isNotEmpty()) ActionHelp(tile.subtitle, null) {
                    Text(tile.subtitle, color = Color(FactoryStyle.MUTED), fontSize = 14.sp,
                        maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
            }
            Column(Modifier.weight(1f).padding(start = 10.dp), horizontalAlignment = Alignment.End) {
                val oid = if (tile.commit.isEmpty()) "Kein Commit gemeldet" else tile.commit.take(8) +
                    if (tile.commit.length > 8) "…" else ""
                ActionHelp(tile.commit.ifEmpty { oid }, null) {
                    Text(oid, Modifier.semantics { contentDescription = tile.commit.ifEmpty { oid } },
                        color = Color(FactoryStyle.TEXT), fontSize = 14.sp,
                        fontFamily = if (tile.commit.isEmpty()) FontFamily.Default else FontFamily.Monospace)
                }
                Text(tile.distance, color = Color(FactoryStyle.MUTED), fontSize = 14.sp, textAlign = TextAlign.End)
            }
        }
        for (message in tile.messages) Text(message, color = Color(tile.messageColor), fontSize = 14.sp)
        tile.action?.let { TextButton(onClick = it.run) { Text(it.title, color = Color(FactoryStyle.BLUE)) } }
    }
}
