package dev.yoloforge.mobile

internal fun ActivityConversation.chooseIntentSection() {
    val state = unifiedHistory ?: return
    val labels = owner.intentHistorySectionLabels(state.commands.values)
    android.app.AlertDialog.Builder(owner)
        .setTitle(R.string.intent_jump_section)
        .setItems(labels.values.toTypedArray()) { _, which ->
            scrollToLoadedIntentSection(labels.keys.elementAt(which))
        }
        .show()
}

private fun ActivityConversation.scrollToLoadedIntentSection(target: String) {
    val state = unifiedHistory ?: return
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
