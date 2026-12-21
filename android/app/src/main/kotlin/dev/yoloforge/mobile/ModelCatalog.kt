package dev.yoloforge.mobile

import java.util.function.Consumer
import org.json.JSONArray
import org.json.JSONObject

/** Per API client: names survive failed reads, never a connection/account switch. */
internal class ModelCatalog {
    @Volatile private var accesses: JSONArray? = null

    fun interface Reader {
        @Throws(Exception::class)
        fun read(): JSONObject?
    }

    @JvmOverloads
    @Throws(Exception::class)
    fun attach(snapshot: JSONObject, reader: Reader, diagnostic: Consumer<String>? = null) {
        try {
            val settings = reader.read()
            accesses = if (settings == null) JSONArray() else settings.getJSONArray("accesses")
        } catch (cancelled: InterruptedException) {
            throw cancelled
        } catch (failure: Exception) {
            // A transient read failure must not discard names already loaded by this client.
            diagnostic?.accept("Model provider names could not be refreshed: $failure")
        }
        snapshot.put("_model_accesses", accesses)
    }
}
