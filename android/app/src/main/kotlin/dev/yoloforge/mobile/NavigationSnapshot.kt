package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Process-restorable navigation, never credentials, messages or unencrypted draft content. */
internal data class NavigationSnapshot(
    val section: Section = Section.OVERVIEW,
    val endpoint: String? = null,
    val project: String? = null,
    val destination: NavigationDestination = NavigationDestination.Home,
    val sessionArchive: Boolean = false,
    val overviewPreview: Boolean = true,
    val intentPreview: Boolean = true,
    val chatPreview: Boolean = true,
    val overviewSession: Boolean = false,
    val overviewStage: Int = 0,
    val overviewScroll: List<Int> = listOf(0, 0, 0, 0),
    val overviewExpanded: List<Boolean> = listOf(false, false, false, false),
    val queryJson: String = "{}",
    val restoreConversation: Boolean = false,
    val sessionPane: IntentPane = IntentPane.SESSION,
    val sessionIntegrator: Boolean = false,
) {
    fun toLegacyJson(): JSONObject {
        val value =
            JSONObject()
                .put("section", section.name)
                .put("factory", endpoint)
                .put("project", project)
                .put("sessionArchive", sessionArchive)
                .put("overviewPreview", overviewPreview)
                .put("intentPreview", intentPreview)
                .put("chatPreview", chatPreview)
                .put("overviewSession", overviewSession)
                .put("overviewStage", overviewStage)
                .put("overviewScrollY", JSONArray(overviewScroll))
                .put("overviewExpanded", JSONArray(overviewExpanded))
                .put("viewQuery", queryJson)
                .put("restoreConversation", restoreConversation)
                .put("sessionPane", sessionPane.name)
                .put("sessionIntegrator", sessionIntegrator)
        when (val target = destination) {
            NavigationDestination.Home -> Unit
            NavigationDestination.Connection -> value.put("connectionDetails", true)
            NavigationDestination.AppSettings -> value.put("settingsPage", "APP")
            NavigationDestination.NotificationSettings -> value.put("settingsPage", "NOTIFICATIONS")
            NavigationDestination.LanguageSettings -> value.put("settingsPage", "LANGUAGE")
            is NavigationDestination.Editor ->
                value.put("compose", true).put("editIntent", target.ticket)
            is NavigationDestination.Archive ->
                value
                    .put("archive", target.command)
                    .put("archiveAfter", target.after)
                    .put("archiveRevision", target.revision)
            is NavigationDestination.Chat -> value.put("openDirect", target.id)
            is NavigationDestination.Release -> value.put("releaseDetail", target.id)
            is NavigationDestination.Execution ->
                value.put("openRun", target.id).put("openTicket", target.ticket)
            is NavigationDestination.Intent -> value.put("openTicket", target.id)
        }
        return value
    }

    companion object {
        fun fromLegacyJson(value: JSONObject): NavigationSnapshot {
            fun id(key: String) = value.optString(key).takeIf { it.isNotEmpty() }
            val destination =
                when {
                    value.optBoolean("connectionDetails") -> NavigationDestination.Connection
                    id("settingsPage") == "APP" -> NavigationDestination.AppSettings
                    id("settingsPage") == "NOTIFICATIONS" ->
                        NavigationDestination.NotificationSettings
                    id("settingsPage") == "LANGUAGE" -> NavigationDestination.LanguageSettings
                    id("editIntent") != null || value.optBoolean("compose") ->
                        NavigationDestination.Editor(id("editIntent"))
                    id("archive") != null ->
                        NavigationDestination.Archive(
                            requireNotNull(id("archive")),
                            value.optLong("archiveAfter"),
                            if (value.isNull("archiveRevision")) null
                            else value.getLong("archiveRevision"),
                        )
                    id("openDirect") != null ->
                        NavigationDestination.Chat(requireNotNull(id("openDirect")))
                    id("releaseDetail") != null ->
                        NavigationDestination.Release(requireNotNull(id("releaseDetail")))
                    id("openRun") != null ->
                        NavigationDestination.Execution(
                            requireNotNull(id("openRun")),
                            id("openTicket"),
                        )
                    id("openTicket") != null ->
                        NavigationDestination.Intent(requireNotNull(id("openTicket")))
                    else -> NavigationDestination.Home
                }
            val scroll = value.optJSONArray("overviewScrollY")
            val expanded = value.optJSONArray("overviewExpanded")
            val query =
                try {
                    JSONObject(value.optString("viewQuery", "{}")).toString()
                } catch (_: Exception) {
                    "{}"
                }
            return NavigationSnapshot(
                section = Section.restore(id("section")),
                endpoint = id("factory"),
                project = id("project"),
                destination = destination,
                sessionArchive = value.optBoolean("sessionArchive"),
                overviewPreview = value.optBoolean("overviewPreview", true),
                intentPreview = value.optBoolean("intentPreview", true),
                chatPreview = value.optBoolean("chatPreview", true),
                overviewSession = value.optBoolean("overviewSession"),
                overviewStage = value.optInt("overviewStage").coerceIn(0, 3),
                overviewScroll =
                    (0..3).map {
                        if (scroll?.length() == 4) scroll.optInt(it).coerceAtLeast(0) else 0
                    },
                overviewExpanded =
                    (0..3).map { expanded?.length() == 4 && expanded.optBoolean(it) },
                queryJson = query,
                restoreConversation = value.optBoolean("restoreConversation"),
                sessionPane = IntentPane.restore(id("sessionPane")),
                sessionIntegrator = value.optBoolean("sessionIntegrator"),
            )
        }
    }
}
