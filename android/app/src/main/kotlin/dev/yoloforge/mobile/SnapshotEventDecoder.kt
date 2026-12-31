package dev.yoloforge.mobile

import java.io.IOException
import org.json.JSONObject

/** Incremental SSE framing, independent of lifecycle and HTTP. */
internal class SnapshotEventDecoder {
    private val data = StringBuilder()
    var kind: String = ""
        private set

    var aggregateId: String = ""
        private set

    var payload: JSONObject? = null
        private set

    fun line(value: String): Long? {
        if (value.isEmpty() && data.isNotEmpty()) {
            val event = JSONObject(data.toString())
            val sequence = event.getLong("sequence")
            kind = event.optString("kind")
            aggregateId = event.optString("aggregate_id")
            payload = event.optJSONObject("payload")
            data.setLength(0)
            return sequence
        }
        if (value.startsWith("data:")) {
            if (data.isNotEmpty()) data.append('\n')
            data.append(if (value.startsWith("data: ")) value.substring(6) else value.substring(5))
            // Native batches allow 8 MiB, before the window/SSE envelope.
            if (data.length > 9 * 1024 * 1024) throw IOException("Event too large")
        }
        return null
    }
}
