package dev.yoloforge.mobile

import java.io.IOException
import java.net.HttpURLConnection
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import org.json.JSONObject

/** Foreground snapshot invalidation; close cancels reconnects and releases only this stream. */
internal class SnapshotEvents(
    initialCursor: Long,
    private val changed: () -> Unit,
    private val open: () -> HttpURLConnection,
    dispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val statisticsChanged: (String) -> Unit = {},
    private val modelSettingsChanged: () -> Unit = {},
    private val archiveChanged: (String, JSONObject) -> Unit = { _, _ -> },
    private val releaseChanged: (JSONObject) -> Unit = {},
) : AutoCloseable {
    constructor(
        api: Api,
        cursor: Long,
        changed: () -> Unit,
    ) : this(
        cursor,
        changed,
        { api.open("/v1/desktop/events/stream") },
        modelSettingsChanged = { api.invalidateModelCatalog() },
    )

    constructor(
        api: Api,
        cursor: Long,
        changed: () -> Unit,
        statisticsChanged: (String) -> Unit,
        archiveChanged: (String, JSONObject) -> Unit = { _, _ -> },
        releaseChanged: (JSONObject) -> Unit = {},
    ) : this(
        cursor,
        changed,
        { api.open("/v1/desktop/events/stream") },
        statisticsChanged = statisticsChanged,
        modelSettingsChanged = { api.invalidateModelCatalog() },
        archiveChanged = archiveChanged,
        releaseChanged = releaseChanged,
    )

    private val scope = CoroutineScope(SupervisorJob() + dispatcher)
    private val closed = AtomicBoolean()
    private val connection = AtomicReference<HttpURLConnection?>()
    @Volatile private var sequence = initialCursor
    @Volatile private var streaming = false
    private var reconnect = false
    private var retryDelay = 1_000L

    init {
        scope.launch {
            while (isActive && !closed.get()) {
                try {
                    if (!runInterruptible { listenOnce() }) return@launch
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    // Payloads and credentials must never be logged.
                }
                delay(retryDelay)
                retryDelay = (retryDelay * 2).coerceAtMost(30_000)
            }
        }
    }

    fun cursor(): Long = sequence

    fun connected(): Boolean = streaming

    private fun listenOnce(): Boolean {
        val stream = open()
        connection.set(stream)
        try {
            if (closed.get()) return false
            stream.readTimeout = 60_000
            stream.setRequestProperty("Last-Event-ID", sequence.toString())
            val status = stream.responseCode
            if (status in listOf(401, 403, 404, 405)) return false
            if (status != 200) throw IOException("Event stream unavailable")
            streaming = true
            retryDelay = 1_000L
            if (reconnect && !closed.get()) {
                modelSettingsChanged()
                changed()
                statisticsChanged("")
            }
            reconnect = true
            val decoder = SnapshotEventDecoder()
            stream.inputStream.bufferedReader(Charsets.UTF_8).use { reader ->
                while (!closed.get()) {
                    val line = reader.readLine() ?: break
                    val next = decoder.line(line)
                    if (next != null && next > sequence && !closed.get()) {
                        sequence = next
                        if (decoder.kind.startsWith("models.")) modelSettingsChanged()
                        if (
                            decoder.kind == "release.started" || decoder.kind == "release.finished"
                        ) {
                            decoder.payload
                                ?.optJSONObject("release")
                                ?.takeIf { it.optString("id") == decoder.aggregateId }
                                ?.let(releaseChanged)
                        }
                        if (decoder.kind == "archive.updated") {
                            decoder.payload?.optJSONObject("archive")?.let {
                                archiveChanged(decoder.aggregateId, it)
                            }
                        } else if (decoder.kind == "statistics.updated")
                            statisticsChanged(decoder.aggregateId)
                        else changed()
                    }
                }
            }
            return true
        } finally {
            streaming = false
            if (connection.compareAndSet(stream, null)) stream.disconnect()
        }
    }

    override fun close() {
        closed.set(true)
        scope.cancel()
        connection.getAndSet(null)?.let(HttpCleanup::disconnect)
    }
}
