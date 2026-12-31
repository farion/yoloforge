package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlinx.coroutines.delay

/** One local deadline per visible presentation; never reloads data or polls status. */
@Composable
internal fun intentWaitColor(state: IntentState?, since: Long, fallback: Int): Int {
    if (state == null || state.pillStatus != "technical") return fallback
    var now by remember(state, since) { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(state, since) {
        val limit = state.waitYellowAfterMs
        if (limit >= 0) {
            val deadline = since.coerceAtMost(Long.MAX_VALUE - limit) + limit
            val remaining = deadline - System.currentTimeMillis()
            if (remaining > 0) delay(remaining)
            now = System.currentTimeMillis()
        }
    }
    return if (state.presentationStatus(since, now) == "waiting") FactoryStyle.BLUE
    else FactoryStyle.AMBER
}
