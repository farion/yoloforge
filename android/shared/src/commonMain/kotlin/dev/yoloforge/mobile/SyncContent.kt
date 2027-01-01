package dev.yoloforge.mobile

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.time.Clock
import kotlinx.coroutines.delay

data class SyncAction(val title: String, val run: () -> Unit)

data class SyncTile(
    val title: String,
    val subtitle: String,
    val status: SyncStatus,
    val commit: String,
    val distance: String,
    val runnerStatus: String? = null,
    val messages: List<String> = emptyList(),
    val open: (() -> Unit)? = null,
    val action: SyncAction? = null,
    val messageColor: Int = FactoryColors.MUTED,
    val autoSubmitAtMs: Long? = null,
    val secondaryAction: SyncAction? = null,
    val delays: List<SyncDelay> = emptyList(),
)

@Composable
fun SyncHeading(title: String) {
    Text(
        title,
        Modifier.fillMaxWidth().padding(top = 16.dp, bottom = 8.dp).semantics { heading() },
        color = Color(FactoryColors.TEXT),
        fontSize = 14.sp,
        fontWeight = FontWeight.Bold,
    )
}

@Composable
fun SyncTileScreen(
    tile: SyncTile,
    icon: Painter,
    motionEnabled: Boolean,
    countdown: @Composable (String) -> String,
) {
    val color = tile.status.color()
    val running = tile.status == SyncStatus.RUNNING
    Column(
        Modifier.fillMaxWidth()
            .padding(bottom = 8.dp)
            .workCardSurface(color, if (running) 0xff295381.toInt() else FactoryColors.FLOW_CARD)
            .then(if (tile.open == null) Modifier else Modifier.clickable(onClick = tile.open))
            .padding(horizontal = 12.dp, vertical = 10.dp)
    ) {
        Row(verticalAlignment = Alignment.Top) {
            Icon(
                icon,
                tile.delays.firstOrNull()?.message()
                    ?: tile.runnerStatus
                    ?: tile.messages.firstOrNull()
                    ?: tile.status.label,
                Modifier.padding(end = 6.dp)
                    .size(18.dp)
                    .rotate(workRotation(running, motionEnabled)),
                tint = Color(color),
            )
            Column(Modifier.weight(1f)) {
                ActionHelp(tile.title, null) {
                    Text(
                        tile.title,
                        color = Color(FactoryColors.TEXT),
                        fontSize = 16.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                tile.runnerStatus?.let { Text(it, color = Color(color), fontSize = 14.sp) }
                if (tile.subtitle.isNotEmpty())
                    ActionHelp(tile.subtitle, null) {
                        Text(
                            tile.subtitle,
                            color = Color(FactoryColors.MUTED),
                            fontSize = 14.sp,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
            }
            Column(
                Modifier.weight(1f).padding(start = 10.dp),
                horizontalAlignment = Alignment.End,
            ) {
                val oid =
                    if (tile.commit.isEmpty()) "Kein Commit gemeldet"
                    else tile.commit.take(8) + if (tile.commit.length > 8) "…" else ""
                ActionHelp(tile.commit.ifEmpty { oid }, null) {
                    Text(
                        oid,
                        Modifier.semantics { contentDescription = tile.commit.ifEmpty { oid } },
                        color = Color(FactoryColors.TEXT),
                        fontSize = 14.sp,
                        fontFamily =
                            if (tile.commit.isEmpty()) FontFamily.Default else FontFamily.Monospace,
                    )
                }
                Text(
                    tile.distance,
                    color = Color(FactoryColors.MUTED),
                    fontSize = 14.sp,
                    textAlign = TextAlign.End,
                )
            }
        }
        for (message in tile.messages) Text(
            message,
            color = Color(tile.messageColor),
            fontSize = 14.sp,
        )
        for (detail in tile.delays) SyncDelayContent(detail)
        if (tile.status == SyncStatus.AUTO_SUBMIT && tile.delays.isEmpty())
            tile.autoSubmitAtMs?.let { due -> LocalCopyCountdown(due, color, countdown) }
        for (action in listOfNotNull(tile.action, tile.secondaryAction)) {
            TextButton(onClick = action.run) {
                Text(action.title, color = Color(FactoryColors.BLUE))
            }
        }
    }
}

internal fun localCopyCountdown(due: Long, now: Long): String {
    val seconds = ((due - now).coerceAtLeast(0) + 999) / 1000
    return "${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')}"
}

@Composable
private fun LocalCopyCountdown(due: Long, color: Int, countdown: @Composable (String) -> String) {
    var now by remember(due) { mutableLongStateOf(Clock.System.now().toEpochMilliseconds()) }
    LaunchedEffect(due) {
        while (now < due) {
            delay(1000)
            now = Clock.System.now().toEpochMilliseconds()
        }
    }
    Text(countdown(localCopyCountdown(due, now)), color = Color(color), fontSize = 14.sp)
}
