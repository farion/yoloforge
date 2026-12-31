package dev.yoloforge.mobile

import android.content.Intent
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.TranscriptAnchors.capture
import org.json.JSONObject

internal fun MainActivity.overviewCloseKey(id: String?): String {
    return (if (activeApi == null) activeApiBase else activeApi!!.base) + ":" + id
}

internal fun MainActivity.animateOverviewUpdate() {
    if (section != Section.OVERVIEW || ("Overview" != screenTitle) || overviewMotion == null) return
    rememberOverviewScroll()
    overview(false, overviewMotion!!.capture())
}

internal fun MainActivity.opensOverview(intent: Intent): Boolean {
    val uri = intent.getData()
    return uri != null && "yoloforge" == uri.getScheme() && "overview" == uri.getHost()
}

internal fun MainActivity.answerDraftKey(q: JSONObject): String {
    return "answer-draft:" + api().base + ":" + q.getString("id") + ":" + q.getLong("revision")
}

internal fun MainActivity.draftKey(): String {
    return IntentDraftState.key(
        api().base,
        projectId,
        convertingDirect,
        editTicket,
        composeDirectAction,
    )
}

internal fun MainActivity.saveDraft() {
    if (!composing || prompt == null) return
    val draft =
        IntentDraftState(
            prompt!!.text(),
            images,
            promptFiles,
            composeProjectKnowledge,
            composeGrillMe,
            composeRunner,
            composeOptionsChanged,
            composeModel,
            composeMcps,
            editTicket,
            editToken,
        )
    val payload = draft.toJson()
    payload.put("reasoning", composeReasoning)
    vault.put(draftKey(), payload)
}

internal fun MainActivity.resetToOverview() {
    section = Section.OVERVIEW
    openTicket = null
    openRun = null
    openDirect = null
    releaseDetail = null
    archiveCommand = null
    restoration.resetEditor()
}

internal fun MainActivity.stopSnapshotEvents() {
    eventUpdates.stop()
}

internal fun MainActivity.startSnapshotEvents(reconcile: Boolean) {
    eventUpdates.start(reconcile)
}

internal fun MainActivity.updateSnapshotEvents(fresh: JSONObject, previous: JSONObject?) {
    eventUpdates.update(fresh, previous)
}

internal fun MainActivity.markSnapshotDirty() {
    eventUpdates.markDirty()
}

internal fun MainActivity.scheduleEventRefresh(delay: Long) {
    eventUpdates.schedule(delay)
}
