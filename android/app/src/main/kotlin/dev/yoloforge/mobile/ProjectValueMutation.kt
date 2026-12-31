package dev.yoloforge.mobile

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONObject

internal data class ValueMutationState(
    val busy: Boolean = false,
    val interrupted: Boolean = false,
    val error: String? = null,
    val succeeded: Boolean = false,
)

/**
 * Volatile operation state: neither secrets nor requests enter Vault, saved state or a retry queue.
 */
internal class ProjectValueMutation(
    private val queue: SerialOperations = FactoryOperations.mutations,
    private val succeeded: () -> Unit = {},
) {
    private val current = MutableStateFlow(ValueMutationState())
    private var activeBody: JSONObject? = null
    val state = current.asStateFlow()

    fun send(body: JSONObject?, request: () -> Unit) {
        synchronized(this) {
            val old = current.value
            if (old.busy || old.interrupted || old.succeeded) {
                if (body !== activeBody) body?.remove("value")
                return
            }
            activeBody = body
            current.value = ValueMutationState(busy = true)
        }
        val accepted =
            queue.submit({ failure ->
                body?.remove("value")
                synchronized(this) { activeBody = null }
                current.value =
                    when (failure) {
                        is Api.HttpFailure ->
                            ValueMutationState(
                                error =
                                    failure.message ?: "Eintrag konnte nicht gespeichert werden."
                            )
                        is OperationNotStarted ->
                            ValueMutationState(error = "Eintrag konnte nicht gespeichert werden.")
                        else -> ValueMutationState(interrupted = true)
                    }
            }) {
                try {
                    request()
                } finally {
                    body?.remove("value")
                }
                synchronized(this) { activeBody = null }
                current.value = ValueMutationState(succeeded = true)
                succeeded()
            }
        if (!accepted) {
            body?.remove("value")
            synchronized(this) { activeBody = null }
            current.value = ValueMutationState(error = "Eintrag konnte nicht gespeichert werden.")
        }
    }
}

/**
 * Recreated windows reconnect to an accepted operation, never submit it again. No input values
 * stored.
 */
internal class ProjectValueMutationsViewModel(private val queue: SerialOperations) :
    androidx.lifecycle.ViewModel() {
    constructor() : this(FactoryOperations.mutations)

    private val operations = HashMap<String, ProjectValueMutation>()

    fun operation(key: String, succeeded: () -> Unit): ProjectValueMutation {
        val old = operations[key]
        if (old != null && (old.state.value.busy || old.state.value.interrupted)) return old
        return ProjectValueMutation(queue, succeeded).also { operations[key] = it }
    }

    fun reloaded(scope: String) {
        operations.entries.removeAll { it.key.startsWith("$scope\n") && !it.value.state.value.busy }
    }
}
