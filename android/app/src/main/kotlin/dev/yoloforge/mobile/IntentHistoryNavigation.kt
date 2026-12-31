package dev.yoloforge.mobile

internal fun ActivityConversation.chooseIntentSection() {
    val state = unifiedHistory ?: return
    val ordered =
        state.commands.values.sortedWith(
            compareBy({ it.optLong("created_unix_ms") }, { it.optString("id") })
        )
    android.app.AlertDialog.Builder(owner)
        .setTitle(R.string.intent_jump_section)
        .setItems(
            (ordered.mapIndexed { n, c ->
                    val number =
                        ordered.take(n + 1).count {
                            owner.intentHistoryPhase(it) == owner.intentHistoryPhase(c)
                        }
                    owner.intentHistorySectionLabel(c, number)
                })
                .toTypedArray()
        ) { _, which ->
            state.jump = ordered[which].optString("id")
            scrollToLoadedIntentSection()
        }
        .show()
}

private fun ActivityConversation.scrollToLoadedIntentSection() {
    val state = unifiedHistory ?: return
    val target = state.jump ?: return
    state.jump = null
    state.restoring = true
    scroll.pauseFollowing()
    TranscriptAnchors.restore(
        messages,
        scroll,
        TranscriptAnchors.Anchor("intent-section/$target", 0),
        { owner.liveConversation === this },
        { state.restoring = false },
    )
}
