package dev.yoloforge.mobile

/** Input is routed by the current business phase, never the history selection. */
object IntentHistoryPolicy {
    /** A truncated live tail must overlap the already published sequence range. */
    fun hasGap(nextBefore: Long, latestPublished: Long): Boolean = nextBefore > latestPublished

    enum class Mode(val label: String) {
        SUPPLEMENT("Ergänzen"),
        DISCUSSION("Senden"),
        INTERJECT("Reinrufen"),
        ANSWER("Antworten"),
        LOCKED("Senden"),
        REWORK("Nacharbeit anfordern"),
    }

    fun mode(state: IntentState): Mode = state.composerMode

    enum class InputState {
        QUEUED,
        DELIVERED,
        PROCESSED,
    }

    fun inputState(delivered: Boolean, processed: Boolean): InputState =
        when {
            processed -> InputState.PROCESSED
            delivered -> InputState.DELIVERED
            else -> InputState.QUEUED
        }

    fun composer(
        base: ComposerUiState,
        mode: Mode,
        blocked: String?,
        label: String = mode.label,
    ): ComposerUiState =
        base.copy(
            editable = true,
            sendLabel = label,
            blocked = blocked,
            intentImplementation = mode == Mode.INTERJECT,
            deliveryMenu = mode == Mode.INTERJECT && blocked == null && base.deliveryMenu,
            defaultDelivery =
                if (mode in listOf(Mode.SUPPLEMENT, Mode.INTERJECT)) "steer" else "queue",
        )
}
