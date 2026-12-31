package dev.yoloforge.mobile

import java.io.File
import java.io.FileInputStream
import java.io.IOException
import java.io.OutputStream
import org.json.JSONObject

/** Transport, stream ownership and receipt-guarded chooser cleanup, without Activity references. */
internal class ArchiveExportRepository(
    private val store: RecordStore,
    private val base: String,
    private val pending: JSONObject,
    private val download: (JSONObject) -> File,
    private val output: () -> OutputStream?,
) {
    val requestId: String
        get() = pending.getString("export_id")

    fun write() {
        if (base != pending.getString("base"))
            throw IOException("Anhang gehoert zu einer anderen Factory")
        val descriptor = pending.getJSONObject("file")
        if (descriptor.optString("status") == "stored_blob") {
            val temporary = download(descriptor)
            try {
                FileInputStream(temporary).use { input ->
                    (output() ?: throw IOException("Ausgabedatei nicht verfuegbar")).use { out ->
                        input.copyTo(out, 65536)
                        out.flush()
                    }
                }
            } finally {
                temporary.delete()
            }
        } else {
            val bytes = ArchiveContent.bytes(descriptor)
            (output() ?: throw IOException("Ausgabedatei nicht verfuegbar")).use { out ->
                out.write(bytes)
                out.flush()
            }
        }
        synchronized(Vault::class.java) {
            val current = store.get("archive-export")
            val expected = pending.optString("export_id")
            if (expected.isNotEmpty() && current?.optString("export_id") == expected)
                store.put("archive-export", null)
        }
    }
}
