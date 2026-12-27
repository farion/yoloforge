package dev.yoloforge.mobile

internal fun ActivityConversation.currentIntentSection() {
    val state = unifiedHistory ?: return
    val assigned = ticket?.optString("execution_command")?.takeIf(state.commands::containsKey)?.let(state.commands::get)
    state.jump = IntentHistoryProjection.currentCommand(state.commands, assigned)?.optString("id") ?: state.commands.values.maxWithOrNull(
        compareBy({ it.optLong("created_unix_ms") }, { it.optString("id") }))?.optString("id")
    requestUnifiedHistory(false)
}

internal fun ActivityConversation.chooseIntentSection() {
    val state = unifiedHistory ?: return
    val ordered = state.commands.values.sortedWith(compareBy({ it.optLong("created_unix_ms") }, { it.optString("id") }))
    android.app.AlertDialog.Builder(owner).setTitle(R.string.intent_jump_section)
        .setItems((ordered.mapIndexed { n, c ->
            val number = ordered.take(n + 1).count { owner.intentHistoryPhase(it) == owner.intentHistoryPhase(c) }
            owner.intentHistorySectionLabel(c, number)
        } + if (state.nextSection > 0) listOf(owner.getString(R.string.intent_older_sections)) else emptyList()).toTypedArray()) { _, which ->
            if (which == ordered.size) state.older = true
            else state.jump = ordered[which].optString("id")
            requestUnifiedHistory(false)
        }.show()
}
