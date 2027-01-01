package dev.yoloforge.mobile

import android.os.Bundle
import org.json.JSONObject

/** Bundle is a boundary only. The saved format remains readable from Java-era Activity state. */
internal object AndroidNavigationState {
    fun snapshot(state: Bundle): NavigationSnapshot {
        val source = JSONObject()
        for (key in strings) state.getString(key)?.let { source.put(key, it) }
        for (key in flags) {
            if (state.containsKey(key)) source.put(key, state.getBoolean(key))
        }
        source.put("overviewStage", state.getInt("overviewStage"))
        source.put("archiveAfter", state.getLong("archiveAfter"))
        if (state.containsKey("archiveRevision"))
            source.put("archiveRevision", state.getLong("archiveRevision"))
        state.getIntArray("overviewScrollY")?.let {
            source.put("overviewScrollY", org.json.JSONArray(it.toList()))
        }
        state.getBooleanArray("overviewExpanded")?.let {
            source.put("overviewExpanded", org.json.JSONArray(it.toList()))
        }
        return NavigationSnapshot.fromLegacyJson(source)
    }

    fun normalize(state: Bundle): Bundle = applySnapshot(Bundle(state), snapshot(state))

    fun bundle(snapshot: NavigationSnapshot): Bundle = applySnapshot(Bundle(), snapshot)

    private fun applySnapshot(state: Bundle, snapshot: NavigationSnapshot): Bundle {
        val normalized = snapshot.toLegacyJson()
        return state.apply {
            for (key in strings) {
                if (normalized.isNull(key)) remove(key)
                else putString(key, normalized.getString(key))
            }
            for (key in flags) putBoolean(key, normalized.optBoolean(key))
            putInt("overviewStage", snapshot.overviewStage)
            putIntArray("overviewScrollY", snapshot.overviewScroll.toIntArray())
            putBooleanArray("overviewExpanded", snapshot.overviewExpanded.toBooleanArray())
            putLong("archiveAfter", normalized.optLong("archiveAfter"))
            if (normalized.isNull("archiveRevision")) remove("archiveRevision")
            else putLong("archiveRevision", normalized.getLong("archiveRevision"))
        }
    }

    private val strings =
        listOf(
            "section",
            "factory",
            "project",
            "openTicket",
            "openRun",
            "openDirect",
            "releaseDetail",
            "editIntent",
            "archive",
            "viewQuery",
            "settingsPage",
            "sessionPane",
        )
    private val flags =
        listOf(
            "connectionDetails",
            "compose",
            "sessionArchive",
            "overviewPreview",
            "intentPreview",
            "chatPreview",
            "overviewSession",
            "restoreConversation",
            "sessionIntegrator",
        )
}
