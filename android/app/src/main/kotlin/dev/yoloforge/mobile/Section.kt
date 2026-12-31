package dev.yoloforge.mobile

internal enum class Section(val artwork: String?) {
    OVERVIEW("overview.png"),
    INTENTS("intents.png"),
    SESSIONS("directs.png"),
    ACTIVITY("activity.png"),
    RELEASES("releases.png"),
    SYNC("synchronization.png"),
    INFRASTRUCTURE("infrastructure.png"),
    LOG(null);

    companion object {
        fun restore(name: String?): Section =
            when (name) {
                "INBOX",
                "NOTIFICATIONS" -> OVERVIEW
                "DIAGNOSE" -> LOG
                else -> entries.firstOrNull { it.name == name } ?: OVERVIEW
            }
    }
}
