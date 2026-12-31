package dev.yoloforge.mobile

fun IntentState.canRetry(kind: String, state: String, role: String): Boolean {
    if (!permits("retry") || role == "merger") return false
    return when (state) {
        "failed" -> kind == "prepare_workspace" || kind == "run_agent" || kind == "target_git"
        "succeeded" ->
            kind == "run_agent" &&
                (this == IntentState.ValidationBlocked || this == IntentState.ValidationExhausted)
        else -> false
    }
}
