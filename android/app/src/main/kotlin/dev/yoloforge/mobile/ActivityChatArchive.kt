package dev.yoloforge.mobile

/** Archiving always needs its own confirmation, including after saving a follow-up. */
internal fun MainActivity.confirmChatArchive(id: String, followUpServer: String? = null) {
    val keepOpen = followUpServer?.let { DirectAction.keepOpenKey(it, id) }
    if (keepOpen != null && DevicePreferences.read(this)?.getBoolean(keepOpen, false) == true)
        return
    var confirmed = false
    val dialog =
        compactConfirmation(
            "Chat archivieren",
            "Diesen Chat archivieren? Verlauf und Arbeitsdateien bleiben erhalten. Die Session ist danach schreibgeschützt.",
            "Archivieren",
            {
                confirmed = true
                try {
                    write("/v1/directs/$id/archive", newRequest().put("archived", true))
                } catch (e: Exception) {
                    toast("Chat konnte nicht archiviert werden.")
                }
            },
        )
    if (keepOpen != null)
        dialog.setOnDismissListener { if (!confirmed) DevicePreferences.confirm(this, keepOpen) }
}
