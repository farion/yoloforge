package dev.yoloforge.mobile

import androidx.compose.runtime.mutableStateOf

enum class DeliveryPhase {
    Sending,
    Accepted,
    Failed,
}

data class DeliveryAttempt(
    val previous: String,
    val operation: String,
    val action: String,
    val phase: DeliveryPhase = DeliveryPhase.Sending,
)

/** Owned by the conversation host so transcript replacement cannot reset an in-flight button. */
class DeliveryFeedback {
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

    fun update(prompt: String, operation: String, phase: DeliveryPhase) {
        val current = get(prompt) ?: return
        if (current.operation == operation && current.phase != DeliveryPhase.Accepted) {
            row(prompt).value = current.copy(phase = phase)
        }
    }

    fun observe(prompt: String, operation: String, actual: String, pending: Boolean): Boolean {
        val current = get(prompt)
        val ours = operation == current?.operation
        if (
            PromptDelivery.isTerminal(actual) ||
                (current != null && operation != current.previous && (!ours || !pending))
        ) {
            attempts.remove(prompt)
        } else if (current != null && ours) {
            row(prompt).value = current.copy(phase = DeliveryPhase.Accepted)
        }
        return ours
    }
}
