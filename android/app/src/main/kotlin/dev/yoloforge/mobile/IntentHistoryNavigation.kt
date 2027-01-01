package dev.yoloforge.mobile

internal fun ActivityConversation.chooseIntentSection() {
    val state = unifiedHistory ?: return
    val labels = owner.intentHistorySectionLabels(state.commands.values)
    android.app.AlertDialog.Builder(owner)
        .setTitle(R.string.intent_jump_section)
        .setItems(labels.values.toTypedArray()) { _, which ->
            scrollToLoadedIntentRow("intent-section/${labels.keys.elementAt(which)}")
        }
        .show()
}

internal fun ActivityConversation.scrollToLoadedIntentRow(target: String) {
    val state = unifiedHistory ?: return
    state.restoring = true
    scroll.pauseFollowing()
    scroll.restore(
        TranscriptAnchors.Anchor(target, 0),
        { owner.liveConversation === this },
        { state.restoring = false },
    )
}
