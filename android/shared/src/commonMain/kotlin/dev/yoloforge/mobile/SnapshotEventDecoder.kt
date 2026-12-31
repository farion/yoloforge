package dev.yoloforge.mobile

import io.ktor.utils.io.ByteReadChannel
import io.ktor.utils.io.readAvailable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.io.Buffer
import kotlinx.io.EOFException
import kotlinx.io.Source
import kotlinx.io.indexOf
import kotlinx.io.readCodePointValue
import kotlinx.io.readString
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.longOrNull

// Native batches allow 8 MiB, before the window/SSE envelope.
private const val MAX_DATA = 9 * 1024 * 1024
private const val MAX_LINE = MAX_DATA + 6 // "data: "

internal data class SnapshotEvent(
    val sequence: Long,
    val kind: String,
    val aggregateId: String,
    val payload: JsonObject?,
)

internal fun JsonObject.text(key: String) = (get(key) as? JsonPrimitive)?.contentOrNull.orEmpty()

internal class SnapshotEventDecoder {
    private val data = StringBuilder()

    fun line(value: String): SnapshotEvent? {
        if (value.startsWith("data:")) {
            val start = if (value.startsWith("data: ")) 6 else 5
            val separator = if (data.isEmpty()) 0 else 1
            require(value.length - start + separator <= MAX_DATA - data.length) {
                "Event too large"
            }
            if (separator != 0) data.append('\n')
            data.appendRange(value, start, value.length)
        }
        if (value.isNotEmpty() || data.isEmpty()) return null
        val event = Json.parseToJsonElement(data.toString()).jsonObject
        data.clear()
        return SnapshotEvent(
            requireNotNull((event["sequence"] as? JsonPrimitive)?.longOrNull),
            event.text("kind"),
            event.text("aggregate_id"),
            event["payload"] as? JsonObject,
        )
    }

    suspend fun read(channel: ByteReadChannel, publish: (SnapshotEvent) -> Unit) {
        // Ktor 3.5.1 readLine decodes available buffers separately. kotlinx.io readLineStrict
        // counts bytes and misses bare CR, so locate SSE boundaries before decoding.
        val pending = Buffer()
        val bytes = ByteArray(8192)
        var afterCr = false
        var probe: Source? = null
        var units = 0
        val context = currentCoroutineContext()
        while (true) {
            context.ensureActive()
            val count = channel.readAvailable(bytes)
            if (count < 0) {
                channel.closedCause?.let { throw it }
                return
            }
            var start = pending.size
            pending.write(bytes, 0, count)
            while (!pending.exhausted()) {
                if (afterCr) {
                    afterCr = false
                    if (pending[0] == '\n'.code.toByte()) pending.skip(1)
                }
                val lf = pending.indexOf('\n'.code.toByte(), start)
                val cr =
                    pending.indexOf('\r'.code.toByte(), start, if (lf < 0) pending.size else lf)
                if (cr < 0 && lf < 0) break
                afterCr = cr >= 0
                probe?.close()
                probe = null
                units = 0
                val value = pending.readString(if (afterCr) cr else lf)
                pending.skip(1)
                start = 0
                require(value.length <= MAX_LINE) { "Line too large" }
                line(value)?.let {
                    context.ensureActive()
                    publish(it)
                }
            }
            // Only a still-open line larger than the character budget in bytes needs a probe.
            // readCodePointValue leaves an incomplete UTF-8 sequence intact for the next chunk.
            if (pending.size <= MAX_LINE) continue
            val source = probe ?: pending.peek().also { probe = it }
            while (!source.exhausted()) {
                val point =
                    try {
                        source.readCodePointValue()
                    } catch (_: EOFException) {
                        break
                    }
                units += if (point > Char.MAX_VALUE.code) 2 else 1
                require(units <= MAX_LINE) { "Line too large" }
            }
        }
    }
}
