package dev.yoloforge.mobile

/** Archiving always needs its own confirmation, including after saving a follow-up. */
internal fun MainActivity.confirmChatArchive(id: String) {
    compactConfirmation(
        "Chat archivieren",
        "Diesen Chat archivieren? Verlauf und Arbeitsdateien bleiben erhalten. Die Session ist danach schreibgeschützt.",
        "Archivieren", Runnable {
            try {
                write("/v1/directs/$id/archive", newRequest().put("archived", true))
            } catch (e: Exception) {
                toast("Chat konnte nicht archiviert werden.")
            }
        })
}
