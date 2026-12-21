package dev.yoloforge.mobile

/** Lifecycle checkpoint. Draft failures must not suppress viewport/navigation preservation. */
internal class ActivityDraftCheckpoint(private val host: Host) {
    interface Host {
        @Throws(Exception::class)
        fun saveIntent()
        fun inlineDrafts(): List<Runnable>
        @Throws(Exception::class)
        fun saveReply()
        fun rememberViewport()
        fun failed()
    }

    fun pause() { persist(true) }
    fun saveState() { persist(false) }

    private fun persist(reply: Boolean) {
        try {
            host.saveIntent()
            host.inlineDrafts().forEach(Runnable::run)
            if (reply) host.saveReply()
        } catch (_: Exception) { host.failed() }
        host.rememberViewport()
    }
}
