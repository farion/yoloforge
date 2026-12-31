package dev.yoloforge.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONObject

/** Only connection changes invalidate mounted cards, not every presence heartbeat. */
internal class RunnerConnections : RunnerPresence {
    private data class Presence(val name: String, val offline: Boolean)

    private var connections by mutableStateOf<Map<String, Presence>>(emptyMap())

    fun update(snapshot: JSONObject?) {
        connections =
            IntentFlow.records(snapshot?.optJSONArray("runners")).associate {
                it.optString("id") to
                    Presence(it.optString("name"), unreachable(it.optString("connection")))
            }
    }

    fun intent(
        flow: IntentFlow,
        ticket: JSONObject?,
        execution: JSONObject? = null,
    ): RunnerPresentation {
        if (ticket == null || flow.bucket(ticket) != IntentFlow.CURRENT) return RunnerPresentation()
        return binding(flow, flow.presentationRunnerId(ticket, execution))
    }

    fun chat(
        flow: IntentFlow,
        direct: JSONObject,
        run: JSONObject?,
        color: Int,
    ): RunnerPresentation {
        if (
            direct.optString("state", "open") != "open" ||
                direct.optBoolean("release_agent") ||
                color == FactoryStyle.GREEN
        )
            return RunnerPresentation()
        val id =
            IntentFlow.field(run, "runner_id").ifEmpty {
                IntentFlow.field(direct.optJSONObject("selection"), "runner_id")
            }
        return binding(flow, id)
    }

    private fun binding(flow: IntentFlow, id: String): RunnerPresentation {
        if (id.isBlank()) return RunnerPresentation()
        val fallback = unreachable(IntentFlow.field(flow.find("runners", id), "connection"))
        return RunnerPresentation(this, id, flow.runnerName(id), fallback)
    }

    override fun name(id: String) = connections[id]?.name?.takeIf { it.isNotBlank() }

    override fun offline(id: String) = connections[id]?.offline

    private fun unreachable(state: String) = state == "offline" || state == "unreachable"
}

internal fun IntentFlow.presentationRunnerId(ticket: JSONObject?, execution: JSONObject?): String {
    if (ticket == null || IntentFlow.state(ticket).isCandidatePhase) return ""
    val run =
        projectLiveIntentCommand(ticket)
            ?: currentRun(ticket)
            ?: command(ticket)
            ?: execution
            ?: find("commands", IntentFlow.field(ticket, "requested_session"))
    return cardRunnerId(ticket, run)
}
