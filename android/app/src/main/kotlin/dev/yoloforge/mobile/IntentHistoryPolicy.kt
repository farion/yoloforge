package dev.yoloforge.mobile

/** Input is routed by the current business phase, never the history selection. */
internal object IntentHistoryPolicy {
    enum class Mode(val label: String) {
        SUPPLEMENT("Ergänzen"), DISCUSSION("Senden"), INTERJECT("Reinrufen"),
        ANSWER("Antworten"), LOCKED("Senden"), REWORK("Nacharbeit anfordern"),
    }
    fun mode(state: IntentState): Mode = when {
        state.permits("answer") -> Mode.ANSWER
        state.code.startsWith("discussion_") -> Mode.DISCUSSION
        state in listOf(IntentState.TargetMainConfirmed, IntentState.WaitingAcceptance) -> Mode.REWORK
        IntentFlow.blocksImplementationPrompt(org.json.JSONObject().put("status", state.code))
            || state.lifecycle in listOf("done", "cancelled") || state == IntentState.Draft -> Mode.LOCKED
        state in listOf(IntentState.ImplementationPreparing, IntentState.ImplementationStarting, IntentState.ImplementationQueued) -> Mode.SUPPLEMENT
        state.lifecycle in listOf("in_progress", "rework_queued") -> Mode.INTERJECT
        state.lifecycle in listOf("backlog", "ready", "recovery_queued") -> Mode.SUPPLEMENT
        else -> Mode.LOCKED
    }
    fun inputStatus(input: org.json.JSONObject): String = when {
        !input.isNull("processed_unix_ms") -> "Verarbeitet"
        !input.isNull("delivered_unix_ms") -> "Zugestellt"
        else -> "Vorgemerkt"
    }

    fun composer(base: ComposerUiState, mode: Mode, blocked: String?): ComposerUiState = base.copy(
        editable = true, sendLabel = mode.label, blocked = blocked,
        intentImplementation = mode == Mode.INTERJECT,
        deliveryMenu = mode == Mode.INTERJECT && blocked == null && base.deliveryMenu,
        defaultDelivery = if (mode in listOf(Mode.SUPPLEMENT, Mode.INTERJECT)) "steer" else "queue",
    )
}
