package dev.yoloforge.mobile

import androidx.compose.runtime.mutableStateOf
import org.json.JSONObject

internal enum class DeliveryPhase {
    Sending,
    Accepted,
    Failed,
}

internal data class DeliveryAttempt(
    val previous: String,
    val operation: String,
    val action: String,
    val phase: DeliveryPhase = DeliveryPhase.Sending,
)

/** Activity-owned so transcript replacement cannot reset an in-flight button. */
internal class DeliveryFeedback {
    private val attempts =
        mutableMapOf<String, androidx.compose.runtime.MutableState<DeliveryAttempt?>>()

    fun row(prompt: String) = attempts.getOrPut(prompt) { mutableStateOf(null) }

    operator fun get(prompt: String) = attempts[prompt]?.value

    fun begin(prompt: String, attempt: DeliveryAttempt): Boolean {
        val current = get(prompt)
        if (
            current != null &&
                (current.phase != DeliveryPhase.Failed || current.action != attempt.action)
        )
            return false
        row(prompt).value = attempt
        return true
    }

    fun update(body: JSONObject, phase: DeliveryPhase) {
        val prompt = body.optString("prompt_request_id")
        val current = get(prompt) ?: return
        if (
            current.operation == body.optString("request_id") &&
                current.phase != DeliveryPhase.Accepted
        ) {
            row(prompt).value = current.copy(phase = phase)
        }
    }

    fun observe(state: JSONObject): Boolean {
        val prompt = state.optString("prompt_request_id")
        val current = get(prompt)
        if (current == null) {
            if (PromptDelivery.isTerminal(state.optString("actual"))) attempts.remove(prompt)
            return false
        }
        val operation = state.optString("operation_id")
        val ours = operation == current.operation
        if (
            PromptDelivery.isTerminal(state.optString("actual")) ||
                (operation != current.previous && (!ours || !state.optBoolean("pending")))
        ) {
            attempts.remove(prompt)
        } else if (ours) {
            row(prompt).value = current.copy(phase = DeliveryPhase.Accepted)
        }
        return ours
    }
}
