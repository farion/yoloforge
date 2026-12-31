package dev.yoloforge.mobile

/** Lifecycle checkpoint. Draft failures must not suppress viewport/navigation preservation. */
internal class ActivityDraftCheckpoint(private val host: Host) {
    interface Host {
        fun saveIntent()

        fun inlineDrafts(): List<() -> Unit>

        fun saveReply()

        fun rememberViewport()

        fun failed()
    }

    fun pause() {
        persist(true)
    }

    fun saveState() {
        persist(false)
    }

    private fun persist(reply: Boolean) {
        try {
            host.saveIntent()
            host.inlineDrafts().forEach { it() }
            if (reply) host.saveReply()
        } catch (_: Exception) {
            host.failed()
        }
        host.rememberViewport()
    }
}
