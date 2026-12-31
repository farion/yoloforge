package dev.yoloforge.mobile

object IntentModelPolicy {
    fun editable(
        state: IntentState,
        draft: Boolean,
        hasExecution: Boolean,
        hasSession: Boolean,
    ): Boolean =
        !draft &&
            state != IntentState.Draft &&
            !hasExecution &&
            !hasSession &&
            state.lifecycle in listOf("backlog", "ready")
}
