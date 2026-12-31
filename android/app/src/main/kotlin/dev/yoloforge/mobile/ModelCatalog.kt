package dev.yoloforge.mobile

import org.json.JSONArray
import org.json.JSONObject

/** Per API client: names survive failed reads, never a connection/account switch. */
internal class ModelCatalog {
    @Volatile private var accesses: JSONArray? = null
    private val revision = java.util.concurrent.atomic.AtomicLong()
    private var loadedRevision = -1L

    fun invalidate() {
        revision.incrementAndGet()
    }

    @Synchronized
    fun attach(
        snapshot: JSONObject,
        reader: () -> FactoryModelSettings?,
        diagnostic: ((String) -> Unit)? = null,
    ) {
        val observed = revision.get()
        if (loadedRevision == observed) {
            snapshot.put("_model_accesses", accesses)
            return
        }
        try {
            val settings = reader()
            if (revision.get() == observed) accesses = settings?.labels() ?: JSONArray()
            loadedRevision = observed
        } catch (cancelled: InterruptedException) {
            throw cancelled
        } catch (failure: Exception) {
            // A transient read failure must not discard names already loaded by this client.
            diagnostic?.invoke(
                "Model provider names could not be refreshed: ${failure.javaClass.simpleName}"
            )
            loadedRevision = observed
        }
        snapshot.put("_model_accesses", accesses)
    }
}

/** Snapshot consumers only need provider and model names, never the full settings. */
private fun FactoryModelSettings.labels(): JSONArray =
    JSONArray().also { labels ->
        for (access in accesses) {
            val provider = JSONObject().put("id", access.id).put("name", access.name)
            if (access.details.isNotEmpty()) {
                val details = JSONObject()
                for ((id, model) in access.details) details.put(
                    id,
                    JSONObject().put("name", model.name),
                )
                provider.put("details", details)
            }
            labels.put(provider)
        }
    }
