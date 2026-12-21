package dev.yoloforge.mobile

internal enum class IntentSubmitMode(
    @JvmField val label: String,
    @JvmField val draft: Boolean,
    @JvmField val next: Boolean,
) {
    QUEUE("Einreihen", false, false),
    QUEUE_NEXT("Einreihen & neu", false, true),
    DRAFT("Entwurf", true, false),
    DRAFT_NEXT("Entwurf & neu", true, true),
    SAVE("Speichern", false, false);

    companion object {
        @JvmField val OPTIONS = listOf(QUEUE, QUEUE_NEXT, DRAFT, DRAFT_NEXT)

        @JvmStatic
        fun restore(queued: Boolean, preference: String?): IntentSubmitMode =
            if (queued) SAVE else OPTIONS.firstOrNull { it.name == preference } ?: QUEUE
    }
}
