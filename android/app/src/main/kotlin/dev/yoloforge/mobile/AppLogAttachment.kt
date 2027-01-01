package dev.yoloforge.mobile

import java.io.ByteArrayOutputStream

internal object AppLogAttachment {
    const val NAME = "yoloforge-android.log"

    fun render(entries: List<ComponentLog.Entry>, secrets: List<String>): ByteArray? {
        val rows =
            entries
                .filter { it.source == ComponentLog.GUI }
                .map { it.copy(message = AppLogPrivacy.clean(it.message, secrets)) }
        if (rows.isEmpty()) return null
        val bytes = ByteArrayOutputStream()
        bytes.writer(Charsets.UTF_8).use {
            ComponentLog.Export(rows, mapOf(ComponentLog.GUI to "Android"), false).writeTo(it)
        }
        return bytes.toByteArray()
    }
}
