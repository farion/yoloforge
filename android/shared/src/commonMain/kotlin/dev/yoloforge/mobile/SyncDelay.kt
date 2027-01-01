package dev.yoloforge.mobile

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.sp
import kotlin.time.Clock
import kotlinx.coroutines.delay

data class SyncDelay(
    val source: String,
    val integration: String,
    val command: String?,
    val blocker: String,
    val retryAtMs: Long?,
) {
    fun message(): String =
        "$source · Einreichung $integration" +
            (command?.takeIf { it.isNotEmpty() }?.let { " · Auftrag $it" } ?: "") +
            ": $blocker"
}

internal fun syncRetryMessage(due: Long, now: Long): String =
    if (due <= now) "Warte auf den geplanten automatischen Wiederholungsversuch."
    else "Neuer automatischer Versuch in ${localCopyCountdown(due, now)} min."

@Composable
fun SyncDelayContent(detail: SyncDelay) {
    Text(detail.message(), color = Color(FactoryColors.AMBER), fontSize = 14.sp)
    detail.retryAtMs?.let { due ->
        var now by remember(due) { mutableLongStateOf(Clock.System.now().toEpochMilliseconds()) }
        LaunchedEffect(due) {
            while (now < due) {
                delay(1000)
                now = Clock.System.now().toEpochMilliseconds()
            }
        }
        Text(syncRetryMessage(due, now), color = Color(FactoryColors.BLUE), fontSize = 14.sp)
    }
}
