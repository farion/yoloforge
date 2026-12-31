package dev.yoloforge.mobile

import android.content.Context
import org.json.JSONObject

internal fun Context.intentHistorySectionLabels(
    commands: Collection<JSONObject>
): Map<String, String> {
    val counts = mutableMapOf<String, Int>()
    return commands.associate { command ->
        val role =
            when {
                IntentFlow.discussion(command) -> getString(R.string.intent_phase_discussion)
                else ->
                    IntentFlow.runRole(command).let {
                        if (it == "Integrator") "Agent Merge" else it
                    }
            }
        val number = (counts[role] ?: 0) + 1
        counts[role] = number
        command.getString("id") to getString(R.string.intent_history_section_title, role, number)
    }
}

internal fun intentHistoryEventMessage(
    event: JSONObject,
    commands: Map<String, JSONObject>,
): String {
    val command = commands[event.optString("command_id")]
    val message = event.optString("message")
    return if (
        command != null &&
            !IntentFlow.discussion(command) &&
            IntentFlow.runRole(command) == "Implementer"
    )
        "Implementer · $message"
    else message
}

internal fun Context.intentHistoryInputStatus(input: JSONObject): String =
    getString(
        when (IntentHistoryPolicy.inputState(input)) {
            IntentHistoryPolicy.InputState.QUEUED -> R.string.intent_input_queued
            IntentHistoryPolicy.InputState.DELIVERED -> R.string.intent_input_delivered
            IntentHistoryPolicy.InputState.PROCESSED -> R.string.intent_input_processed
        }
    )

internal fun Context.intentHistoryPromptLabel(mode: IntentHistoryPolicy.Mode): String =
    getString(
        when (mode) {
            IntentHistoryPolicy.Mode.SUPPLEMENT -> R.string.intent_prompt_supplement
            IntentHistoryPolicy.Mode.INTERJECT -> R.string.intent_prompt_interject
            IntentHistoryPolicy.Mode.ANSWER -> R.string.intent_prompt_answer
            IntentHistoryPolicy.Mode.REWORK -> R.string.intent_prompt_rework
            else -> R.string.intent_prompt_send
        }
    )
