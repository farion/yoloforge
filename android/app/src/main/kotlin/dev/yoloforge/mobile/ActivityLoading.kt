package dev.yoloforge.mobile

import android.content.Intent
import android.widget.Toast
import dev.yoloforge.mobile.AndroidNavigationState.snapshot
import dev.yoloforge.mobile.IntentDraftState.Companion.key
import dev.yoloforge.mobile.IntentSessionContext.read
import dev.yoloforge.mobile.MainActivity.Work
import dev.yoloforge.mobile.ProjectUsage.read
import org.json.JSONArray
import org.json.JSONObject
import androidx.lifecycle.lifecycleScope

internal fun MainActivity.loading(active: Boolean) {
    if (loading != null) {
        loading!!.dismiss()
        loading = null
    }
    if (!active) return
    loading = PageLoadingOverlay(frame, surface, screenHeader, screenHeader.navigation)
}

internal fun MainActivity.cancelNavigationLoad() {
    if (navigationLoad != null) {
        navigationLoad!!.cancel()
        navigationLoad = null
    }
}

internal fun MainActivity.navigationRead(read: Work) {
    cancelNavigationLoad()
    val load = NavigationLoad()
    navigationLoad = load
    val started = generation
    load.start(lifecycleScope, Runnable {
        try {
            read.run()
        } catch (failure: Exception) {
            if (!load.cancelled()) ui(Runnable ui@{ if (generation == started) message(failure.message) })
        } finally {
            ui(Runnable ui@{ if (navigationLoad == load) navigationLoad = null })
        }
    })
}

fun MainActivity.loading(reason: String?) {
    loading(true)
    loading!!.reason(reason)
    FactoryStyle.actionAvailability(loading!!, reason, null)
}

internal fun MainActivity.contentLoading(reason: String?) {
    if (loading != null) loading!!.dismiss()
    val kind = contentSkeletonKind(screenTitle)
    loading = PageLoadingOverlay(frame, surface, screenHeader, screenHeader.navigation, kind)
    loading!!.reason(reason)
    FactoryStyle.actionAvailability(loading!!, reason, null)
}

internal fun contentSkeletonKind(title: String?): ContentSkeleton.Kind =
    when (title) {
        "Intents" -> ContentSkeleton.Kind.INTENTS
        "Chats" -> ContentSkeleton.Kind.CHATS
        "Overview", "Projektaktivität" -> ContentSkeleton.Kind.OVERVIEW
        "Infrastructure" -> ContentSkeleton.Kind.INFRASTRUCTURE
        "Agenten" -> ContentSkeleton.Kind.AGENTS
        "Synchronisierung" -> ContentSkeleton.Kind.CARDS
        "Projekteinstellungen" -> ContentSkeleton.Kind.FORM
        "OpenCode", "Intent", "Archiv", "Log" -> ContentSkeleton.Kind.HISTORY
        else -> ContentSkeleton.Kind.ROWS
    }

internal fun MainActivity.message(value: String?) {
    loading(false)
    if (value == null || !value.isEmpty()) toast(if (value == null) "Verbindung fehlgeschlagen." else value)
}

internal fun MainActivity.toast(value: String?) {
    if (value == null || value.isEmpty()) return
    ui(Runnable ui@{
        recordGuiLog(componentLog, value)
        Toast.makeText(this, value, Toast.LENGTH_LONG).show()
    })
}

internal fun MainActivity.background(work: Work) {
    val started = generation
    NavigationLoad(FactoryOperations.reads).start(lifecycleScope, Runnable {
        try {
            work.run()
        } catch (e: Exception) {
            ui(Runnable ui@{ if (generation == started) message(e.message) })
        }
    })
}

/** Outbox writes must finish even when their initiating Activity is destroyed. */
internal fun MainActivity.durableWork(work: Work) {
    val started = generation
    check(FactoryOperations.mutations.submit({ failure ->
            ui(Runnable { if (generation == started) message(failure.message) })
    }) { work.run() }) { "Mutation queue unavailable" }
}

internal fun MainActivity.previewRead(work: Work) {
    NavigationLoad(FactoryOperations.previews).start(lifecycleScope, Runnable { work.run() })
}

internal fun MainActivity.ui(action: Runnable) {
    val delivery = NavigationLoad.Companion.delivery(action)
    runOnUiThread(Runnable runOnUiThread@{ if (!isDestroyed()) delivery.run() })
}

internal fun MainActivity.recordGuiLog(log: ComponentLog, line: String) {
    if (componentLog != log) return
    log.gui(line, activeApiToken, signInAttempt?.secret)
    if (logView != null) logView!!.show(log, online, logLoading)
}

internal fun MainActivity.array(key: String?): JSONArray {
    return if (snapshot == null) JSONArray() else if (snapshot!!.optJSONArray(key) == null) JSONArray() else snapshot!!.optJSONArray(
        key
    )
}

internal fun MainActivity.find(key: String?, id: String?): JSONObject? {
    if (key == "tickets") return intentFlow().find(key, id.orEmpty())
    val values = array(key)
    for (i in 0..<values.length()) {
        val v = values.optJSONObject(i)
        if (v != null && v.optString("id") == id) return v
    }
    return null
}
