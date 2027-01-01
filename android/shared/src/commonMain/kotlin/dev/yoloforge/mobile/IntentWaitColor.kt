package dev.yoloforge.mobile

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlin.time.Clock
import kotlinx.coroutines.delay

val IntentState.isCandidatePhase: Boolean
    get() =
        when (this) {
            IntentState.IntegrationCheckQueued,
            IntentState.IntegrationBug,
            IntentState.IntegrationCheckPreparing,
            IntentState.IntegrationCheckRunning,
            IntentState.IntegrationRepairQueued,
            IntentState.IntegrationRepairRunning -> true
            else -> false
        }

fun IntentState.integrationActor(runnerName: String?): String? =
    when {
        !isCandidatePhase -> null
        this == IntentState.IntegrationCheckPreparing ||
            this == IntentState.IntegrationCheckRunning -> runnerName ?: "Runner"
        else -> "Factory"
    }

/** One local deadline per visible presentation; never reloads data or polls status. */
@Composable
fun intentWaitColor(state: IntentState?, since: Long, fallback: Int): Int {
    if (state == null || state.pillStatus != "technical") return fallback
    var now by
        remember(state, since) { mutableLongStateOf(Clock.System.now().toEpochMilliseconds()) }
    LaunchedEffect(state, since) {
        val limit = state.waitYellowAfterMs
        if (limit >= 0) {
            val deadline = since.coerceAtMost(Long.MAX_VALUE - limit) + limit
            val remaining = deadline - Clock.System.now().toEpochMilliseconds()
            if (remaining > 0) delay(remaining)
            now = Clock.System.now().toEpochMilliseconds()
        }
    }
    return intentWaitColorAt(state, since, now)
}

fun intentWaitColorAt(state: IntentState, since: Long, now: Long): Int =
    if (state.presentationStatus(since, now) == "waiting") FactoryColors.BLUE
    else FactoryColors.AMBER
