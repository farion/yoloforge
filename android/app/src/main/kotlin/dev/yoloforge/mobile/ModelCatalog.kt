package dev.yoloforge.mobile

import java.util.function.Consumer
import org.json.JSONArray
import org.json.JSONObject

/** Per API client: names survive failed reads, never a connection/account switch. */
internal class ModelCatalog {
    @Volatile private var accesses: JSONArray? = null
    private val revision = java.util.concurrent.atomic.AtomicLong()
    private var loadedRevision = -1L

    fun invalidate() { revision.incrementAndGet() }

    fun interface Reader {
        @Throws(Exception::class)
        fun read(): JSONObject?
    }

    @JvmOverloads
    @Synchronized
    @Throws(Exception::class)
    fun attach(snapshot: JSONObject, reader: Reader, diagnostic: Consumer<String>? = null) {
        val observed = revision.get()
        if (loadedRevision == observed) {
            snapshot.put("_model_accesses", accesses)
            return
        }
        try {
            val settings = reader.read()
            val current = if (settings == null) JSONArray() else settings.getJSONArray("accesses")
            if (revision.get() == observed) accesses = current
            loadedRevision = observed
        } catch (cancelled: InterruptedException) {
            throw cancelled
        } catch (failure: Exception) {
            // A transient read failure must not discard names already loaded by this client.
            diagnostic?.accept("Model provider names could not be refreshed: $failure")
            loadedRevision = observed
        }
        snapshot.put("_model_accesses", accesses)
    }
}
