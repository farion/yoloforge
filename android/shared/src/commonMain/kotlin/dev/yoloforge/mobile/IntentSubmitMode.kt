package dev.yoloforge.mobile

enum class IntentSubmitMode(val label: String, val draft: Boolean, val next: Boolean) {
    QUEUE("Einreihen", false, false),
    QUEUE_NEXT("Einreihen & neu", false, true),
    DRAFT("Entwurf", true, false),
    DRAFT_NEXT("Entwurf & neu", true, true),
    SAVE("Speichern", false, false);

    companion object {
        val OPTIONS = listOf(QUEUE, QUEUE_NEXT, DRAFT, DRAFT_NEXT)

        fun restore(queued: Boolean, preference: String?): IntentSubmitMode =
            if (queued) SAVE else OPTIONS.firstOrNull { it.name == preference } ?: QUEUE
    }
}
